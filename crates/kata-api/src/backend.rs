// SPDX-License-Identifier: AGPL-3.0-or-later
//! Who is asking, and the one trait every door calls through: the app's
//! backend while Kata is open, [`Direct`] on the library file while it isn't.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use kata_core::settings::Arrival;
use kata_core::store::Library;

use crate::request::{ApiError, Request, Response};

/// Who sent a request: it decides whether cards arrive as drafts, and how
/// refusals name what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// The `kata` command, run by the person themselves.
    Cli,
    /// An assistant through MCP, by the name it gave.
    Assistant { name: String },
    /// Another app through the AnkiConnect door, by the address it sent.
    Tool { origin: Option<String> },
}

/// What a refusal points to, in the words of each door.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Hint {
    /// Where to find card ids.
    FindIds,
    /// Where to find decks.
    ListDecks,
}

impl Caller {
    /// Who wrote a draft, as it shows beside the draft: at most 120
    /// characters.
    pub(crate) fn by(&self) -> String {
        // Control characters and those that reorder text out first, so a
        // name of nothing else, or of nothing that shows, falls back.
        let plain = |name: &str| -> String {
            let kept: String = name.chars().filter(|&c| !c.is_control() && !crate::names::hides(c)).collect();
            let cut: String = kept.trim().chars().take(kata_core::event::DRAFT_BY_CHARS).collect();
            // What shows after the cut, not before it, decides.
            if cut.chars().all(|c| c.is_whitespace() || crate::names::unseen(c)) {
                String::new()
            } else {
                cut
            }
        };
        let (given, fallback) = match self {
            Self::Cli => return "the kata command".to_string(),
            Self::Assistant { name } => (plain(name), "an assistant"),
            Self::Tool { origin } => (origin.as_deref().map_or_else(String::new, plain), "another app"),
        };
        if given.is_empty() { fallback.to_string() } else { given }
    }

    /// How this caller's cards arrive, by the settings: the person's own go
    /// straight in.
    pub(crate) fn arrival(&self, lib: &Library) -> Result<Arrival, ApiError> {
        Ok(match self {
            Self::Cli => Arrival::Straight,
            Self::Assistant { .. } => lib.workload()?.assistant_cards,
            Self::Tool { .. } => lib.workload()?.tool_cards,
        })
    }

    /// The next step a refusal names, in this door's words.
    pub(crate) const fn hint(&self, hint: Hint) -> &'static str {
        match (self, hint) {
            (Self::Cli, Hint::FindIds) => "`kata find` lists ids.",
            (Self::Assistant { .. }, Hint::FindIds) => "find_cards lists ids.",
            (Self::Tool { .. }, Hint::FindIds) => "findNotes lists ids.",
            (Self::Cli, Hint::ListDecks) => "`kata decks` lists decks.",
            (Self::Assistant { .. }, Hint::ListDecks) => "list_decks lists decks; create_deck makes one.",
            (Self::Tool { .. }, Hint::ListDecks) => "deckNames lists decks; createDeck makes one.",
        }
    }
}

/// Where requests are answered.
pub trait Backend: Send + Sync {
    /// Answers `request` from `caller`.
    ///
    /// # Errors
    /// The request refused, in words for the caller.
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError>;
}

/// The library opened directly: for the `kata` command while Kata is
/// closed, and for tests.
pub struct Direct {
    library: Mutex<Library>,
    /// Kata's folder, where imports take turns with other processes.
    folder: Option<PathBuf>,
}

impl Direct {
    #[must_use]
    pub const fn new(library: Library) -> Self {
        Self { library: Mutex::new(library), folder: None }
    }

    /// The library in Kata's `folder`, opened by one of several processes
    /// that may use it at once (each `kata` command, each MCP session).
    #[must_use]
    pub fn in_folder(library: Library, folder: &Path) -> Self {
        Self { library: Mutex::new(library), folder: Some(folder.to_owned()) }
    }
}

impl Backend for Direct {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        // A panic while it was held left nothing half-written: every write
        // is one transaction.
        // An import reads what earlier imports added, plans, and writes: two
        // processes doing so at once would each add the same new rows.
        let _turn = match (&self.folder, &request) {
            (Some(folder), Request::Import { .. }) => Some(import_turn(folder)?),
            _ => None,
        };
        let mut library = self.library.lock().unwrap_or_else(PoisonError::into_inner);
        crate::ops::run(&mut library, caller, request)
    }
}

/// Waits for, then holds until dropped, the turn to import into the
/// library in `folder` (the system lets go however the process ends).
fn import_turn(folder: &Path) -> Result<std::fs::File, ApiError> {
    let failed = |e: std::io::Error| ApiError::Failed(format!("Kata's import turn can't be taken: {e}."));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(crate::lock::IMPORT_LOCK_FILE))
        .map_err(failed)?;
    file.lock().map_err(failed)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::Caller;

    #[test]
    fn a_name_of_only_control_characters_falls_back() {
        assert_eq!(Caller::Assistant { name: "\u{7}".into() }.by(), "an assistant");
        assert_eq!(Caller::Tool { origin: Some("\u{80} ".into()) }.by(), "another app");
        assert_eq!(Caller::Assistant { name: " Claude\u{7} ".into() }.by(), "Claude");
    }

    #[test]
    fn a_name_that_shows_nothing_falls_back_and_none_reorders_the_drafts_line() {
        assert_eq!(Caller::Assistant { name: "\u{200B}\u{200B}".into() }.by(), "an assistant");
        assert_eq!(Caller::Tool { origin: Some("\u{FEFF}".into()) }.by(), "another app");
        assert_eq!(Caller::Assistant { name: "\u{202E}Claude".into() }.by(), "Claude");
        let hidden_first = "\u{200B}".repeat(120) + "Claude";
        assert_eq!(
            Caller::Assistant { name: hidden_first }.by(),
            "an assistant",
            "only what shows after the cut counts"
        );
    }
}
