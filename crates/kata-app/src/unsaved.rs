// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes still queued when the app is quit anyway (decision 99): kept in a
//! small versioned file in the app's data folder, and written the next time
//! Kata opens, in order, before anything else reads or writes the library.
//! Any that can't be written then (a busy or full disk) stay in the file,
//! each removed from it as it is written, and the write queue writes them
//! as its head, before anything that session queues.
//!
//! The file is always replaced whole: written beside, then renamed over, so
//! a crash leaves the old file or the new one, never half of one.
//!
//! Replaying never writes an item twice. Before each write the file marks
//! the item at its head with how far this session's writer has reached. If
//! Kata stops before the file is updated, the next replay finds the mark:
//! the head was written if that writer reached past it, and is skipped. A
//! mark that can't be cleared after a failed write is never passed: the
//! session writes on under a new writer id (`Library::new_writer`).
//!
//! Only the Kata holding the data folder ([`DataFolder`]) reads or writes
//! the file, so two copies of Kata never write the same item.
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
use kata_core::store::{EditStamp, Library};
use serde::{Deserialize, Serialize};

use crate::commands::{CommandError, EditOutcomeView};
use crate::data_folder::DataFolder;
use crate::writes::{Done, Unsaved, lasting, message, write_kept};

/// The file's name in the app's data folder.
pub const UNSAVED_FILE: &str = "unsaved-writes.json";

/// Where kept edits that weren't written are kept for the person to find:
/// the card had changed elsewhere, and that change stands.
pub const NOT_APPLIED_FILE: &str = "unsaved-writes.not-applied.json";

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
    /// Files of kept writes set aside while keeping these, by name in the
    /// folder: told at the next open, once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    set_aside: Vec<String>,
}

impl UnsavedFile {
    fn begun() -> Self {
        Self { version: UNSAVED_VERSION, items: VecDeque::new(), writing: None, set_aside: vec![] }
    }
}

/// What the next open tells the person about writes kept from quitting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Notice {
    /// Some kept writes couldn't be written yet: they are written before
    /// anything else, and what that finds is told then.
    StillSaving,
    /// The data folder's disk takes no locks, so writes left on quitting
    /// can't be kept safely there: none are kept, nor written from there.
    CantKeep,
    /// Every write kept in `file` is written, but the file couldn't be
    /// removed: it is settled again at the next open, writing nothing twice.
    NotRemoved { file: String },
    /// A file of kept writes couldn't be read: set aside, whole, as `file`,
    /// named in Kata's data folder.
    SetAside { file: String },
    /// A kept edit wasn't written, for `why`. `front` names the card as it
    /// reads now, or last read; `kept_in` is the file in Kata's data folder
    /// the edit is kept in, if it could be written.
    EditNotApplied { front: String, why: NotAppliedWhy, kept_in: Option<String> },
}

/// Why a kept edit wasn't written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotAppliedWhy {
    /// The card had changed elsewhere, and that change stands.
    ChangedElsewhere,
    /// The card was deleted elsewhere.
    CardDeleted,
    /// The edit moved the card to a deck deleted elsewhere; the card is left
    /// as it was.
    DeckDeleted,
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
    /// Every item kept was written, but the file couldn't be removed: the
    /// next replay finds them written, and removes it then. Why, for the log.
    NotRemoved(String),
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

/// Syncs a folder after a change to its names: [`sync_folder`], or a
/// test's, which records it or fails it.
type Sync<'a> = &'a mut dyn FnMut(&Path) -> io::Result<()>;

/// Replace the file with `file`, written beside it first.
fn store(folder: &Path, file: &UnsavedFile, sync: Sync<'_>) -> io::Result<()> {
    write_whole(&path_in(folder), &serde_json::to_vec(file).map_err(io::Error::other)?, sync)
}

/// Replace `path` with `bytes`, written beside it first. The bytes reach
/// the disk before the rename, and the rename before this returns, so a
/// power cut leaves the old file or the new one. On macOS `sync_all` asks
/// the drive itself to write through (`F_FULLFSYNC`).
fn write_whole(path: &Path, bytes: &[u8], sync: Sync<'_>) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    let mut out = fs::File::create(&beside)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    drop(out);
    fs::rename(&beside, path)?;
    sync(path.parent().unwrap_or_else(|| Path::new(".")))
}

/// Make the folder's list of names lasting: a rename is a change to it.
#[cfg(unix)]
fn sync_folder(folder: &Path) -> io::Result<()> {
    fs::File::open(folder)?.sync_all()
}

/// Windows can't open a folder as a file; its renames are journalled.
#[cfg(not(unix))]
fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}

