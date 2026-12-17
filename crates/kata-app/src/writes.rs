// SPDX-License-Identifier: AGPL-3.0-or-later
//! The write queue: answers, retractions and card edits leave the page at
//! once and are written here, in the order queued, by one writer thread.
//! An edit waits half a second after its last change, so typing writes
//! once. When the app quits, what is queued is written in order until a
//! write fails; what is left then waits on the page's answer (`quitting`).
//!
//! Input is checked when queued. When written, a fault that will always
//! fail (the card is gone, the edit can't be made) drops the item and says
//! so; a disk or busy fault stops the queue at that item until it is tried
//! again, so nothing is written out of order.
//!
//! The writer takes the library's lock one item at a time. Nothing here
//! waits while holding it: waits are on the queue's own lock.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use kata_core::event::CardField;
use kata_core::ids::{CardId, EventId, PromptRef};
use kata_core::model::{Grade, StudyMode};
use kata_core::store::Library;
use serde::{Deserialize, Serialize, Serializer};

use crate::commands::{self, CardEdit, CommandError, EditOutcomeView, PromptInput};
use crate::state::Shared;
use crate::unsaved::{Kept, Notice, Waiting};

/// How long an edit waits after its last change before it is written.
pub const EDIT_DELAY_MS: u64 = 500;

/// Written answers remembered for undoing: far more than a session's undo
/// can reach (it undoes the last answer only).
const TICKETS_KEPT: usize = 10_000;

/// A card's own writes remembered, so an edit sent with a stamp one of them
/// replaced isn't taken for a change made elsewhere.
const STAMPS_KEPT: usize = 64;

/// Editors of one card whose last result is remembered: far more than can
/// be open on it at once.
const EDITORS_KEPT: usize = 64;

/// An answer as queued: what undoing it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ticket(u64);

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

#[derive(Debug, Clone)]
enum Item {
    Review {
        ticket: Ticket,
        prompt: PromptRef,
        grade: Grade,
        mode: StudyMode,
        duration_ms: u32,
        at_ms: i64,
    },
    Retract {
        ticket: Ticket,
    },
    Edit {
        card: CardId,
        editor: Editor,
        number: u64,
        seen: String,
        fields: Vec<CardField>,
        ready_at: Instant,
    },
}

impl Item {
    fn is_answer(&self) -> bool {
        !matches!(self, Self::Edit { .. })
    }

    fn edits(&self, card: CardId) -> bool {
        matches!(self, Self::Edit { card: c, .. } if *c == card)
    }

    /// An edit of `card` from `editor`.
    fn edits_from(&self, card: CardId, editor: &Editor) -> bool {
        matches!(self, Self::Edit { card: c, editor: e, .. } if *c == card && e == editor)
    }
}

#[derive(Debug)]
struct Entry {
    seq: u64,
    item: Item,
}

/// What a card's edits have done.
#[derive(Debug, Default)]
struct CardRecord {
    /// Each editor's last edit written: its number and what came of it,
    /// the editor heard from last at the back.
    settled: VecDeque<(Editor, SettledEdit)>,
    /// This queue's own writes of the card, oldest first.
    ours: VecDeque<OwnWrite>,
}

/// One of this queue's own writes of a card: the stamp it replaced, the
/// stamp it gave, and the editor that made it.
#[derive(Debug)]
struct OwnWrite {
    from: String,
    to: String,
    editor: Editor,
}

#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools, reason = "separate states, each read under the queue's one lock")]
struct Queue {
    items: VecDeque<Entry>,
    next_seq: u64,
    /// Items before this are written now, waiting edits included.
    urgent: u64,
    /// The head is being written.
    in_flight: bool,
    /// The writes kept last time are being written, ahead of the head,
    /// which waits meanwhile and may still be changed or dropped.
    writing_kept: bool,
    failed: Option<String>,
    gone: Vec<Ticket>,
    /// Files taken in that couldn't be removed, the page has heard of,
    /// to record as told once no replay is writing the kept file.
    heard: Vec<String>,
    reviews: BTreeMap<Ticket, EventId>,
    next_ticket: u64,
    next_edit: u64,
    cards: HashMap<CardId, CardRecord>,
    writer: bool,
    closed: bool,
    /// A library is being opened in place of the one these are written
    /// to: nothing is taken meanwhile.
    switching: bool,
    /// Quitting anyway has taken the items to keep: from then they are the
    /// kept file's, and none is dropped here.
    keeping: bool,
    /// The writer takes nothing: only the drain on quitting writes. Set by
    /// debug builds' quit test.
    held: bool,
    /// Writes kept from quitting last time that opening couldn't write:
    /// still in their file, and written before anything queued here, as the
    /// head of the queue. How many of each wait.
    kept: Option<Unsaved>,
    /// What writing them found, for the page once they are all written.
    kept_found: Vec<Notice>,
    /// They last stopped because another Kata holds the data folder.
    kept_elsewhere: bool,
    /// Writes kept from quitting last time that opening couldn't write, as
    /// this Kata couldn't hold the data folder alone: still in their file,
    /// and none of the writer's. Only reads that offer cards wait, while
    /// answers are among them; this session's own writes go on. Try again
    /// hands them to the writer.
    unguarded: Option<Unguarded>,
    /// They are with the writer again: if the folder still isn't held
    /// alone, they wait as they did, and nothing fails.
    retrying_unguarded: bool,
}

