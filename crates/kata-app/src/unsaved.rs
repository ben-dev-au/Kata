// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes still queued when the app is quit anyway (decision 99): kept in a
//! small versioned file in the app's data folder, and written the next time
//! Kata opens, in order, before anything else reads or writes the library.
//!
//! The file is always replaced whole: written beside, then renamed over, so
//! a crash leaves the old file or the new one, never half of one.
//!
//! Replaying never writes an item twice. Before each write the file marks
//! the item at its head with how far this session's writer has reached. If
//! Kata stops before the file is updated, the next replay finds the mark:
//! the head was written if that writer reached past it, and is skipped.
//!
//! A file that can't be read, or that a newer Kata wrote, is never deleted:
//! it is set aside under another name beside it, and the log says where.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use kata_core::event::CardField;
use kata_core::ids::{CardId, DeviceId, EventId, PromptRef};
use kata_core::model::{Grade, StudyMode};
use kata_core::store::Library;
use serde::{Deserialize, Serialize};

use crate::commands::{self, CommandError, EditOutcomeView};
use crate::writes::{Done, lasting, message, write_kept};

/// The file's name in the app's data folder.
pub const UNSAVED_FILE: &str = "unsaved-writes.json";

/// The file's version: one this Kata doesn't know is set aside, never read.
pub const UNSAVED_VERSION: u32 = 1;

/// One write kept, as it was queued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Kept {
    /// An answer, with the time it was given. `ticket` links an undo of it
    /// kept in the same file.
    Review { ticket: u64, prompt: PromptRef, grade: Grade, mode: StudyMode, duration_ms: u32, at_ms: i64 },
    /// Undoing the answer `ticket` named: `review` once that answer is
    /// written, `None` while it is still to be written (or never was).
    Retract { ticket: u64, review: Option<EventId> },
    /// A card edit from the read that gave `seen`.
    Edit { card: CardId, seen: String, fields: Vec<CardField> },
}

/// How far a writer had reached when the file's head began to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mark {
    device: DeviceId,
    seq: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UnsavedFile {
    version: u32,
    items: VecDeque<Kept>,
    /// Set while the head is being written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    writing: Option<Mark>,
}

/// What replaying found.
#[derive(Debug, PartialEq, Eq)]
pub enum Replayed {
    /// No file: nothing was left unsaved.
    Nothing,
    /// Every item kept was written (or dropped as the queue drops it: an
    /// answer to a card deleted since), and the file removed.
    Written,
    /// A write failed as a busy or full disk does: the file keeps it and
    /// what follows it, for the next open. Why, for the log.
    Stopped(String),
    /// The file couldn't be read, or a newer Kata wrote it: set aside at
    /// this path, untouched, and nothing written.
    SetAside(PathBuf),
}

enum Read {
    Missing,
    Unreadable(String),
    Kept(UnsavedFile),
}

fn path_in(folder: &Path) -> PathBuf {
    folder.join(UNSAVED_FILE)
}

fn read(folder: &Path) -> Read {
    let bytes = match fs::read(path_in(folder)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Read::Missing,
        Err(e) => return Read::Unreadable(e.to_string()),
    };
    let version = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value.get("version").and_then(serde_json::Value::as_u64));
    match version {
        Some(v) if v == u64::from(UNSAVED_VERSION) => serde_json::from_slice(&bytes)
            .map_or_else(|e| Read::Unreadable(format!("not a list of writes: {e}")), Read::Kept),
        Some(v) => Read::Unreadable(format!("written by a newer Kata (version {v})")),
        None => Read::Unreadable("not a file of writes".into()),
    }
}

/// Replace the file with `file`, written beside it first.
fn store(folder: &Path, file: &UnsavedFile) -> io::Result<()> {
    let path = path_in(folder);
    let beside = folder.join(format!("{UNSAVED_FILE}.new"));
    let bytes = serde_json::to_vec(file).map_err(io::Error::other)?;
    let mut out = fs::File::create(&beside)?;
    out.write_all(&bytes)?;
    out.sync_all()?;
    drop(out);
    fs::rename(&beside, &path)
}

/// Move an unreadable file out of the way, kept beside under a name of its own.
fn set_aside(folder: &Path, why: &str) -> io::Result<PathBuf> {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let aside = folder.join(format!("unsaved-writes.unreadable-{ms}.json"));
    fs::rename(path_in(folder), &aside)?;
    eprintln!("kata: {UNSAVED_FILE} couldn't be read ({why}); kept as {}", aside.display());
    Ok(aside)
}