/// A kept edit not written, as kept for the person to find.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct NotApplied {
    card: CardId,
    why: NotAppliedWhy,
    /// The card's front as it reads now, or last read if it was deleted.
    card_reads_now: String,
    /// What the edit set.
    your_edit: Vec<CardField>,
}

/// The file of edits not applied. What this Kata doesn't know in it (a
/// field a later Kata of the same version added) is kept as it was.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotAppliedFile {
    version: u32,
    edits: Vec<serde_json::Value>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// The card as a person knows it: its front's first line, cut short.
fn named(front: &str) -> String {
    let line = front.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut name: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        name.push('…');
    }
    name
}

/// The file of edits not applied in `folder`, to add to. One this Kata
/// can't read, or a newer Kata wrote, is set aside first, and said so in
/// `notices`, and a new one begun: never overwritten.
///
/// # Errors
/// The disk's, when it can't be read or set aside: it is left as it is.
fn not_applied_file(folder: &Path, notices: &mut Vec<Notice>, sync: Sync<'_>) -> io::Result<NotAppliedFile> {
    let begun = || NotAppliedFile { version: UNSAVED_VERSION, edits: vec![], rest: serde_json::Map::new() };
    let bytes = match fs::read(folder.join(NOT_APPLIED_FILE)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(begun()),
        Err(e) => return Err(e),
    };
    let version = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value.get("version").and_then(serde_json::Value::as_u64));
    let why = match version {
        Some(v) if v == u64::from(UNSAVED_VERSION) => match serde_json::from_slice(&bytes) {
            Ok(file) => return Ok(file),
            Err(e) => format!("not a list of edits: {e}"),
        },
        Some(v) => format!("written by a newer Kata (version {v})"),
        None => "not a list of edits".into(),
    };
    let aside = set_aside(folder, NOT_APPLIED_FILE, &why, sync)?;
    notices.push(Notice::SetAside { file: name_of(&aside) });
    Ok(begun())
}

/// Keep an edit that wasn't written, for `why`, beside the others, and say
/// so in `notices`. Kept once, however often a replay meets it.
fn keep_not_applied(folder: &Path, edit: NotApplied, notices: &mut Vec<Notice>, sync: Sync<'_>) {
    let path = folder.join(NOT_APPLIED_FILE);
    let (front, why) = (named(&edit.card_reads_now), edit.why);
    let kept = not_applied_file(folder, notices, &mut *sync).and_then(|mut file| {
        let edit = serde_json::to_value(edit).map_err(io::Error::other)?;
        if !file.edits.contains(&edit) {
            file.edits.push(edit);
        }
        write_whole(&path, &serde_json::to_vec_pretty(&file).map_err(io::Error::other)?, sync)
    });
    if let Err(e) = &kept {
        eprintln!("kata: an edit kept from quitting couldn't be kept aside: {e}");
    }
    notices.push(Notice::EditNotApplied {
        front,
        why,
        kept_in: kept.ok().map(|()| NOT_APPLIED_FILE.to_owned()),
    });
}

/// A file in the data folder as the person is told of it: by its name
/// there, never a path, which would name their own folders.
fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Move the unreadable file `name` in `folder` out of the way, kept beside
/// under a name of its own, never over another.
fn set_aside(folder: &Path, name: &str, why: &str, sync: Sync<'_>) -> io::Result<PathBuf> {
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut aside = folder.join(format!("{stem}.unreadable-{ms}.json"));
    let mut n = 1;
    while aside.try_exists()? {
        n += 1;
        aside = folder.join(format!("{stem}.unreadable-{ms}-{n}.json"));
    }
    fs::rename(folder.join(name), &aside)?;
    sync(folder)?;
    eprintln!("kata: {name} couldn't be read ({why}); kept as {}", aside.display());
    Ok(aside)
}

/// Keep `items` in the file in `folder`, after any it already holds (a
/// replay that hasn't finished): those were queued first.
///
/// # Errors
/// The disk's, when the file can't be written; nothing is kept then.
pub fn keep(folder: &DataFolder, items: Vec<Kept>) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let folder = folder.path();
    let mut file = match read(folder) {
        Read::Kept(file) => file,
        Read::Missing => UnsavedFile::begun(),
        Read::Unreadable(why) => {
            let aside = set_aside(folder, UNSAVED_FILE, &why, &mut sync_folder)?;
            UnsavedFile { set_aside: vec![name_of(&aside)], ..UnsavedFile::begun() }
        }
    };
    fs::create_dir_all(folder)?;
    file.items.extend(past_tickets_of(&file.items, items));
    store(folder, &file, &mut sync_folder)
}