impl CardRecord {
    fn settled_for(&self, editor: &Editor) -> Option<&SettledEdit> {
        self.settled.iter().find(|(e, _)| e == editor).map(|(_, settled)| settled)
    }

    fn remember(&mut self, editor: &Editor, settled: SettledEdit) {
        self.forget(editor);
        self.settled.push_back((editor.clone(), settled));
        if self.settled.len() > EDITORS_KEPT {
            self.settled.pop_front();
        }
    }

    fn forget(&mut self, editor: &Editor) {
        self.settled.retain(|(e, _)| e != editor);
    }
}

impl Queue {
    fn push(&mut self, item: Item) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.items.push_back(Entry { seq, item });
        seq
    }

    /// Whether everything queued before `seq` is written, and, if `kept`,
    /// the writes kept from last time too. Those are written first, so
    /// nothing queued here is written before them.
    fn reached(&self, seq: u64, kept: bool) -> bool {
        !(kept && self.kept.is_some()) && self.items.front().is_none_or(|head| head.seq >= seq)
    }

    /// What is still to write, by kind: the writes kept from last time too.
    fn left(&self) -> Unsaved {
        Unsaved::of(self.items.iter().map(|q| &q.item)).and(self.kept.unwrap_or_default())
    }

    /// The head, if the writer may take it now; or how long until it may.
    fn ready(&self) -> Result<(), Option<Duration>> {
        let Some(head) = self.items.front() else { return Err(None) };
        if self.failed.is_some() || self.in_flight || self.writing_kept || self.held {
            return Err(None);
        }
        match &head.item {
            Item::Edit { ready_at, .. } if head.seq >= self.urgent => {
                let wait = ready_at.saturating_duration_since(Instant::now());
                if wait.is_zero() { Ok(()) } else { Err(Some(wait)) }
            }
            _ => Ok(()),
        }
    }
}

/// Writes kept last time that wait as this Kata doesn't hold the data
/// folder alone, and whether that is because another Kata holds it, or
/// because no lock on it can be had here.
#[derive(Debug)]
struct Unguarded {
    waiting: Waiting,
    elsewhere: bool,
}

/// Why waiting for the queue stopped short.
struct Stopped {
    /// The head's fault, or that the app is quitting.
    message: String,
    /// The answers that can't be written yet, when the head failed with
    /// some still queued or kept.
    answers_waiting: Option<u32>,
    /// Those kept wait because another Kata holds the data folder.
    elsewhere: bool,
}

/// Writes refused while a library opens: see [`Shared::taking_no_writes`].
pub(crate) struct TakingNoWrites<'a>(&'a Writes);

impl Drop for TakingNoWrites<'_> {
    fn drop(&mut self) {
        self.0.lock().switching = false;
        // The writer may have kept writes of the library now open to write.
        self.0.changed.notify_all();
    }
}

/// The queue, held by [`Shared`] beside the library.
#[derive(Default)]
pub struct Writes {
    queue: Mutex<Queue>,
    changed: Condvar,
    /// Debug builds, for tests: run once, the next time a catch-up lets
    /// the queue go, to come between that and what follows.
    #[cfg(debug_assertions)]
    caught_up: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Writes {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The queue, to add to: refused once the app is quitting, as nothing
    /// added after the drain would be written.
    fn open(&self) -> Result<MutexGuard<'_, Queue>, CommandError> {
        let queue = self.lock();
        if queue.closed {
            return Err(CommandError::Failed { message: "the app is quitting".into() });
        }
        if queue.switching {
            return Err(CommandError::Failed {
                message: "Kata is opening another library; try again once it has".into(),
            });
        }
        Ok(queue)
    }

    fn wait<'a>(&self, queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
        self.changed.wait(queue).unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_for<'a>(&self, queue: MutexGuard<'a, Queue>, time: Duration) -> MutexGuard<'a, Queue> {
        self.changed.wait_timeout(queue, time).unwrap_or_else(PoisonError::into_inner).0
    }
}

/// What is still queued, by kind: what quitting now would leave unsaved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unsaved {
    pub answers: u32,
    pub edits: u32,
    pub undos: u32,
}

