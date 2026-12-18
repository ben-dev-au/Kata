// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shapes the app's write queue answers in (and the web demo, which
//! writes at once, answers in too): an answer's ticket, an editor's label,
//! the queue's state and what came of an edit.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::str::FromStr;

use kata_core::ids::CardId;

use serde::{Deserialize, Serialize, Serializer};

use crate::{CommandError, EditOutcomeView};

/// An answer as queued: what undoing it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ticket(u64);

impl Ticket {
    /// The ticket numbered `number`.
    #[must_use]
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    /// Its number.
    #[must_use]
    pub const fn number(self) -> u64 {
        self.0
    }
}

impl fmt::Display for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Ticket {
    type Err = CommandError;

    fn from_str(text: &str) -> Result<Self, CommandError> {
        let digits = !text.is_empty() && text.len() <= 20 && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse().ok()).flatten().map(Ticket).ok_or_else(|| CommandError::BadInput {
            message: format!("not a ticket: {:?}", text.chars().take(24).collect::<String>()),
        })
    }
}

impl Serialize for Editor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Editor {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(|_| serde::de::Error::custom("not an editor label"))
    }
}

impl Serialize for Ticket {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Ticket {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(|_| serde::de::Error::custom("not a ticket"))
    }
}

/// An editor page's own label: the queue keeps each editor's edits of a
/// card apart, and tells each only what came of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Editor(String);

/// The longest editor label taken, in bytes.
const EDITOR_LABEL_MAX: usize = 64;

impl FromStr for Editor {
    type Err = CommandError;

    fn from_str(text: &str) -> Result<Self, CommandError> {
        let fits = (1..=EDITOR_LABEL_MAX).contains(&text.len());
        let plain = text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if fits && plain {
            Ok(Self(text.to_owned()))
        } else {
            Err(CommandError::BadInput {
                message: format!("not an editor label: {:?}", text.chars().take(24).collect::<String>()),
            })
        }
    }
}

/// An answer queued: undo it with `retract(ticket)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queued {
    pub ticket: Ticket,
}

/// How the queue stands, for the page's "Saving" and "Couldn't save".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteState {
    /// Answers or retractions still to be written.
    pub saving: bool,
    /// Why the write at the head of the queue failed; it waits for a retry.
    pub failed: Option<String>,
    /// Answers dropped since last asked: their card was deleted, or no
    /// longer asks that prompt. Each is told once.
    pub gone: Vec<Ticket>,
}

/// What became of an editor's last edit of a card: `edit` is the number
/// queueing it gave, so a result always names the edit it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettledEdit {
    pub edit: u64,
    #[serde(flatten)]
    pub result: Settled,
}

/// An edit written (`outcome`, which may still be a change made elsewhere)
/// or refused when written (`refused`: a deck deleted since it was shown).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Settled {
    Outcome(EditOutcomeView),
    Refused(CommandError),
}

/// A fault that will fail the same way every time: the write is dropped.
#[must_use]
pub fn lasting(e: &CommandError) -> bool {
    !matches!(e, CommandError::Failed { .. } | CommandError::OpenFailed(_))
}

/// A card's own writes remembered, so an edit sent with a stamp one of them
/// replaced isn't taken for a change made elsewhere.
const STAMPS_KEPT: usize = 64;

/// Editors of one card whose last result is remembered: far more than can
/// be open on it at once.
const EDITORS_KEPT: usize = 64;

/// What each card's queued edits have done: the writes made of it, so an
/// editor's next edit goes on from its own last write, and each editor's
/// last result, for its settle.
#[derive(Debug, Default)]
pub struct CardRecords {
    cards: HashMap<CardId, CardRecord>,
}

/// What a card's edits have done.
#[derive(Debug, Default)]
struct CardRecord {
    /// Each editor's last edit written: its number and what came of it,
    /// the editor heard from last at the back.
    settled: VecDeque<(Editor, SettledEdit)>,
    /// The queue's own writes of the card, oldest first.
    ours: VecDeque<OwnWrite>,
}

/// One of the queue's own writes of a card: the stamp it replaced, the
/// stamp it gave, and the editor that made it.
#[derive(Debug)]
struct OwnWrite {
    from: String,
    to: String,
    editor: Editor,
}

impl CardRecords {
    /// The stamp an edit of `card` by `editor`, sent with `seen`, goes
    /// from. One a write of the same editor's replaced was sent before its
    /// page heard of that write, so it goes from the stamp the editor's
    /// last write gave, not as a change made elsewhere. That stamp moved on
    /// only for the fields the editor wrote. Any other edit goes from
    /// `seen`, so another editor's change since, to any field it sets or to
    /// the kind, is met as one made elsewhere (decision 101).
    #[must_use]
    pub fn stamp_for(&self, card: CardId, editor: &Editor, seen: &str) -> String {
        let Some(record) = self.cards.get(&card) else { return seen.to_owned() };
        let mine = || record.ours.iter().filter(|w| w.editor == *editor);
        match mine().next_back() {
            Some(last) if mine().any(|w| w.from == seen) => last.to.clone(),
            _ => seen.to_owned(),
        }
    }

    /// Record what writing edit `number` of `card` by `editor`, sent with
    /// `seen`, came to. Call it before anything else is written, so the
    /// stamp it was written from is the one [`CardRecords::stamp_for`]
    /// gave.
    pub fn written(
        &mut self,
        card: CardId,
        editor: &Editor,
        number: u64,
        seen: &str,
        outcome: Result<EditOutcomeView, CommandError>,
    ) {
        let from = self.stamp_for(card, editor, seen);
        let record = self.cards.entry(card).or_default();
        if let Ok(EditOutcomeView::Saved { seen: now }) = &outcome {
            record.ours.push_back(OwnWrite { from, to: now.clone(), editor: editor.clone() });
            if record.ours.len() > STAMPS_KEPT {
                record.ours.pop_front();
            }
        }
        // Any other outcome wrote nothing, so the queue's own writes still
        // go on from their stamps, a card deleted since included, as an
        // edit synced in can bring it back. Those move on only for the
        // fields each wrote, so a change made elsewhere since, to any
        // field, is still met (decision 101).
        let result = match outcome {
            Ok(outcome) => Settled::Outcome(outcome),
            Err(e) => Settled::Refused(e),
        };
        record.forget(editor);
        record.settled.push_back((editor.clone(), SettledEdit { edit: number, result }));
        if record.settled.len() > EDITORS_KEPT {
            record.settled.pop_front();
        }
    }

    /// What came of `editor`'s last edit of `card` written, if any.
    #[must_use]
    pub fn settled_for(&self, card: CardId, editor: &Editor) -> Option<&SettledEdit> {
        self.cards.get(&card)?.settled.iter().find(|(e, _)| e == editor).map(|(_, settled)| settled)
    }

    /// Tell `editor` no more of its edits of `card`: it has left.
    pub fn forget(&mut self, card: CardId, editor: &Editor) {
        if let Some(record) = self.cards.get_mut(&card) {
            record.forget(editor);
        }
    }
}

impl CardRecord {
    fn forget(&mut self, editor: &Editor) {
        self.settled.retain(|(e, _)| e != editor);
    }
}

/// A write's fault in words, for the log and for the queue's state.
#[must_use]
pub fn failure_message(e: &CommandError) -> String {
    match e {
        CommandError::Failed { message } => message.clone(),
        CommandError::OpenFailed(failed) => format!("the library couldn't be opened: {:?}", failed.reason),
        e => format!("{e:?}"),
    }
}
