// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every command by name, for a page with no Tauri: the web demo. Each
//! takes its arguments named as the page sends them (camelCase) and
//! answers in the JSON the app's own command gives. Commands run one at a
//! time, in the order sent.
//!
//! The app queues answers and an editor's edits and writes them behind the
//! page. A browser worker has no threads, so here answers are written at
//! once, keeping their tickets, and an editor's edits wait until a command
//! the app runs after its queue (the same commands, by [`AFTER_WRITES`]),
//! an answer or an undo (written after them, as queued behind them in the
//! app), the editor's settle (through its own last edit), or
//! [`Demo::write_waiting`] once the page's timer fires. Leaving without
//! saving still saves nothing.

use std::collections::BTreeMap;

use kata_core::event::CardField;
use kata_core::ids::{CardId, EventId};
use kata_core::store::Library;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::queued::{CardRecords, Editor, Queued, Ticket, WriteState, lasting};
use crate::{
    Accents, BrowseInput, CardEdit, CardInput, CommandError, DayInput, Grade, PromptInput, ScopeInput,
    StudyInput, StudyMode, drafts,
};

/// What a browser build never offers (decision 146): each screen that
/// would call these is hidden there, and a call that comes all the same is
/// refused in plain words.
pub const NOT_IN_THE_DEMO: &[&str] = &[
    "connections_get",
    "connections_set",
    "connections_new_key",
    "install_cli",
    "import_begin",
    "import_chunk",
    "import_dropped",
    "import_text",
    "import_plan",
    "import_cards",
    "import_card",
    "import_notes",
    "import_tags",
    "import_start",
    "import_progress",
    "import_stop",
    "import_forget",
    "media_text",
    "sync_status",
    "sync_choose",
    "sync_icloud",
    "sync_device_only",
    "sync_now",
    "sync_use_folder",
    "backups",
    "restore_backup",
    "unused_media",
    "remove_unused",
    "libraries",
    "open_library",
    "export_library",
    "add_media",
    "clang_format",
    "keep_clang_format",
    "rustfmt",
    "quit_held",
    "retry_quit",
    "quit_anyway",
];

/// The commands the app runs only once what is queued before them is
/// written, waiting edits at once: as the app's own, so a read after an
/// edit sees it and a read that doesn't wait doesn't write it.
pub const AFTER_WRITES: &[&str] = &[
    "hidden_decks",
    "decks",
    "browse",
    "browse_at",
    "tags_used",
    "draft_counts",
    "draft_ids",
    "draft_cards",
    "stats",
    "workload",
    "rewind_points",
    "rewind_preview",
    "rewinds",
    "study",
    "today",
    "catching_up",
    "study_card",
    "rewind",
    "card_for_edit",
    "keep_cards",
    "discard_cards",
    "add_cards",
    "edit_card",
    "suspend_card",
    "retry_writes",
];

/// Of [`AFTER_WRITES`], those the app doesn't run past a write that has
/// failed: its direct writes. Its reads go on regardless, and a retry
/// answers too, the queue's state saying whether it worked.
const STOPPED_BY_A_FAILED_WRITE: &[&str] =
    &["keep_cards", "discard_cards", "add_cards", "edit_card", "suspend_card"];

/// What the page is told when it asks for something only the app does.
pub const ONLY_IN_THE_APP: &str = "The web demo doesn't do this; the app does.";

/// Answers in the app's write queue keep this many tickets.
const TICKETS_KEPT: usize = 10_000;

/// An editor's edit, waiting to be written.
struct WaitingEdit {
    card: CardId,
    editor: Editor,
    number: u64,
    seen: String,
    fields: Vec<CardField>,
}

/// The library and what the demo keeps of its writes, as each command runs
/// on them.
pub struct Demo {
    lib: Library,
    next_ticket: u64,
    reviews: BTreeMap<Ticket, EventId>,
    gone: Vec<Ticket>,
    next_edit: u64,
    waiting: Vec<WaitingEdit>,
    cards: CardRecords,
    /// Why the edit at the head of the waiting ones couldn't be written,
    /// until it is written or discarded (typing into it again keeps it).
    failed: Option<String>,
}