/// Keep `items` in the file in `folder`, after any it already holds (a
/// replay that hasn't finished): those were queued first.
///
/// # Errors
/// The disk's, when the file can't be written; nothing is kept then.
pub fn keep(folder: &Path, items: Vec<Kept>) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let mut file = match read(folder) {
        Read::Kept(file) => file,
        Read::Missing => UnsavedFile { version: UNSAVED_VERSION, items: VecDeque::new(), writing: None },
        Read::Unreadable(why) => {
            set_aside(folder, &why)?;
            UnsavedFile { version: UNSAVED_VERSION, items: VecDeque::new(), writing: None }
        }
    };
    fs::create_dir_all(folder)?;
    file.items.extend(items);
    store(folder, &file)
}

/// Write the items kept in `folder` to `lib`, in order, as the queue writes
/// them, then remove the file. For opening, before anything else.
pub fn replay(folder: &Path, lib: &mut Library) -> Replayed {
    replay_with(folder, lib, |_| {})
}

/// As [`replay`], calling `written(n)` after the `n`th item of this run is
/// written and before the file says so: where a crash would leave it.
pub fn replay_with(folder: &Path, lib: &mut Library, mut written: impl FnMut(usize)) -> Replayed {
    let mut file = match read(folder) {
        Read::Missing => return Replayed::Nothing,
        Read::Kept(file) => file,
        Read::Unreadable(why) => {
            return match set_aside(folder, &why) {
                Ok(aside) => Replayed::SetAside(aside),
                Err(e) => Replayed::Stopped(format!("{UNSAVED_FILE} couldn't be set aside: {e}")),
            };
        }
    };
    if let Err(e) = settle_mark(lib, &mut file) {
        return Replayed::Stopped(message(&e));
    }
    let mut n = 0;
    while let Some(head) = file.items.front().cloned() {
        let reached = match lib.written_by(lib.device()) {
            Ok(seq) => seq,
            Err(e) => return Replayed::Stopped(e.to_string()),
        };
        file.writing = Some(Mark { device: lib.device(), seq: reached });
        if let Err(e) = store(folder, &file) {
            return Replayed::Stopped(format!("{UNSAVED_FILE} couldn't be updated: {e}"));
        }
        match write_kept(lib, &head) {
            Err(e) if !lasting(&e) => {
                // Certainly not written: the mark goes, or this session's
                // later writes would pass it and the head be taken as written.
                file.writing = None;
                if let Err(disk) = store(folder, &file) {
                    eprintln!("kata: {UNSAVED_FILE} couldn't be updated: {disk}");
                }
                return Replayed::Stopped(message(&e));
            }
            Err(e) => eprintln!("kata: a write kept from quitting was dropped: {}", message(&e)),
            Ok(done) => follow(&mut file.items, &head, &done),
        }
        written(n);
        n += 1;
        file.items.pop_front();
    }
    match fs::remove_file(path_in(folder)) {
        Ok(()) => Replayed::Written,
        // Every item is written and marked done but the head's: the next
        // replay finds it written by its mark, and removes the file then.
        Err(e) => Replayed::Stopped(format!("{UNSAVED_FILE} couldn't be removed: {e}")),
    }
}

/// A head marked as being written when Kata stopped: written if its
/// writer reached past the mark, so it is dropped rather than written again.
fn settle_mark(lib: &mut Library, file: &mut UnsavedFile) -> Result<(), CommandError> {
    let Some(mark) = file.writing.take() else { return Ok(()) };
    if lib.written_by(mark.device).map_err(CommandError::from)? <= mark.seq {
        return Ok(());
    }
    let Some(head) = file.items.pop_front() else { return Ok(()) };
    let done = match &head {
        // The answer was the writer's next change.
        Kept::Review { .. } => Done::Review(EventId { device: mark.device, seq: mark.seq + 1 }),
        Kept::Retract { .. } => Done::Retract,
        // Nothing else has written since: the card's stamp is the one it gave.
        Kept::Edit { card, .. } => match commands::card_for_edit(lib, &card.to_string())? {
            Some(now) => Done::Edit(EditOutcomeView::Saved { seen: now.seen }),
            None => Done::Edit(EditOutcomeView::Gone),
        },
    };
    follow(&mut file.items, &head, &done);
    Ok(())
}

/// What a written item tells those after it: an undo learns its answer's
/// review, and a later edit from the same read goes from the new stamp, as
/// the queue sends it.
fn follow(items: &mut VecDeque<Kept>, written: &Kept, done: &Done) {
    match (written, done) {
        (Kept::Review { ticket, .. }, Done::Review(review)) => {
            for item in items.iter_mut() {
                if let Kept::Retract { ticket: t, review: r @ None } = item
                    && t == ticket
                {
                    *r = Some(*review);
                }
            }
        }
        (Kept::Edit { card, seen, .. }, Done::Edit(EditOutcomeView::Saved { seen: now })) => {
            for item in items.iter_mut() {
                if let Kept::Edit { card: c, seen: s, .. } = item
                    && c == card
                    && s == seen
                {
                    s.clone_from(now);
                }
            }
        }
        _ => {}
    }
}