impl Unsaved {
    /// Nothing is left.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn and(self, more: Self) -> Self {
        Self {
            answers: self.answers.saturating_add(more.answers),
            edits: self.edits.saturating_add(more.edits),
            undos: self.undos.saturating_add(more.undos),
        }
    }

    fn of<'a>(items: impl Iterator<Item = &'a Item>) -> Self {
        let mut unsaved = Self::default();
        for item in items {
            let count = match item {
                Item::Review { .. } => &mut unsaved.answers,
                Item::Edit { .. } => &mut unsaved.edits,
                Item::Retract { .. } => &mut unsaved.undos,
            };
            *count = count.saturating_add(1);
        }
        unsaved
    }
}

/// One item, ready to write: a retraction knows its review by now.
enum Job {
    Review { prompt: PromptRef, grade: Grade, mode: StudyMode, duration_ms: u32, at_ms: i64 },
    Retract(Option<EventId>),
    Edit { card: CardId, seen: String, fields: Vec<CardField> },
}

/// What writing an item did.
pub(crate) enum Done {
    Review(EventId),
    Retract,
    Edit(EditOutcomeView),
}

/// The stamp an edit of `card` by `editor`, sent with `seen`, goes from.
/// One a write of the same editor's replaced was sent before its page heard
/// of that write, so it goes from the stamp the editor's last write gave,
/// not as a change made elsewhere. That stamp moved on only for the fields
/// the editor wrote. Any other edit goes from `seen`, so another editor's
/// change since, to any field it sets or to the kind, is met as one made
/// elsewhere (decision 101).
fn stamp_for(queue: &Queue, card: CardId, editor: &Editor, seen: &str) -> String {
    let Some(record) = queue.cards.get(&card) else { return seen.to_owned() };
    let mine = || record.ours.iter().filter(|w| w.editor == *editor);
    match mine().next_back() {
        Some(last) if mine().any(|w| w.from == seen) => last.to.clone(),
        _ => seen.to_owned(),
    }
}

/// Write one item kept from quitting through the queue's own write path.
///
/// # Errors
/// As the queue's own write of it.
pub(crate) fn write_kept(lib: &mut Library, item: &Kept) -> Result<Done, CommandError> {
    let job = match item {
        Kept::Review { prompt, grade, mode, duration_ms, at_ms, .. } => Job::Review {
            prompt: *prompt,
            grade: *grade,
            mode: *mode,
            duration_ms: *duration_ms,
            at_ms: *at_ms,
        },
        Kept::Retract { review, .. } => Job::Retract(*review),
        Kept::Edit { card, seen, fields, .. } => {
            Job::Edit { card: *card, seen: seen.clone(), fields: fields.clone() }
        }
    };
    job.write(lib)
}

impl Job {
    fn of(queue: &Queue, item: &Item) -> Self {
        match item {
            Item::Review { prompt, grade, mode, duration_ms, at_ms, .. } => Self::Review {
                prompt: *prompt,
                grade: *grade,
                mode: *mode,
                duration_ms: *duration_ms,
                at_ms: *at_ms,
            },
            Item::Retract { ticket } => Self::Retract(queue.reviews.get(ticket).copied()),
            Item::Edit { card, editor, seen, fields, .. } => Self::Edit {
                card: *card,
                seen: stamp_for(queue, *card, editor, seen),
                fields: fields.clone(),
            },
        }
    }

    fn write(self, lib: &mut Library) -> Result<Done, CommandError> {
        match self {
            Self::Review { prompt, grade, mode, duration_ms, at_ms } => {
                commands::review_at(lib, prompt, grade, mode, duration_ms, at_ms).map(Done::Review)
            }
            Self::Retract(None) => Ok(Done::Retract),
            Self::Retract(Some(review)) => commands::retract_event(lib, review).map(|()| Done::Retract),
            Self::Edit { card, seen, fields } => {
                commands::write_edit(lib, card, &seen, fields).map(Done::Edit)
            }
        }
    }
}

/// A fault that will fail the same way every time: the item is dropped.
pub(crate) fn lasting(e: &CommandError) -> bool {
    !matches!(e, CommandError::Failed { .. } | CommandError::OpenFailed(_))
}

/// A fault in words for the log.
pub(crate) fn message(e: &CommandError) -> String {
    match e {
        CommandError::Failed { message } => message.clone(),
        CommandError::OpenFailed(failed) => format!("the library couldn't be opened: {:?}", failed.reason),
        e => format!("{e:?}"),
    }
}

/// Record what writing the head did; `true` when it is done with.
fn settle(queue: &mut Queue, item: &Item, result: Result<Done, CommandError>) -> bool {
    match (item, result) {
        (_, Err(e)) if !lasting(&e) => {
            queue.failed = Some(message(&e));
            return false;
        }
        (Item::Review { ticket, .. }, Ok(Done::Review(review))) => {
            queue.reviews.insert(*ticket, review);
            if queue.reviews.len() > TICKETS_KEPT {
                queue.reviews.pop_first();
            }
        }
        (Item::Review { ticket, .. }, Err(_)) => queue.gone.push(*ticket),
        (Item::Edit { card, editor, number, seen, .. }, result) => {
            // The stamp it was written from, as `Job::of` found it: nothing
            // else is written in between.
            let from = stamp_for(queue, *card, editor, seen);
            let record = queue.cards.entry(*card).or_default();
            let outcome = result.and_then(|done| match done {
                Done::Edit(outcome) => Ok(outcome),
                _ => Err(CommandError::Failed { message: "an edit wrote something else".into() }),
            });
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
            record.remember(editor, SettledEdit { edit: *number, result });
        }
        (Item::Retract { .. }, Err(e)) => eprintln!("kata: an undo was dropped: {}", message(&e)),
        (_, Ok(_)) => {}
    }
    true
}