fn args<T: DeserializeOwned>(value: Value) -> Result<T, CommandError> {
    serde_json::from_value(value).map_err(|e| CommandError::BadInput { message: e.to_string() })
}

fn answer<T: serde::Serialize>(value: T) -> Result<Value, CommandError> {
    serde_json::to_value(value).map_err(|e| CommandError::Failed { message: e.to_string() })
}

/// The arguments a command takes, by name, decoded as the app's would be.
macro_rules! take {
    ($value:expr, { $($field:ident : $ty:ty),* $(,)? }) => {{
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Args { $($field: $ty),* }
        let Args { $($field),* } = args::<Args>($value)?;
        ($($field),*)
    }};
}

impl Demo {
    /// The demo on `lib`, with nothing written yet.
    #[must_use]
    pub fn new(lib: Library) -> Self {
        Self {
            lib,
            next_ticket: 0,
            reviews: BTreeMap::new(),
            gone: Vec::new(),
            next_edit: 0,
            waiting: Vec::new(),
            cards: CardRecords::default(),
            failed: None,
        }
    }

    /// The library, once the demo is done with it.
    #[must_use]
    pub fn into_library(self) -> Library {
        self.lib
    }

    /// Whether no deck or collection was ever made in the library, deleted
    /// ones included. The page adds the sample decks to a new library only,
    /// so archiving or deleting them all doesn't bring them back.
    ///
    /// # Errors
    /// Database errors.
    pub fn is_new(&self) -> Result<bool, CommandError> {
        Ok(!self.lib.has_ever_held_decks()?)
    }

    /// Whether an editor's edit is waiting to be written.
    #[must_use]
    pub fn has_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Write every waiting edit, oldest first; what came of each is kept
    /// for its editor's settle.
    ///
    /// # Errors
    /// `Failed` when one couldn't be written for now: it and those after it
    /// still wait.
    pub fn write_waiting(&mut self) -> Result<(), CommandError> {
        self.write_first(self.waiting.len())
    }

    /// Write the first `count` waiting edits, oldest first, as
    /// [`Self::write_waiting`] does; those after them keep waiting.
    fn write_first(&mut self, count: usize) -> Result<(), CommandError> {
        for _ in 0..count.min(self.waiting.len()) {
            let edit = &self.waiting[0];
            let from = self.cards.stamp_for(edit.card, &edit.editor, &edit.seen);
            let outcome = crate::write_edit(&mut self.lib, edit.card, &from, edit.fields.clone());
            if let Err(e) = &outcome
                && !lasting(e)
            {
                self.failed = Some(crate::queued::failure_message(e));
                return Err(e.clone());
            }
            let edit = self.waiting.remove(0);
            self.failed = None;
            self.cards.written(edit.card, &edit.editor, edit.number, &edit.seen, outcome);
        }
        Ok(())
    }