/// A kept item's ticket, if it has one: an answer's, or the undo's of it.
fn ticket_of(item: &Kept) -> Option<u64> {
    match item {
        Kept::Review { ticket, .. } | Kept::Retract { ticket, .. } => Some(*ticket),
        Kept::Edit { .. } => None,
    }
}

/// `items`, from a later session, with tickets past every one in `kept`:
/// each session numbers its tickets from 0, and an undo finds its answer
/// in the file by ticket. Moved alike, each undo keeps its own answer.
fn past_tickets_of(kept: &VecDeque<Kept>, items: Vec<Kept>) -> impl Iterator<Item = Kept> + use<> {
    let past = kept.iter().filter_map(ticket_of).max().map_or(0, |last| last.saturating_add(1));
    items.into_iter().map(move |mut item| {
        if let Kept::Review { ticket, .. } | Kept::Retract { ticket, .. } = &mut item {
            *ticket = ticket.saturating_add(past);
        }
        item
    })
}

/// How many of each kind of write wait in the file in `folder`: not a
/// head its mark shows written in `lib`. Without the library, every item.
#[must_use]
pub fn waiting(folder: &DataFolder, lib: Option<&Library>) -> Unsaved {
    let Read::Kept(file) = read(folder.path()) else { return Unsaved::default() };
    let head_written = file
        .writing
        .zip(lib)
        .is_some_and(|(mark, lib)| lib.written_by(mark.device).is_ok_and(|reached| reached > mark.seq));
    let mut left = Unsaved::default();
    for item in file.items.iter().skip(usize::from(head_written)) {
        let count = match item {
            Kept::Review { .. } => &mut left.answers,
            Kept::Retract { .. } => &mut left.undos,
            Kept::Edit { .. } => &mut left.edits,
        };
        *count = count.saturating_add(1);
    }
    left
}

/// Write the items kept in `folder` to `lib`, in order, as the queue writes
/// them, then remove the file. For opening, before anything else.
/// What the person should hear of is added to `notices`.
pub fn replay(folder: &DataFolder, lib: &mut Library, notices: &mut Vec<Notice>) -> Replayed {
    replay_with(folder, lib, notices, |_| Ok(()))
}

/// Where a replay has reached, for tests to stop it or fail the disk there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The file marks the `n`th item of this run as being written; it is
    /// written next.
    Marked(usize),
    /// The `n`th item is written, and the file doesn't say so yet.
    Written(usize),
    /// The folder is synced next, after a change to its names: a test may
    /// fail the sync here. Only this step can be failed.
    Syncing,
}

/// Sync `folder` for a replay, telling `step` first, which may fail it.
fn synced(step: &mut impl FnMut(Step) -> io::Result<()>, folder: &Path) -> io::Result<()> {
    step(Step::Syncing)?;
    sync_folder(folder)
}

/// As [`replay`], calling `step` at each [`Step`]: where a crash would
/// leave it, or a sync fail.
pub fn replay_with(
    folder: &DataFolder,
    lib: &mut Library,
    notices: &mut Vec<Notice>,
    mut step: impl FnMut(Step) -> io::Result<()>,
) -> Replayed {
    let folder = folder.path();
    let mut file = match read(folder) {
        Read::Missing => return Replayed::Nothing,
        Read::Kept(file) => file,
        Read::Unreadable(why) => {
            return match set_aside(folder, UNSAVED_FILE, &why, &mut |dir| synced(&mut step, dir)) {
                Ok(aside) => {
                    notices.push(Notice::SetAside { file: name_of(&aside) });
                    Replayed::SetAside(aside)
                }
                Err(e) => Replayed::Stopped(format!("{UNSAVED_FILE} couldn't be set aside: {e}")),
            };
        }
    };
    // Told once: the file says so no more from its next update.
    for name in std::mem::take(&mut file.set_aside) {
        notices.push(Notice::SetAside { file: name });
    }
    if let Err(e) = settle_mark(lib, &mut file) {
        return Replayed::Stopped(message(&e));
    }
    let mut n = 0;
    // Once a mark may stand in the file, a stop leaves it there.
    let mut marked = false;
    while let Some(head) = file.items.front().cloned() {
        let reached = match lib.written_by(lib.device()) {
            Ok(seq) => seq,
            Err(e) => return stopped(lib, marked, e.to_string()),
        };
        file.writing = Some(Mark { device: lib.device(), seq: reached });
        marked = true;
        if let Err(e) = store(folder, &file, &mut |dir| synced(&mut step, dir)) {
            return stopped(lib, marked, format!("{UNSAVED_FILE} couldn't be updated: {e}"));
        }
        let _ = step(Step::Marked(n));
        match write_kept(lib, &head) {
            Err(e) if !lasting(&e) => {
                // Certainly not written: the mark goes, or this session's
                // later writes would pass it and the head be taken as
                // written. If it can't go, this session writes on under a
                // new writer id, which leaves the mark's writer where it
                // stopped: the mark then always reads as not written.
                file.writing = None;
                let cleared = store(folder, &file, &mut |dir| synced(&mut step, dir));
                return stopped(lib, cleared.is_err(), message(&e));
            }
            done => match (not_applied(lib, &head, &done), &head) {
                (Some((why, front)), Kept::Edit { card, fields, .. }) => {
                    let edit =
                        NotApplied { card: *card, why, card_reads_now: front, your_edit: fields.clone() };
                    keep_not_applied(folder, edit, notices, &mut |dir| synced(&mut step, dir));
                }
                // An answer for a card deleted since, or an undo of an answer
                // never stored, is dropped as the queue drops it while open.
                (_, _) => match done {
                    Err(e) => eprintln!("kata: a write kept from quitting was dropped: {}", message(&e)),
                    Ok(done) => follow(&mut file.items, &head, &done),
                },
            },
        }
        let _ = step(Step::Written(n));
        n += 1;
        file.items.pop_front();
    }
    match fs::remove_file(path_in(folder)).and_then(|()| synced(&mut step, folder)) {
        Ok(()) => Replayed::Written,
        // Every item is written and marked done but the head's: the next
        // replay finds it written by its mark, and removes the file then.
        Err(e) => {
            notices.push(Notice::NotRemoved { file: UNSAVED_FILE.into() });
            leave_mark(lib, marked);
            Replayed::NotRemoved(format!("{UNSAVED_FILE} couldn't be removed: {e}"))
        }
    }
}