impl Shared {
    fn writes(&self) -> &Writes {
        &self.writes
    }

    /// Queue an answer to `prompt`, given now.
    ///
    /// # Errors
    /// `BadId` or `BadInput` for a prompt that isn't one.
    /// `Failed` once the app is quitting.
    pub fn review_later(
        self: &Arc<Self>,
        prompt: &PromptInput,
        grade: Grade,
        mode: StudyMode,
        duration_ms: u32,
    ) -> Result<Ticket, CommandError> {
        let prompt = commands::prompt_ref(prompt)?;
        let at_ms = self.clock.now_ms();
        let mut queue = self.writes().open()?;
        let ticket = Ticket(queue.next_ticket);
        queue.next_ticket += 1;
        queue.push(Item::Review { ticket, prompt, grade, mode, duration_ms, at_ms });
        self.wake(queue);
        Ok(ticket)
    }

    /// Queue undoing the answer `ticket` named; one never written (or
    /// dropped) is left as it is.
    ///
    /// # Errors
    /// `BadInput` for a ticket that isn't one.
    /// `Failed` once the app is quitting.
    pub fn retract_later(self: &Arc<Self>, ticket: &str) -> Result<(), CommandError> {
        let ticket: Ticket = ticket.parse()?;
        let mut queue = self.writes().open()?;
        queue.push(Item::Retract { ticket });
        self.wake(queue);
        Ok(())
    }

    /// Queue an edit of card `id` by `editor` from the read that gave
    /// `seen`, written [`EDIT_DELAY_MS`] after the last change. A newer edit
    /// from the same editor and the same `seen` replaces one still waiting,
    /// which keeps its place, unless an answer or another editor's edit of
    /// the card was queued after it: each editor's edits stay apart, in order.
    /// The edit's number, as [`SettledEdit`] reports it.
    ///
    /// # Errors
    /// `BadId`; `BadInput` for a `seen` no read gave or an editor label
    /// that isn't one; `TooLarge` naming a field past 256 KB.
    /// `Failed` once the app is quitting.
    pub fn edit_card_later(
        self: &Arc<Self>,
        id: &str,
        editor: &str,
        seen: &str,
        edit: CardEdit,
    ) -> Result<u64, CommandError> {
        let editor: Editor = editor.parse()?;
        let (card, stamp, fields) = commands::checked_edit(id, seen, edit)?;
        let ready_at = Instant::now() + Duration::from_millis(EDIT_DELAY_MS);
        let mut queue = self.writes().open()?;
        let number = queue.next_edit;
        queue.next_edit += 1;
        let in_flight = queue.in_flight;
        // Only this editor's edit from the same read, with nothing queued
        // after it that it would jump: an answer it followed, or another
        // editor's edit of the card. Nor is it checked against another
        // read's stamp.
        let waiting = queue
            .items
            .iter()
            .rposition(|q| q.item.edits_from(card, &editor))
            .filter(|&at| !(at == 0 && in_flight))
            .filter(|&at| !queue.items.iter().skip(at + 1).any(|q| q.item.is_answer() || q.item.edits(card)));
        if let Some(Entry { item: Item::Edit { number: n, seen: s, fields: f, ready_at: r, .. }, .. }) =
            waiting.and_then(|at| queue.items.get_mut(at))
            && *s == stamp
        {
            (*n, *f, *r) = (number, fields, ready_at);
        } else {
            queue.push(Item::Edit { card, editor, number, seen: stamp, fields, ready_at });
        }
        self.wake(queue);
        Ok(number)
    }

    /// Once no answer or retraction is left to write, the queue's head has
    /// failed, or `patience` has passed: how the queue stands.
    pub fn settle_writes(&self, patience: Duration) -> WriteState {
        let writes = self.writes();
        let until = Instant::now() + patience;
        let mut queue = writes.lock();
        loop {
            let kept_answers = queue.kept.is_some_and(|k| k.answers > 0 || k.undos > 0);
            let saving = kept_answers || queue.items.iter().any(|q| q.item.is_answer());
            let left = until.saturating_duration_since(Instant::now());
            if !saving || queue.failed.is_some() || left.is_zero() {
                return WriteState {
                    saving,
                    failed: queue.failed.clone(),
                    gone: std::mem::take(&mut queue.gone),
                };
            }
            queue = writes.wait_for(queue, left);
        }
    }