    /// Run `name` with `value` as the app would.
    ///
    /// # Errors
    /// The command's own; `BadInput` for arguments that aren't its;
    /// `Failed` for a command only the app offers, or one no build has.
    pub fn call(&mut self, name: &str, value: Value) -> Result<Value, CommandError> {
        // An answer or an undo is queued behind any waiting edit in the app,
        // so it is written after it here too.
        // Writes and answers wait on an edit that can't be written yet; the
        // app's reads go on past it, as the queue's state says why.
        if AFTER_WRITES.contains(&name) || matches!(name, "review" | "retract") {
            let written = self.write_waiting();
            if STOPPED_BY_A_FAILED_WRITE.contains(&name) || matches!(name, "review" | "retract") {
                written?;
            }
        }
        match name {
            "review" => self.review(value),
            "retract" => self.retract(value),
            "settle_writes" => answer(WriteState {
                saving: false,
                failed: self.failed.clone(),
                gone: std::mem::take(&mut self.gone),
            }),
            "edit_card_later" => self.edit_card_later(value),
            "discard_edit" => {
                let (id, editor) = take!(value, { id: String, editor: String });
                let (card, editor) = (crate::card_id(&id)?, editor.parse::<Editor>()?);
                let head = self.waiting.first().map(|w| w.number);
                self.waiting.retain(|w| !(w.card == card && w.editor == editor));
                if self.waiting.first().map(|w| w.number) != head {
                    self.failed = None;
                }
                self.cards.forget(card, &editor);
                answer(())
            }
            "settle_edit" | "flush_edit" => {
                // Through this editor's last edit only, as the app's queue
                // does: another editor's later edit can still be left.
                let (id, editor) = take!(value, { id: String, editor: String });
                let (card, editor) = (crate::card_id(&id)?, editor.parse::<Editor>()?);
                let through = self.waiting.iter().rposition(|w| w.card == card && w.editor == editor);
                self.write_first(through.map_or(0, |at| at + 1))?;
                answer(self.cards.settled_for(card, &editor))
            }
            other if NOT_IN_THE_DEMO.contains(&other) => {
                Err(CommandError::Failed { message: ONLY_IN_THE_APP.into() })
            }
            other => on_library(&mut self.lib, other, value),
        }
    }

    /// An answer, written at once; its ticket undoes it. One whose card
    /// was deleted, or no longer asks the prompt, is told gone once.
    fn review(&mut self, value: Value) -> Result<Value, CommandError> {
        let (prompt, grade, mode, duration_ms) =
            take!(value, { prompt: PromptInput, grade: Grade, mode: StudyMode, duration_ms: u32 });
        let prompt = crate::prompt_ref(&prompt)?;
        let ticket = Ticket::new(self.next_ticket);
        self.next_ticket += 1;
        match self.lib.review(prompt, grade, mode, duration_ms).map_err(CommandError::or_gone) {
            Ok(reviewed) => {
                self.reviews.insert(ticket, reviewed.review);
                if self.reviews.len() > TICKETS_KEPT {
                    self.reviews.pop_first();
                }
            }
            Err(e) if lasting(&e) => self.gone.push(ticket),
            Err(e) => return Err(e),
        }
        answer(Queued { ticket })
    }

    /// Undo the answer `ticket` names; one that was never written is let
    /// be, as the app's queue does.
    fn retract(&mut self, value: Value) -> Result<Value, CommandError> {
        let ticket: Ticket = take!(value, { ticket: String }).parse()?;
        if let Some(review) = self.reviews.remove(&ticket) {
            match crate::retract_event(&mut self.lib, review) {
                Err(e) if !lasting(&e) => {
                    self.reviews.insert(ticket, review);
                    return Err(e);
                }
                _ => {}
            }
        }
        answer(())
    }

    /// An editor's edit, checked now and written later; its number.
    fn edit_card_later(&mut self, value: Value) -> Result<Value, CommandError> {
        let (id, editor, seen, edit) =
            take!(value, { id: String, editor: String, seen: String, edit: CardEdit });
        let editor: Editor = editor.parse()?;
        let (card, seen, fields) = crate::checked_edit(&id, &seen, edit)?;
        let number = self.next_edit;
        self.next_edit += 1;
        // Only this editor's edit from the same read, with no edit of the
        // card by another editor after it, takes the new one's place.
        let same = self.waiting.iter().rposition(|w| w.card == card && w.editor == editor).filter(|&at| {
            self.waiting[at].seen == seen && !self.waiting[at + 1..].iter().any(|w| w.card == card)
        });
        match same {
            Some(at) => (self.waiting[at].number, self.waiting[at].fields) = (number, fields),
            None => self.waiting.push(WaitingEdit { card, editor, number, seen, fields }),
        }
        answer(number)
    }
}