/// Stop a replay for `why`. If a mark may stand in the file (`marked`),
/// this session writes on under a new writer id: its later writes would
/// otherwise pass the mark, and an unwritten head be taken as written. The
/// mark's writer then wrote nothing after the head it marks.
fn stopped(lib: &mut Library, marked: bool, why: String) -> Replayed {
    leave_mark(lib, marked);
    Replayed::Stopped(why)
}

/// Leave the file as it stands: if a mark may stand in it (`marked`), this
/// session writes on under a new writer id, as [`stopped`] says why.
fn leave_mark(lib: &mut Library, marked: bool) {
    if marked {
        eprintln!("kata: {UNSAVED_FILE} may still mark a write; writing on as a new writer");
        lib.new_writer();
    }
}

/// Why a kept edit wasn't written, if it wasn't, and the card's front to
/// name it by: as it reads now, or as it last read if it was deleted.
fn not_applied(
    lib: &Library,
    head: &Kept,
    done: &Result<Done, CommandError>,
) -> Option<(NotAppliedWhy, String)> {
    let Kept::Edit { card, .. } = head else { return None };
    let last_front = || lib.last_front(*card).ok().flatten().unwrap_or_default();
    match done {
        Ok(Done::Edit(EditOutcomeView::ChangedElsewhere { card: now })) => {
            Some((NotAppliedWhy::ChangedElsewhere, now.front.clone()))
        }
        Ok(Done::Edit(EditOutcomeView::Gone)) => Some((NotAppliedWhy::CardDeleted, last_front())),
        // For an edit, `Gone` is the deck it moves the card to.
        Err(CommandError::Gone) => Some((NotAppliedWhy::DeckDeleted, last_front())),
        _ => None,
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
        // The stamp the edit left, never the card's now: a change made
        // since (sync, or this session's own writes) must still meet the
        // edits that go on from it. The mark's writer wrote nothing after
        // the edit (`stopped`), so its changes after the mark are the edit's.
        Kept::Edit { card, seen, .. } => {
            let read = EditStamp::from_token(seen).map_err(CommandError::from)?;
            let left = lib.stamp_left_by(*card, &read, mark.device, mark.seq).map_err(CommandError::from)?;
            Done::Edit(EditOutcomeView::Saved { seen: left.token() })
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_whole_syncs_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        sync_folder(dir.path()).unwrap();
        let path = dir.path().join("whole.json");
        write_whole(&path, b"first", &mut sync_folder).unwrap();
        // The folder is synced once the new file stands in the old one's place.
        let mut synced = Vec::new();
        write_whole(&path, b"second", &mut |folder| {
            synced.push((folder.to_path_buf(), fs::read(folder.join("whole.json"))?));
            Ok(())
        })
        .unwrap();
        assert_eq!(synced, [(dir.path().to_path_buf(), b"second".to_vec())]);
        assert_eq!(fs::read(&path).unwrap(), b"second");
        // A folder that can't be opened is a failure, never passed over.
        assert!(sync_folder(&dir.path().join("missing")).is_err());
    }
}