    /// Once `editor`'s edits of card `id` are written: what came of the
    /// last (written, or refused as a deck deleted since it was shown), or
    /// `None` if it queued none. Another editor's results are never told.
    ///
    /// # Errors
    /// `BadId`; `BadInput` for an editor label that isn't one; `Failed`
    /// while the queue's head has failed with one of the editor's edits of
    /// the card still queued.
    pub fn settle_edit(&self, id: &str, editor: &str) -> Result<Option<SettledEdit>, CommandError> {
        let card = commands::card_id(id)?;
        let editor: Editor = editor.parse()?;
        let writes = self.writes();
        let mut queue = writes.lock();
        loop {
            // The editor's own state first: a write failing after its edits
            // were written is no fault of theirs.
            if !queue.items.iter().any(|q| q.item.edits_from(card, &editor)) {
                return Ok(queue.cards.get(&card).and_then(|r| r.settled_for(&editor)).cloned());
            }
            if let Some(failed) = &queue.failed {
                return Err(CommandError::Failed { message: failed.clone() });
            }
            queue = writes.wait(queue);
        }
    }

    /// Write `editor`'s waiting edit of card `id` now (after what is queued
    /// before it), and say what came of it, as [`Shared::settle_edit`].
    ///
    /// # Errors
    /// As [`Shared::settle_edit`].
    pub fn flush_edit(&self, id: &str, editor: &str) -> Result<Option<SettledEdit>, CommandError> {
        let card = commands::card_id(id)?;
        let label: Editor = editor.parse()?;
        {
            let mut queue = self.writes().lock();
            if let Some(last) = queue.items.iter().rev().find(|q| q.item.edits_from(card, &label)) {
                queue.urgent = queue.urgent.max(last.seq + 1);
                self.writes().changed.notify_all();
            }
        }
        self.settle_edit(id, editor)
    }

    /// Drop `editor`'s queued edits of card `id`, for leaving without
    /// saving: another editor's edits of the card stay. One being written
    /// now is not stopped. A failed head dropped leaves nothing failed, and
    /// the writer goes on to what was behind it.
    ///
    /// # Errors
    /// `BadId`; `BadInput` for an editor label that isn't one; `Failed`
    /// once quitting anyway has taken the queue to keep, the edits kept
    /// with it.
    pub fn discard_edit(&self, id: &str, editor: &str) -> Result<(), CommandError> {
        let card = commands::card_id(id)?;
        let editor: Editor = editor.parse()?;
        let mut queue = self.writes().lock();
        if queue.keeping {
            return Err(CommandError::Failed { message: "the edit is kept for the next open".into() });
        }
        let in_flight = queue.in_flight;
        let head = queue.items.front().map(|q| q.seq);
        let mut at = 0;
        queue.items.retain(|q| {
            let keep = !q.item.edits_from(card, &editor) || (at == 0 && in_flight);
            at += 1;
            keep
        });
        // A failure the head dropped was its own, and goes with it; while
        // the writes kept last time wait ahead of it, the failure is theirs.
        if queue.kept.is_none() && queue.items.front().map(|q| q.seq) != head {
            queue.failed = None;
        }
        // The editor is leaving: what came of its edits is told no more.
        if let Some(record) = queue.cards.get_mut(&card) {
            record.forget(&editor);
        }
        drop(queue);
        self.writes().changed.notify_all();
        Ok(())
    }

    /// Debug builds, for the quit test: the writer takes nothing more, so
    /// everything queued from now is left for the drain on quitting.
    #[cfg(debug_assertions)]
    pub fn hold_writer(&self) {
        self.writes().lock().held = true;
    }

    /// Debug builds, for tests: the writer takes items again after
    /// [`Shared::hold_writer`].
    #[cfg(debug_assertions)]
    pub fn release_writer(&self) {
        self.writes().lock().held = false;
        self.writes().changed.notify_all();
    }