/// The commands that are the library's alone, as the app runs them.
fn on_library(lib: &mut Library, name: &str, value: Value) -> Result<Value, CommandError> {
    match name {
        "app_info" => answer(crate::app_info()),
        "decks" => answer(crate::decks(lib, &take!(value, { day: DayInput }))?),
        "hidden_decks" => answer(crate::hidden_decks(lib, &take!(value, { day: DayInput }))?),
        "stats" => answer(crate::stats(lib, &take!(value, { day: DayInput }))?),
        "today" => answer(crate::today(lib, &take!(value, { day: DayInput }))?),
        "catching_up" => answer(crate::catching_up(lib, &take!(value, { day: DayInput }))?),
        "collections" => answer(crate::collections(lib)?),
        "browse" => {
            let (query, after, limit) =
                take!(value, { query: BrowseInput, after: Option<String>, limit: u32 });
            answer(crate::browse(lib, query, after.as_deref(), limit)?)
        }
        "browse_at" => {
            let (query, index, limit) = take!(value, { query: BrowseInput, index: u32, limit: u32 });
            answer(crate::browse_at(lib, query, index, limit)?)
        }
        "tags_used" => answer(crate::tags_used(lib, take!(value, { deck: Option<String> }).as_deref())?),
        "card" => answer(crate::card(lib, &take!(value, { id: String }))?),
        "create_deck" => {
            let (name, collection) = take!(value, { name: String, collection: Option<String> });
            answer(crate::create_deck(lib, &name, collection.as_deref())?)
        }
        "create_collection" => answer(crate::create_collection(lib, &take!(value, { name: String }))?),
        "rename_deck" => {
            let (id, name) = take!(value, { id: String, name: String });
            answer(crate::rename_deck(lib, &id, &name)?)
        }
        "rename_collection" => {
            let (id, name) = take!(value, { id: String, name: String });
            answer(crate::rename_collection(lib, &id, &name)?)
        }
        "move_decks" => {
            let (ids, parent, collection) =
                take!(value, { ids: Vec<String>, parent: Option<String>, collection: Option<String> });
            answer(crate::move_decks(lib, &ids, parent.as_deref(), collection.as_deref())?)
        }
        "move_decks_to_new" => {
            let (ids, name) = take!(value, { ids: Vec<String>, name: String });
            answer(crate::move_decks_to_new(lib, &ids, &name)?)
        }
        "archive_decks" => answer(crate::archive_decks(lib, &take!(value, { ids: Vec<String> }))?),
        "set_archived" => {
            let (kind, id, archived) = take!(value, { kind: String, id: String, archived: bool });
            answer(crate::set_archived(lib, &kind, &id, archived)?)
        }
        "delete_counts" => answer(crate::delete_counts(lib, &take!(value, { ids: Vec<String> }))?),
        "delete_decks" => answer(crate::delete_decks(lib, &take!(value, { ids: Vec<String> }))?),
        "collection_counts" => answer(crate::collection_counts(lib, &take!(value, { id: String }))?),
        "delete_collection" => {
            let (id, keep_decks) = take!(value, { id: String, keep_decks: bool });
            answer(crate::delete_collection(lib, &id, keep_decks)?)
        }
        "archived" => answer(crate::archived(lib)?),
        "recently_deleted" => answer(crate::recently_deleted(lib)?),
        "restore_deleted" => {
            let (kind, id) = take!(value, { kind: String, id: String });
            answer(crate::restore_deleted(lib, &kind, &id)?)
        }
        "draft_counts" => answer(drafts::draft_counts(lib)?),
        "draft_ids" => answer(drafts::draft_ids(lib)?),
        "draft_cards" => answer(drafts::draft_cards(lib, &take!(value, { ids: Vec<String> }))?),
        "keep_cards" => {
            let (ids, shown) =
                take!(value, { ids: Vec<String>, shown: std::collections::HashMap<String, String> });
            answer(drafts::keep_cards(lib, &ids, &shown)?)
        }
        "discard_cards" => {
            let (ids, shown) =
                take!(value, { ids: Vec<String>, shown: std::collections::HashMap<String, String> });
            answer(drafts::discard_cards(lib, &ids, &shown)?)
        }
        _ => studying(lib, name, value),
    }
}

/// Studying, settings, editing and rewinding.
fn studying(lib: &mut Library, name: &str, value: Value) -> Result<Value, CommandError> {
    match name {
        "study" => {
            let (query, after, limit) =
                take!(value, { query: StudyInput, after: Option<String>, limit: u32 });
            answer(crate::study(lib, &query, after.as_deref(), limit)?)
        }
        "study_card" => {
            let (id, mode) = take!(value, { id: String, mode: StudyMode });
            answer(crate::study_card(lib, &id, mode)?)
        }
        "workload" => answer(crate::workload(lib)?),
        "set_setting" => {
            let (name, value) = take!(value, { name: String, value: String });
            answer(crate::set_setting(lib, &name, &value)?)
        }
        "set_deck_course" => {
            let (deck, assessments, nice) =
                take!(value, { deck: String, assessments: Option<Vec<String>>, nice: Option<bool> });
            answer(crate::set_deck_course(lib, &deck, assessments, nice)?)
        }
        "set_deck_language" => {
            let (deck, language) = take!(value, { deck: String, language: String });
            answer(crate::set_deck_language(lib, &deck, &language)?)
        }
        "check_typed" => {
            let (prompt, given, accents) =
                take!(value, { prompt: PromptInput, given: String, accents: Accents });
            answer(crate::check_typed(lib, &prompt, &given, accents)?)
        }
        "next_due" => {
            let (scope, day) = take!(value, { scope: ScopeInput, day: DayInput });
            answer(crate::next_due(lib, &scope, &day)?)
        }
        "add_cards" => {
            let (deck, cards) = take!(value, { deck: String, cards: Vec<CardInput> });
            answer(crate::add_cards(lib, &deck, cards)?)
        }
        "preview_card" => answer(crate::preview_card(lib, &take!(value, { card: CardInput }))?),
        "card_for_edit" => answer(crate::card_for_edit(lib, &take!(value, { id: String }))?),
        "edit_card" => {
            let (id, seen, edit) = take!(value, { id: String, seen: String, edit: CardEdit });
            answer(crate::edit_card(lib, &id, &seen, edit)?)
        }
        "suspend_card" => {
            let (id, on) = take!(value, { id: String, on: bool });
            answer(crate::suspend_card(lib, &id, on)?)
        }
        "rewind_points" => answer(crate::rewind_points(lib)?),
        "rewind_preview" => answer(crate::rewind_preview(lib, &take!(value, { point: String }))?),
        "rewind" => answer(crate::rewind(lib, &take!(value, { point: String }), &|_, _| {})?),
        // A rewind here runs within its own call, so none is under way
        // between calls: the app's answer when it is idle.
        "rewind_progress" => answer(Option::<()>::None),
        "rewinds" => answer(crate::rewinds(lib)?),
        // The app's life: nothing to wait for, notice or start here.
        "retry_writes" | "launched" | "watch_library" => answer(()),
        "opening_notices" | "kept_written" => answer(Vec::<()>::new()),
        "first_launch" => answer(false),
        other => Err(CommandError::Failed { message: format!("no command {other}") }),
    }
}

/// What starting the demo again clears: the storage found; nothing in a
/// browser with none (`none_here`); and an error, never a start again that
/// says it cleared, when the storage is there but can't be reached (held
/// by another worker, say), since what it keeps would come back.
///
/// # Errors
/// The storage's own, when it is there but couldn't be reached.
pub fn to_clear<P, E>(found: Result<P, E>, none_here: impl FnOnce(&E) -> bool) -> Result<Option<P>, E> {
    match found {
        Ok(storage) => Ok(Some(storage)),
        Err(e) if none_here(&e) => Ok(None),
        Err(e) => Err(e),
    }
}