    /// Debug builds, for tests: run `f` once, the next time a catch-up has
    /// let the queue go, before whatever waited on it goes on.
    #[cfg(debug_assertions)]
    pub fn once_caught_up(&self, f: impl FnOnce() + Send + 'static) {
        *self.writes().caught_up.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(f));
    }

    /// Try the failed write at the head of the queue again, and the writes
    /// kept last time that an open without the folder to itself couldn't.
    pub fn retry_writes(&self) {
        let mut queue = self.writes().lock();
        queue.failed = None;
        if let Some(unguarded) = queue.unguarded.take() {
            queue.kept = Some(unguarded.waiting.left);
            queue.retrying_unguarded = true;
        }
        drop(queue);
        self.writes().changed.notify_all();
    }

    /// Run `f` on the library once everything queued before now is written
    /// (waiting edits at once), and the writes kept from last time: for
    /// reads that offer cards to answer, so a card answered is never
    /// offered again. Past a failed head with no answer
    /// waiting, `f` runs all the same.
    ///
    /// # Errors
    /// `AnswersWaiting` while answers can't be written yet (the head
    /// failed, or the writes kept from last time stopped), and `f` is not
    /// run; otherwise as [`Shared::with`].
    pub fn after_writes<T>(
        &self,
        f: impl FnOnce(&mut Library) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        self.after_writes_then(None, f)
    }

    /// As [`Shared::after_writes`], for opening card `id` to edit, which
    /// offers nothing to answer: the answers an open without the folder to
    /// itself couldn't write hold it up only when one of them is to that
    /// card, as an edit written before them could change what they answer.
    /// Answers that can't be written as the head failed, or as the writes
    /// kept from last time stopped, still do.
    ///
    /// # Errors
    /// `BadId`; otherwise as [`Shared::after_writes`].
    pub fn reading_to_edit<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Library) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let card = commands::card_id(id)?;
        self.after_writes_then(Some(card), f)
    }

    /// [`Shared::after_writes`] for a read that offers cards (`None`),
    /// which every answer kept unguarded holds up; or for opening `card` to
    /// edit, which only those to it do.
    fn after_writes_then<T>(
        &self,
        editing: Option<CardId>,
        f: impl FnOnce(&mut Library) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        // Decided under the lock the catch-up ends with: a retry handing
        // the kept answers to the writer can't come between the two counts.
        let waiting = self.catch_up(false, true, |queue, caught| {
            let (kept, stood_down) = queue
                .unguarded
                .as_ref()
                .filter(|u| editing.is_none_or(|card| u.waiting.answered.contains(&card)))
                .map_or((0, false), |u| (u.waiting.left.answers, u.elsewhere));
            // Those that can't be written yet for a fault, or as the writes
            // kept last time stopped: each told by its own reason.
            let (stuck, elsewhere) = match caught {
                Err(Stopped { answers_waiting: Some(answers), elsewhere, .. }) => (answers, elsewhere),
                _ => (0, false),
            };
            // Only the kept answers wait for want of a lock, and none do
            // when this Kata stood down for another, which has the folder.
            let unlocked = if stood_down { 0 } else { kept };
            let answers = stuck + kept;
            (answers > 0).then_some((answers, elsewhere || (stood_down && kept > 0), unlocked))
        });
        if let Some((answers, elsewhere, unlocked)) = waiting {
            return Err(CommandError::AnswersWaiting { answers, elsewhere, unlocked });
        }
        self.with(f)
    }

    /// As [`Shared::after_writes`], without waiting for the writes kept
    /// from last time that are not written yet: for reads that only show
    /// the library, which answer at once while the page says those are
    /// still being saved, and read again once they are.
    ///
    /// # Errors
    /// As [`Shared::with`].
    pub fn after_own_writes<T>(
        &self,
        f: impl FnOnce(&mut Library) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        self.catch_up(false, false, |_, _| ());
        self.with(f)
    }

    /// Run the direct write `f` once everything queued before now is
    /// written, so it never lands before them: a head that has failed is
    /// tried again first.
    ///
    /// # Errors
    /// `Failed` with the head's fault if it fails again (or the app is
    /// quitting), and `f` is not run; otherwise as [`Shared::with`].
    pub fn write_after_writes<T>(
        &self,
        f: impl FnOnce(&mut Library) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        self.catch_up(true, true, |_, caught| caught)
            .map_err(|stopped| CommandError::Failed { message: stopped.message })?;
        self.with(f)
    }

    /// Wait until everything queued before now is written, waiting edits
    /// at once, and if `kept`, the writes kept from last time; `retry`
    /// tries a failed head again first. Then `decide` from how that went,
    /// [`Stopped`] if the queue stopped short (its head failed, or the app
    /// is quitting), under the same lock: nothing changes the queue between
    /// the two.
    fn catch_up<R>(
        &self,
        retry: bool,
        kept: bool,
        decide: impl FnOnce(&Queue, Result<(), Stopped>) -> R,
    ) -> R {
        let (queue, caught) = self.caught_up(retry, kept);
        let decided = decide(&queue, caught);
        drop(queue);
        #[cfg(debug_assertions)]
        if let Some(f) = self.writes().caught_up.lock().unwrap_or_else(PoisonError::into_inner).take() {
            f();
        }
        decided
    }

    /// [`Shared::catch_up`]'s wait, with the lock it ends under.
    fn caught_up(&self, retry: bool, kept: bool) -> (MutexGuard<'_, Queue>, Result<(), Stopped>) {
        let writes = self.writes();
        let mut queue = writes.lock();
        let target = queue.next_seq;
        if queue.reached(target, kept) {
            return (queue, Ok(()));
        }
        if retry {
            queue.failed = None;
        }
        queue.urgent = queue.urgent.max(target);
        writes.changed.notify_all();
        while !queue.reached(target, kept) && queue.failed.is_none() && !queue.closed {
            queue = writes.wait(queue);
        }
        if queue.reached(target, kept) {
            return (queue, Ok(()));
        }
        // Told under the same lock that found the failure, so a retry
        // can't come between the two.
        let answers = queue.left().answers;
        let answers_waiting = (queue.failed.is_some() && answers > 0).then_some(answers);
        let elsewhere = queue.kept.is_some() && queue.kept_elsewhere;
        let message = queue.failed.clone().unwrap_or_else(|| "the app is quitting".into());
        (queue, Err(Stopped { message, answers_waiting, elsewhere }))
    }

    /// Write everything queued, in order, waiting edits included, until a
    /// write fails as a busy or full disk does: it and everything after it
    /// are kept, in order, and counted. For quitting; the writer stops, and
    /// nothing more is queued. Draining again tries the failed write again.
    pub fn drain(&self) -> Unsaved {
        let writes = self.writes();
        let mut queue = writes.lock();
        queue.closed = true;
        queue.failed = None;
        writes.changed.notify_all();
        loop {
            // Another drain (the system quitting while a held quit is
            // tried again) writes its head first: no item is written twice.
            while queue.in_flight || queue.writing_kept {
                queue = writes.wait(queue);
            }
            if queue.kept.is_some() {
                queue = self.write_kept_left(queue);
                if queue.kept.is_some() {
                    break;
                }
                continue;
            }
            let Some(head) = queue.items.front() else { break };
            let (item, job) = (head.item.clone(), Job::of(&queue, &head.item));
            queue.in_flight = true;
            drop(queue);
            let result = self.with(|lib| job.write(lib));
            queue = writes.lock();
            queue.in_flight = false;
            writes.changed.notify_all();
            if !settle(&mut queue, &item, result) {
                break;
            }
            queue.items.pop_front();
        }
        writes.changed.notify_all();
        queue.left()
    }

    /// Everything still queued, in order, as it would be written, for
    /// keeping until the next open; nothing more is queued. For quitting
    /// anyway, after [`Shared::drain`]: once kept, [`Shared::forget_unsaved`].
    pub fn unsaved_items(&self) -> Vec<Kept> {
        let writes = self.writes();
        let mut queue = writes.lock();
        queue.closed = true;
        writes.changed.notify_all();
        while queue.in_flight || queue.writing_kept {
            queue = writes.wait(queue);
        }
        queue.keeping = true;
        queue
            .items
            .iter()
            .map(|q| match &q.item {
                Item::Review { ticket, prompt, grade, mode, duration_ms, at_ms } => Kept::Review {
                    ticket: ticket.0,
                    prompt: *prompt,
                    grade: *grade,
                    mode: *mode,
                    duration_ms: *duration_ms,
                    at_ms: *at_ms,
                },
                Item::Retract { ticket } => {
                    Kept::Retract { ticket: ticket.0, review: queue.reviews.get(ticket).copied() }
                }
                Item::Edit { card, editor, seen, fields, .. } => Kept::Edit {
                    card: *card,
                    seen: stamp_for(&queue, *card, editor, seen),
                    fields: fields.clone(),
                    editor: Some(editor.clone()),
                },
            })
            .collect()
    }

    /// Keeping what [`Shared::unsaved_items`] took failed before its file
    /// stood in place: nothing was kept, and its items are the queue's
    /// again, an edit among them free to be dropped.
    pub fn not_kept(&self) {
        self.writes().lock().keeping = false;
    }

    /// Drop the first `count` items queued, kept elsewhere now, after the
    /// writes kept last time, which stay in their file.
    pub fn forget_unsaved(&self, count: usize) {
        let mut queue = self.writes().lock();
        let count = count.min(queue.items.len());
        queue.items.drain(..count);
        queue.kept = None;
        queue.failed = None;
        drop(queue);
        self.writes().changed.notify_all();
    }

    /// What is still queued, by kind.
    pub fn unsaved(&self) -> Unsaved {
        self.writes().lock().left()
    }

    /// Take no write until the returned guard is dropped, as the library
    /// they would be written to is being replaced: anything taken meanwhile
    /// would go to whichever is open when it is written. Only with nothing
    /// left to write, which is checked under the same lock.
    ///
    /// # Errors
    /// What is still to write, while anything is.
    pub(crate) fn taking_no_writes(&self) -> Result<TakingNoWrites<'_>, Unsaved> {
        let writes = self.writes();
        let mut queue = writes.lock();
        let left = queue.left();
        if !left.is_empty() {
            return Err(left);
        }
        queue.switching = true;
        Ok(TakingNoWrites(writes))
    }

    /// Opening couldn't write all the writes kept last time: `left` of them
    /// wait in their file, and are written first, before anything queued.
    pub(crate) fn kept_waiting(self: &Arc<Self>, left: Unsaved) {
        let mut queue = self.writes().lock();
        queue.kept = Some(left);
        self.wake(queue);
    }

    /// Opening found writes kept last time, but couldn't hold the data
    /// folder to write them: `left` of them wait in their file until a
    /// retry finds the folder held. Reads that offer cards wait for their
    /// answers meanwhile; nothing else does. The writer starts now, so a
    /// retry has one to hand them to.
    pub(crate) fn kept_unguarded(self: &Arc<Self>, waiting: Waiting, elsewhere: bool) {
        let mut queue = self.writes().lock();
        queue.unguarded = Some(Unguarded { waiting, elsewhere });
        self.wake(queue);
    }

    /// Once the writes kept last time that opening couldn't write are all
    /// written (or kept again on quitting): what writing them found, each
    /// told once.
    pub fn kept_written(&self) -> Vec<Notice> {
        let writes = self.writes();
        let mut queue = writes.lock();
        while queue.kept.is_some() {
            queue = writes.wait(queue);
        }
        let found = std::mem::take(&mut queue.kept_found);
        drop(queue);
        self.heard(&found);
        found
    }

    /// `notices` have reached the page: the files taken in that couldn't
    /// be removed among them are recorded as told, now, or once the kept
    /// writes being written stop.
    pub(crate) fn heard(&self, notices: &[Notice]) {
        let mut queue = self.writes().lock();
        queue.heard.extend(notices.iter().filter_map(|notice| match notice {
            Notice::NotRemoved { file } => Some(file.clone()),
            _ => None,
        }));
        drop(self.record_heard(queue));
    }

    /// Record what the page has heard, unless a replay writes the kept
    /// file now (it records it once done) or the app is quitting.
    fn record_heard<'a>(&'a self, mut queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
        if queue.heard.is_empty() || queue.writing_kept || queue.closed {
            return queue;
        }
        let heard = std::mem::take(&mut queue.heard);
        queue.writing_kept = true;
        drop(queue);
        self.record_told(&heard);
        let mut queue = self.writes().lock();
        queue.writing_kept = false;
        self.writes().changed.notify_all();
        queue
    }

    /// Write what is left of the writes kept last time, ahead of the queue:
    /// the queue's own head waits meanwhile, not yet in flight. If a write
    /// fails as a busy disk does, the queue's head has failed, and they
    /// wait for a retry.
    fn write_kept_left<'a>(&'a self, mut queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
        queue.writing_kept = true;
        drop(queue);
        let mut found = Vec::new();
        let stopped = self.replay_left(&mut found);
        let mut queue = self.writes().lock();
        queue.writing_kept = false;
        queue.kept_found.extend(found);
        queue.kept_elsewhere = stopped.as_ref().is_some_and(|stopped| stopped.elsewhere);
        let unguarded = std::mem::take(&mut queue.retrying_unguarded);
        match stopped {
            None => queue.kept = None,
            // Still not the folder's alone: they wait as they did.
            Some(stopped) if unguarded && stopped.elsewhere => {
                queue.kept = None;
                queue.unguarded = Some(Unguarded { waiting: stopped.left, elsewhere: stopped.stood_down });
            }
            Some(stopped) => {
                queue.kept = Some(stopped.left.left);
                queue.failed = Some(stopped.why);
            }
        }
        self.writes().changed.notify_all();
        self.record_heard(queue)
    }

    /// Start the writer if it isn't running, and wake it.
    fn wake(self: &Arc<Self>, mut queue: MutexGuard<'_, Queue>) {
        if !queue.writer && !queue.closed {
            queue.writer = true;
            let shared = Arc::clone(self);
            thread::Builder::new()
                .name("kata-writes".into())
                .spawn(move || shared.write_queue())
                .expect("the writer thread starts");
        }
        drop(queue);
        self.writes().changed.notify_all();
    }

    /// The writer: each item in turn, until the app quits.
    fn write_queue(&self) {
        let writes = self.writes();
        let mut queue = writes.lock();
        loop {
            if queue.closed {
                return;
            }
            // Not while a library opens in the open one's place: the kept
            // writes are the new library's, and would go to the old one.
            if queue.kept.is_some()
                && queue.failed.is_none()
                && !queue.in_flight
                && !queue.writing_kept
                && !queue.held
                && !queue.switching
            {
                queue = self.write_kept_left(queue);
                continue;
            }
            match queue.ready() {
                Err(None) => queue = writes.wait(queue),
                Err(Some(time)) => queue = writes.wait_for(queue, time),
                Ok(()) => {
                    let head = queue.items.front().expect("ready means a head");
                    let (item, job) = (head.item.clone(), Job::of(&queue, &head.item));
                    queue.in_flight = true;
                    drop(queue);
                    let result = self.with(|lib| job.write(lib));
                    queue = writes.lock();
                    queue.in_flight = false;
                    if settle(&mut queue, &item, result) {
                        queue.items.pop_front();
                    }
                    writes.changed.notify_all();
                }
            }
        }
    }
}
