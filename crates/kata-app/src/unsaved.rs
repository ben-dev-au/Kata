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
//! Replaying never writes an item twice. Before each write, a mark of how
//! far this session's writer has reached is added to a log beside the file
//! ([`PROGRESS_FILE`]), one line a write, made lasting before the write:
//! appending a line costs one sync, where replacing the file costs two and
//! grows with it. The log belongs to the file as it was stored when the log
//! began, which names it: each mark but the last stands for a write done,
//! and the last marks the item then at the head. If Kata stops, the next
//! replay reads the file with its log: the head was written if the last
//! mark's writer reached past it, and is skipped. A mark that can't be
//! cleared after a failed write is never passed: the session writes on
//! under a new writer id (`Library::new_writer`). Whenever the file is
//! stored again, it stands as the log has brought it, and names no log.
//!
//! Each session's writes are kept as a batch of their own, under an id:
//! what pairs one write with another (an undo with its answer, an edit
//! with the one before it from the same read) pairs only within a batch,
//! as within the session that queued them. A batch already in the file is
//! never kept again.
//!
//! Only the Kata holding the data folder ([`DataFolder`]) reads or writes
//! the file, so two copies of Kata never write the same item. One race is
//! left open: where only a lock on this machine guards the folder (its
//! disk takes no locks) and a cleaner deletes that lock during a write,
//! another Kata can take the folder and write the same item before this
//! one's write lands, as the folder is not asked again within a write. A Kata that
//! can't hold it keeps its writes in a file of its own beside it, named by
//! its batch, so no two clash; the next Kata to hold the folder adds them
//! to the file and writes them.
//!
//! A file that can't be read, or that a newer Kata wrote, is never deleted:
//! it is set aside under another name beside it, and the log says where.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kata_core::event::CardField;
use kata_core::ids::{CardId, DeviceId, EventId, PromptRef};
use kata_core::model::{Grade, StudyMode};
use kata_core::store::{EditStamp, Library};
use serde::{Deserialize, Serialize};

use crate::commands::{CommandError, EditOutcomeView};
use crate::data_folder::DataFolder;
use crate::writes::{Done, Editor, Unsaved, lasting, message, write_kept};

/// The file's name in the app's data folder.
pub const UNSAVED_FILE: &str = "unsaved-writes.json";

/// Where kept edits that weren't written are kept for the person to find:
/// the card had changed elsewhere, and that change stands.
pub const NOT_APPLIED_FILE: &str = "unsaved-writes.not-applied.json";

/// The version of the file of edits not applied.
pub const NOT_APPLIED_VERSION: u32 = 1;

/// The file's version: each session's writes as a batch, the log of marks
/// it names, the files of their own it has taken in, and each edit's
/// editor. One this Kata doesn't know is set aside, never read. The first
/// (one list of writes, from builds before batches) is read as a single
/// batch, begun before any other; the second and third, from before the
/// log and the files taken in, as naming none; the fourth, from before
/// edits named their editor, as edits of no editor known; the fifth, from
/// before an edit's stamp held its tags' clock, as edits that never read
/// the tags. A stamp that gains a field needs a new version: an older Kata
/// can't read it, and would drop the edit unwritten, where a version it
/// doesn't know is set aside whole.
pub const UNSAVED_VERSION: u32 = 6;

/// How long opening goes on writing what was kept from quitting anyway: it
/// starts no write after the budget, though one under way then finishes.
/// What isn't written by then is written by the queue, first, as the
/// session goes on.
pub const OPENING_BUDGET: Duration = Duration::from_millis(200);

/// Of the budget, what is kept for the write under way when it runs out:
/// a write and its mark take about 8 ms.
const PAUSE_ROOM: Duration = Duration::from_millis(50);

/// The log of marks beside the file, while a replay writes it.
pub const PROGRESS_FILE: &str = "unsaved-writes.progress";

/// The log's version, in its first line.
const PROGRESS_VERSION: u32 = 1;

/// One session's kept writes: an id of its own, fresh each session, and
/// kept once, however often keeping them is tried; and when the session
/// began, which orders it among the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    id: uuid::Uuid,
    began_ms: i64,
}

impl Default for Batch {
    fn default() -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        Self::began_at(i64::try_from(now).unwrap_or(i64::MAX))
    }
}

impl Batch {
    /// A fresh id, for one session's writes, begun now.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A fresh id, for the writes of a session begun at `began_ms`.
    #[must_use]
    pub fn began_at(began_ms: i64) -> Self {
        Self { id: uuid::Uuid::new_v4(), began_ms }
    }
}

/// One write kept, as it was queued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Kept {
    /// An answer, with the time it was given. `ticket` links an undo of it
    /// kept in the same batch.
    Review { ticket: u64, prompt: PromptRef, grade: Grade, mode: StudyMode, duration_ms: u32, at_ms: i64 },
    /// Undoing the answer `ticket` named: `review` once that answer is
    /// written, `None` while it is still to be written (or never was).
    Retract { ticket: u64, review: Option<EventId> },
    /// A card edit from the read that gave `seen`, by `editor`: `None` in a
    /// file from before edits named their editor, each such edit taken as
    /// its own editor's.
    Edit {
        card: CardId,
        seen: String,
        fields: Vec<CardField>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        editor: Option<Editor>,
    },
}

/// How far a writer had reached when the file's head began to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mark {
    device: DeviceId,
    seq: u64,
}

/// One session's writes, in the order queued. What this Kata doesn't know
/// in it (a field a later Kata of the same version added) is kept as it
/// was; an item it doesn't know makes the file unreadable, set aside whole.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeptBatch {
    id: uuid::Uuid,
    began_ms: i64,
    items: VecDeque<Kept>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

impl KeptBatch {
    fn of(batch: Batch, items: Vec<Kept>) -> Self {
        Self { id: batch.id, began_ms: batch.began_ms, items: items.into(), rest: serde_json::Map::new() }
    }
}

/// The file. What this Kata doesn't know in it is kept as it was.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnsavedFile {
    version: u32,
    /// Each session's writes, in the order the sessions began.
    batches: VecDeque<KeptBatch>,
    /// Set while the head is being written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    writing: Option<Mark>,
    /// Files of kept writes set aside while keeping these, by name in the
    /// folder: told at the next open, once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    set_aside: Vec<String>,
    /// The log of marks begun with the file as stored, by its id. Read
    /// in when the file is read, so never set but in that store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    progress: Option<uuid::Uuid>,
    /// Files of their own taken in that may still stand, by id: what they
    /// hold is in the file, or was and is written, so they are never taken
    /// in again, only removed. Each goes once its file is gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gathered: Vec<uuid::Uuid>,
    /// Of those, the ones the person was told couldn't be removed: told
    /// once, not at every open.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    told_not_removed: Vec<uuid::Uuid>,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// The first layout: one list of writes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FirstFile {
    #[allow(dead_code, reason = "read to match the layout, known to be 1")]
    version: u32,
    items: VecDeque<Kept>,
    #[serde(default)]
    writing: Option<Mark>,
    #[serde(default)]
    set_aside: Vec<String>,
}

impl UnsavedFile {
    fn begun() -> Self {
        Self {
            version: UNSAVED_VERSION,
            batches: VecDeque::new(),
            writing: None,
            set_aside: vec![],
            progress: None,
            gathered: vec![],
            told_not_removed: vec![],
            rest: serde_json::Map::new(),
        }
    }

    /// Take in the marks logged beside the file in `folder` since it was
    /// stored: each but the last stands for the head written, and the last
    /// marks the head now.
    ///
    /// # Errors
    /// The disk's, when the log is there but can't be read: what it marks
    /// can't be known, so nothing may be read from the file until it can.
    fn take_progress(&mut self, folder: &Path) -> io::Result<()> {
        let Some(id) = self.progress.take() else { return Ok(()) };
        let marks = marks_logged(folder, id)?;
        let Some((last, done)) = marks.split_last() else { return Ok(()) };
        for _ in done {
            self.pop_head();
        }
        self.writing = Some(*last);
        Ok(())
    }

    /// Add `batch`, unless the file holds it already, in the order the
    /// sessions began. Never before the head's batch: it may be partly
    /// written, its head marked.
    fn add(&mut self, batch: KeptBatch) {
        if batch.items.is_empty() || self.batches.iter().any(|kept| kept.id == batch.id) {
            return;
        }
        let from = usize::from(!self.batches.is_empty());
        let at = self
            .batches
            .iter()
            .skip(from)
            .position(|kept| kept.began_ms > batch.began_ms)
            .map_or(self.batches.len(), |n| n + from);
        self.batches.insert(at, batch);
    }

    /// The write to make next.
    fn head(&self) -> Option<&Kept> {
        self.batches.front().and_then(|batch| batch.items.front())
    }

    /// The head's batch, the head first: what writing the head tells.
    fn head_batch(&mut self) -> Option<&mut VecDeque<Kept>> {
        self.batches.front_mut().map(|batch| &mut batch.items)
    }

    /// Drop the head, written, and its batch once that is empty.
    fn pop_head(&mut self) {
        if let Some(batch) = self.batches.front_mut() {
            batch.items.pop_front();
            if batch.items.is_empty() {
                self.batches.pop_front();
            }
        }
    }

    /// Every write kept, in order.
    fn items(&self) -> impl Iterator<Item = &Kept> {
        self.batches.iter().flat_map(|batch| &batch.items)
    }
}

/// What the next open tells the person about writes kept from quitting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Notice {
    /// Some kept writes couldn't be written yet: they are written before
    /// anything else, and what that finds is told then.
    StillSaving,
    /// Writes kept from quitting wait in the data folder, but this Kata
    /// can't hold the folder alone (no lock of any kind could be had): they
    /// are written when a Kata next holds it. Meanwhile reads that offer
    /// cards say their answers wait, and Try again looks for the folder
    /// again.
    KeptWaiting,
    /// Every write kept in `file` is written, but the file couldn't be
    /// removed: it is settled again at the next open, writing nothing twice.
    NotRemoved { file: String },
    /// A file of writes kept by a session that couldn't hold the folder
    /// couldn't be taken in or set aside: left as it was, named in Kata's
    /// data folder, and nothing in it written this session.
    LeftAsItWas { file: String },
    /// A file of kept writes couldn't be read: set aside, whole, as `file`,
    /// named in Kata's data folder.
    SetAside { file: String },
    /// A kept edit wasn't written, for `why`. `front` names the card as it
    /// reads now, or last read; `kept_in` is the file in Kata's data folder
    /// the edit is kept in. An edit that can't be kept there stays in the
    /// file of kept writes, and is told once it is.
    EditNotApplied { front: String, why: NotAppliedWhy, kept_in: Option<String> },
    /// Kata waited, before opening the library, for a `kata` command or an
    /// assistant working on it directly (begun with Kata closed): until it
    /// `finished`, or as long as it waits, opening beside it then.
    WaitedForCommand { finished: bool },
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
    /// The folder isn't held: nothing was read or written.
    Unguarded,
    /// Its time ran out between writes: what is left is in the file and
    /// its log, as a crash there would leave them, its last mark showing
    /// its write made (or, after a write that made nothing, in the file
    /// stored as it stands), for the queue to write next.
    Paused,
}

enum Read {
    Missing,
    Unreadable(String),
    /// The file is there, but its log of marks can't be read: what is
    /// written of it can't be known, so it is left, untouched, for later.
    Unsure(String),
    Kept(UnsavedFile),
}

fn path_in(folder: &Path) -> PathBuf {
    folder.join(UNSAVED_FILE)
}

/// The prefix of a file of writes kept by a Kata that couldn't hold the
/// folder: its batch id follows, then `.json`.
const OWN_FILE_PREFIX: &str = "unsaved-writes.batch-";

/// The file a Kata that can't hold the folder keeps `batch` in.
fn own_file(folder: &Path, batch: Batch) -> PathBuf {
    own_file_of(folder, batch.id)
}

/// The file of its own a Kata keeps the batch `id` in.
fn own_file_of(folder: &Path, id: uuid::Uuid) -> PathBuf {
    folder.join(format!("{OWN_FILE_PREFIX}{id}.json"))
}

/// The batch id a file of its own is named by.
fn own_file_id(name: &str) -> Option<uuid::Uuid> {
    name.strip_prefix(OWN_FILE_PREFIX)?.strip_suffix(".json")?.parse().ok()
}

/// Files of writes kept by Katas that couldn't hold the folder, by name.
/// Each batch in them says when its session began, which orders them.
fn own_files(folder: &Path) -> io::Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if own_file_id(&name).is_some() {
            found.push(name);
        }
    }
    Ok(found)
}

/// Whether any writes are kept in `folder`, held or not, to be written:
/// not a file of their own taken in, all of it in the file or written,
/// that only stands.
#[must_use]
pub fn any_kept(folder: &DataFolder) -> bool {
    let own = own_files(folder.path()).unwrap_or_default();
    match read_at(&path_in(folder.path())) {
        Read::Missing => !own.is_empty(),
        Read::Kept(file) => {
            file.head().is_some()
                || file.writing.is_some()
                || own.iter().any(|name| own_file_id(name).is_none_or(|id| !file.gathered.contains(&id)))
        }
        Read::Unreadable(_) | Read::Unsure(_) => true,
    }
}

/// The file in `folder`, its log of marks taken in.
fn read(folder: &Path) -> Read {
    match read_at(&path_in(folder)) {
        Read::Kept(mut file) => match file.take_progress(folder) {
            Ok(()) => Read::Kept(file),
            Err(e) => Read::Unsure(format!("{PROGRESS_FILE} couldn't be read: {e}")),
        },
        other => other,
    }
}

fn read_at(path: &Path) -> Read {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Read::Missing,
        Err(e) => return Read::Unreadable(e.to_string()),
    };
    let version = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value.get("version").and_then(serde_json::Value::as_u64));
    match version {
        Some(v) if (2..=u64::from(UNSAVED_VERSION)).contains(&v) => {
            match serde_json::from_slice::<UnsavedFile>(&bytes) {
                Ok(mut file) => {
                    file.version = UNSAVED_VERSION;
                    file.batches.retain(|batch| !batch.items.is_empty());
                    Read::Kept(file)
                }
                Err(e) => Read::Unreadable(format!("not a list of writes: {e}")),
            }
        }
        // One batch, begun before any other; its mark, if any, marks its head.
        Some(1) => match serde_json::from_slice::<FirstFile>(&bytes) {
            Ok(first) => {
                let mut file = UnsavedFile {
                    writing: first.writing,
                    set_aside: first.set_aside,
                    ..UnsavedFile::begun()
                };
                file.add(KeptBatch::of(Batch::began_at(i64::MIN), first.items.into()));
                Read::Kept(file)
            }
            Err(e) => Read::Unreadable(format!("not a list of writes: {e}")),
        },
        Some(v) if v > u64::from(UNSAVED_VERSION) => {
            Read::Unreadable(format!("written by a newer Kata (version {v})"))
        }
        Some(_) | None => Read::Unreadable("not a file of writes".into()),
    }
}

/// Replace the file in `held` with `file`, written beside it first.
fn store(held: &DataFolder, file: &UnsavedFile) -> io::Result<()> {
    write_whole(held, &path_in(held.path()), &serde_json::to_vec(file).map_err(io::Error::other)?)
}

/// Replace `path` in `held` with `bytes`, written beside it first. The
/// bytes reach the disk before the rename, and the rename before this
/// returns, so a power cut leaves the old file or the new one.
fn write_whole(held: &DataFolder, path: &Path, bytes: &[u8]) -> io::Result<()> {
    put_whole(held, path, bytes)?;
    held.sync_names()
}

/// As [`write_whole`], short of syncing the folder: once this returns, the
/// new file stands in the old one's place. On macOS `sync_all` asks the
/// drive itself to write through (`F_FULLFSYNC`).
fn put_whole(held: &DataFolder, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    let mut out = fs::File::create(&beside)?;
    out.write_all(bytes)?;
    held.sync_file(&out)?;
    drop(out);
    fs::rename(&beside, path)
}

/// The log's first line: the file it belongs to.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProgressHead {
    version: u32,
    file: uuid::Uuid,
}

fn progress_in(folder: &Path) -> PathBuf {
    folder.join(PROGRESS_FILE)
}

/// The marks logged in `folder` for the file stored under `id`, in order:
/// none if there is no log, or it is another's, and none from a line cut
/// short on.
///
/// # Errors
/// The disk's, when the log is there but can't be read.
fn marks_logged(folder: &Path, id: uuid::Uuid) -> io::Result<Vec<Mark>> {
    let bytes = match fs::read(progress_in(folder)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut lines = bytes.split_inclusive(|b| *b == b'\n').map(|line| line.strip_suffix(b"\n"));
    let head = lines.next().flatten().and_then(|line| serde_json::from_slice::<ProgressHead>(line).ok());
    if !head.is_some_and(|head| head.version == PROGRESS_VERSION && head.file == id) {
        return Ok(Vec::new());
    }
    Ok(lines.map_while(|line| line.and_then(|line| serde_json::from_slice(line).ok())).collect())
}

/// A log of marks begun, open to add to.
struct Progress {
    out: fs::File,
}

impl Progress {
    /// Store `file` as it stands, naming a fresh log, then begin that log.
    /// In that order: until the log is begun, the file names a log that
    /// isn't there, which marks nothing, and the log it named before
    /// stays as long as the file names it.
    fn begin(held: &DataFolder, file: &mut UnsavedFile) -> io::Result<Self> {
        let id = uuid::Uuid::new_v4();
        file.progress = Some(id);
        let stored = store(held, file);
        file.progress = None;
        stored?;
        let mut first = serde_json::to_vec(&ProgressHead { version: PROGRESS_VERSION, file: id })
            .map_err(io::Error::other)?;
        first.push(b'\n');
        let path = progress_in(held.path());
        write_whole(held, &path, &first)?;
        Ok(Self { out: fs::OpenOptions::new().append(true).open(path)? })
    }

    /// Add `mark`, lasting once this returns.
    fn log(&mut self, held: &DataFolder, mark: Mark) -> io::Result<()> {
        let mut line = serde_json::to_vec(&mark).map_err(io::Error::other)?;
        line.push(b'\n');
        self.out.write_all(&line)?;
        held.sync_file(&self.out)
    }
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

/// The card as a person knows it: its front's first line, cut short, with
/// clozes blanked so a notice never gives an answer away. Whatever the card's
/// kind, as a deleted card's isn't read.
fn named(front: &str) -> String {
    let front = kata_render::without_boxes(front, false);
    let front = kata_render::blank_clozes(&front, false);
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
fn not_applied_file(held: &DataFolder, notices: &mut Vec<Notice>) -> io::Result<NotAppliedFile> {
    let begun =
        || NotAppliedFile { version: NOT_APPLIED_VERSION, edits: vec![], rest: serde_json::Map::new() };
    let bytes = match fs::read(held.path().join(NOT_APPLIED_FILE)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(begun()),
        Err(e) => return Err(e),
    };
    let version = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|value| value.get("version").and_then(serde_json::Value::as_u64));
    let why = match version {
        Some(v) if v == u64::from(NOT_APPLIED_VERSION) => match serde_json::from_slice(&bytes) {
            Ok(file) => return Ok(file),
            Err(e) => format!("not a list of edits: {e}"),
        },
        Some(v) => format!("written by a newer Kata (version {v})"),
        None => "not a list of edits".into(),
    };
    let aside = set_aside(held, NOT_APPLIED_FILE, &why)?;
    notices.push(Notice::SetAside { file: name_of(&aside) });
    Ok(begun())
}

/// Keep an edit that wasn't written, for `why`, beside the others, and say
/// so in `notices`. Kept once in that file, however often a replay meets
/// it. If that file can't be written, the edit is kept alone in a file
/// named for it, so one path the disk refuses for good never holds up
/// the writes behind it.
///
/// # Errors
/// The disk's, when no copy can be kept: nothing is told, and the edit
/// must stay where it is kept now, or the person's text is lost.
fn keep_not_applied(held: &DataFolder, edit: NotApplied, notices: &mut Vec<Notice>) -> io::Result<()> {
    let (front, why) = (named(&edit.card_reads_now), edit.why);
    let edit = serde_json::to_value(edit).map_err(io::Error::other)?;
    let kept = match keep_with_others(held, &edit, notices) {
        Ok(()) => NOT_APPLIED_FILE.to_owned(),
        Err(e) => {
            eprintln!("kata: {NOT_APPLIED_FILE} couldn't be added to ({e}); the edit is kept beside it");
            name_of(&keep_alone(held, edit)?)
        }
    };
    notices.push(Notice::EditNotApplied { front, why, kept_in: Some(kept) });
    Ok(())
}

/// Add `edit` to the file of edits not applied, once: a copy kept before of
/// the same edit (the same card and what it set), by a replay stopped
/// before it was told, is brought up to date with why it wasn't applied and
/// how the card reads now, as last found.
fn keep_with_others(
    held: &DataFolder,
    edit: &serde_json::Value,
    notices: &mut Vec<Notice>,
) -> io::Result<()> {
    let mut file = not_applied_file(held, notices)?;
    match file.edits.iter().position(|kept| same_edit(kept, edit)) {
        Some(at) => file.edits[at] = edit.clone(),
        None => file.edits.push(edit.clone()),
    }
    let bytes = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
    kept_in(held, &held.path().join(NOT_APPLIED_FILE), &bytes)
}

/// Keep `edit` in a file of edits not applied of its own, under a name no
/// other file has: where it is. A copy kept before of the same edit (the
/// same card and what it set), by a replay stopped before the file said
/// so, is where it is kept: one copy an edit, however often replay stops.
/// That copy is brought up to date with why the edit wasn't applied and
/// how the card reads now, as last found.
fn keep_alone(held: &DataFolder, edit: serde_json::Value) -> io::Result<PathBuf> {
    if let Some((kept, mut file, at)) = kept_alone_before(held.path(), &edit) {
        if file.edits[at] != edit {
            file.edits[at] = edit;
            let brought = serde_json::to_vec_pretty(&file)
                .map_err(io::Error::other)
                .and_then(|bytes| kept_in(held, &kept, &bytes));
            // The copy as it stands still holds the edit: it is kept there
            // all the same, its reason as found before.
            if let Err(e) = brought {
                eprintln!("kata: an edit kept alone couldn't be brought up to date: {e}");
            }
        }
        return Ok(kept);
    }
    let file =
        NotAppliedFile { version: NOT_APPLIED_VERSION, edits: vec![edit], rest: serde_json::Map::new() };
    let path = free_name(held.path(), NOT_APPLIED_FILE, "edit")?;
    kept_in(held, &path, &serde_json::to_vec_pretty(&file).map_err(io::Error::other)?)?;
    Ok(path)
}

/// A file of its own in `folder` that already keeps `edit`, if one does:
/// where it is, what it holds, and which of its edits it is. One that
/// can't be listed or read is passed over: a new copy is kept.
fn kept_alone_before(folder: &Path, edit: &serde_json::Value) -> Option<(PathBuf, NotAppliedFile, usize)> {
    let stem = NOT_APPLIED_FILE.strip_suffix(".json").unwrap_or(NOT_APPLIED_FILE);
    let prefix = format!("{stem}.edit-");
    fs::read_dir(folder).ok()?.filter_map(Result::ok).map(|entry| entry.path()).find_map(|path| {
        if !name_of(&path).starts_with(&prefix) || path.extension().is_none_or(|ext| ext != "json") {
            return None;
        }
        let file = serde_json::from_slice::<NotAppliedFile>(&fs::read(&path).ok()?).ok()?;
        let at = file.edits.iter().position(|kept| same_edit(kept, edit))?;
        Some((path, file, at))
    })
}

/// Whether two edits not applied are the same edit: the same card and what
/// it set, whatever was found of why and of the card since.
fn same_edit(kept: &serde_json::Value, edit: &serde_json::Value) -> bool {
    ["card", "yourEdit"].iter().all(|key| kept.get(key) == edit.get(key))
}

/// A file in the data folder as the person is told of it: by its name
/// there, never a path, which would name their own folders.
fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// A name in `folder` beside the file `name`, marked `what` and the time,
/// that no file has yet.
fn free_name(folder: &Path, name: &str, what: &str) -> io::Result<PathBuf> {
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut free = folder.join(format!("{stem}.{what}-{ms}.json"));
    let mut n = 1;
    while free.try_exists()? {
        n += 1;
        free = folder.join(format!("{stem}.{what}-{ms}-{n}.json"));
    }
    Ok(free)
}

/// Move the unreadable file `name` in `held` out of the way, kept beside
/// under a name of its own, never over another.
fn set_aside(held: &DataFolder, name: &str, why: &str) -> io::Result<PathBuf> {
    let folder = held.path();
    let aside = free_name(folder, name, "unreadable")?;
    fs::rename(folder.join(name), &aside)?;
    renamed(held);
    eprintln!("kata: {name} couldn't be read ({why}); kept as {}", aside.display());
    Ok(aside)
}

/// Keep `items`, this session's `batch`, in the file in `held`, after any
/// it already holds (a replay that hasn't finished): those were queued
/// first. A batch the file holds already is kept once.
///
/// Once the file stands renamed into place they are kept ([`kept_in`]).
///
/// # Errors
/// The disk's, when the file can't be written; nothing is kept then.
pub fn keep(held: &DataFolder, batch: Batch, items: Vec<Kept>) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    // In a file of their own, added to the file by the next Kata to hold
    // the folder and read it.
    let own = |items| {
        let file =
            UnsavedFile { batches: VecDeque::from([KeptBatch::of(batch, items)]), ..UnsavedFile::begun() };
        let bytes = serde_json::to_vec(&file).map_err(io::Error::other)?;
        kept_in(held, &own_file(held.path(), batch), &bytes)
    };
    if !held.is_held() {
        // Another Kata may hold the file.
        return own(items);
    }
    let mut file = match read(held.path()) {
        // Stored again now, its log would be lost.
        Read::Unsure(why) => {
            eprintln!("kata: writes left on quitting are kept beside {UNSAVED_FILE}: {why}");
            return own(items);
        }
        Read::Kept(file) => file,
        Read::Missing => UnsavedFile::begun(),
        Read::Unreadable(why) => {
            let aside = set_aside(held, UNSAVED_FILE, &why)?;
            UnsavedFile { set_aside: vec![name_of(&aside)], ..UnsavedFile::begun() }
        }
    };
    if file.batches.iter().any(|kept| kept.id == batch.id) {
        return Ok(());
    }
    file.add(KeptBatch::of(batch, items));
    kept_in(held, &path_in(held.path()), &serde_json::to_vec(&file).map_err(io::Error::other)?)
}

/// Replace `path` in `held` with `bytes`, writes kept. Once the file
/// stands renamed into place they are kept, even if the folder then can't
/// be synced: in the file, they must leave the queue, or they would be
/// written from both.
fn kept_in(held: &DataFolder, path: &Path, bytes: &[u8]) -> io::Result<()> {
    put_whole(held, path, bytes)?;
    renamed(held);
    Ok(())
}

/// Sync `held`'s names after a rename or removal that has landed. Its
/// effects count from then on, and what the person is told says so: a
/// sync that fails is logged, never taken as the change undone.
fn renamed(held: &DataFolder) {
    if let Err(e) = held.sync_names() {
        eprintln!("kata: a change in the data folder stands, but the folder couldn't be synced: {e}");
    }
}

/// How many of each kind of write wait in `folder`, as [`waiting_on`]
/// finds them.
#[must_use]
pub fn waiting(folder: &DataFolder, lib: Option<&Library>) -> Unsaved {
    waiting_on(folder, lib).left
}

/// The writes kept that still wait: how many of each kind, and the cards
/// their answers are to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waiting {
    pub left: Unsaved,
    pub answered: HashSet<CardId>,
}

impl Waiting {
    fn add(&mut self, item: &Kept) {
        count(&mut self.left, item);
        if let Kept::Review { prompt, .. } = item {
            self.answered.insert(prompt.card);
        }
    }
}

/// The writes that wait in `folder`: in the file, not a head its mark
/// shows written in `lib` (without the library, every item), and in files
/// of their own not yet taken in, a batch the file holds already counted
/// once. A file of its own this session leaves as it was is counted too:
/// nothing in it is written yet, so its cards must not be offered again.
#[must_use]
pub fn waiting_on(folder: &DataFolder, lib: Option<&Library>) -> Waiting {
    let file = match read(folder.path()) {
        Read::Kept(file) => Some(file),
        // Each counted, as none is known written.
        Read::Unsure(_) => match read_at(&path_in(folder.path())) {
            Read::Kept(file) => Some(file),
            _ => None,
        },
        Read::Missing | Read::Unreadable(_) => None,
    };
    let mut left = Waiting::default();
    let mut counted = HashSet::new();
    let mut gathered = HashSet::new();
    if let Some(file) = &file {
        let head_written = file
            .writing
            .zip(lib)
            .is_some_and(|(mark, lib)| lib.written_by(mark.device).is_ok_and(|reached| reached > mark.seq));
        for item in file.items().skip(usize::from(head_written)) {
            left.add(item);
        }
        counted.extend(file.batches.iter().map(|batch| batch.id));
        gathered.extend(file.gathered.iter().copied());
    }
    for name in own_files(folder.path()).unwrap_or_default() {
        let Some(id) = own_file_id(&name) else { continue };
        if gathered.contains(&id) {
            continue;
        }
        if let Read::Kept(own) = read_at(&folder.path().join(&name)) {
            for batch in own.batches.iter().filter(|batch| counted.insert(batch.id)) {
                batch.items.iter().for_each(|item| left.add(item));
            }
        }
    }
    left
}

/// Count `item` in `left`, by its kind.
fn count(left: &mut Unsaved, item: &Kept) {
    let count = match item {
        Kept::Review { .. } => &mut left.answers,
        Kept::Retract { .. } => &mut left.undos,
        Kept::Edit { .. } => &mut left.edits,
    };
    *count = count.saturating_add(1);
}

/// Write the items kept in `folder` to `lib`, in order, as the queue writes
/// them, then remove the file. For opening, before anything else.
/// What the person should hear of is added to `notices`.
pub fn replay(held: &DataFolder, lib: &mut Library, notices: &mut Vec<Notice>) -> Replayed {
    replay_with(held, lib, notices, |_| ())
}

/// Where a replay has reached, for tests to stop it there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The file marks the `n`th item of this run as being written; it is
    /// written next.
    Marked(usize),
    /// The `n`th item is written, and the file doesn't say so yet.
    Written(usize),
}

/// As [`replay`], for opening: it starts no write after `budget`
/// ([`OPENING_BUDGET`]), whatever the count, though a write under way then
/// finishes (a busy library can hold one up to SQLite's own timeout). What
/// is left then waits in the file ([`Replayed::Paused`]).
pub fn replay_at_open(
    held: &DataFolder,
    lib: &mut Library,
    notices: &mut Vec<Notice>,
    budget: Duration,
) -> Replayed {
    let until = Instant::now().checked_add(budget.saturating_sub(PAUSE_ROOM));
    replay_until(held, lib, notices, until, |_| ())
}

/// As [`replay`], calling `step` at each [`Step`]: where a crash would
/// leave it.
pub fn replay_with(
    held: &DataFolder,
    lib: &mut Library,
    notices: &mut Vec<Notice>,
    step: impl FnMut(Step),
) -> Replayed {
    replay_until(held, lib, notices, None, step)
}

/// As [`replay_with`], starting no write after `until`.
fn replay_until(
    held: &DataFolder,
    lib: &mut Library,
    notices: &mut Vec<Notice>,
    until: Option<Instant>,
    mut step: impl FnMut(Step),
) -> Replayed {
    let mut replaying = match begin_replay(held, lib, notices) {
        Ok(replaying) => replaying,
        Err(ended) => return ended,
    };
    loop {
        // Out of time, it starts no more writes.
        if until.is_some_and(|until| Instant::now() >= until) && replaying.file.head().is_some() {
            return replaying.pause(held, lib);
        }
        if let Some(ended) = replaying.write_next(held, lib, notices, &mut step) {
            return ended;
        }
    }
}

/// A replay under way, between writes: what is left of the file, and its
/// log. Between writes the library may be let go, for reads and the
/// session's other writes: each write is marked and made while it is held,
/// and one that tells those after it has the file stored before it is let
/// go, so what a mark stands for never rests on what came after it.
pub(crate) struct Replaying {
    file: UnsavedFile,
    progress: Option<Progress>,
    /// Once a mark may stand, in the file or its log, a stop leaves it there.
    marked: bool,
    /// This run's last mark.
    last: Option<Mark>,
    n: usize,
}

/// Begin replaying the file in `held` into `lib`: writes kept beside it
/// taken in, and its head settled by its mark. `Err` with how the replay
/// ended, when there is nothing to write or it can't begin.
pub(crate) fn begin_replay(
    held: &DataFolder,
    lib: &mut Library,
    notices: &mut Vec<Notice>,
) -> Result<Replaying, Replayed> {
    if !held.is_held() {
        return Err(Replayed::Unguarded);
    }
    if let Err(e) = gather(held, notices) {
        return Err(Replayed::Stopped(format!(
            "writes kept beside {UNSAVED_FILE} couldn't be added to it: {e}"
        )));
    }
    let mut file = match read(held.path()) {
        Read::Missing => return Err(Replayed::Nothing),
        Read::Unsure(why) => return Err(Replayed::Stopped(why)),
        Read::Kept(file) => file,
        Read::Unreadable(why) => {
            return Err(match set_aside(held, UNSAVED_FILE, &why) {
                Ok(aside) => {
                    notices.push(Notice::SetAside { file: name_of(&aside) });
                    Replayed::SetAside(aside)
                }
                Err(e) => Replayed::Stopped(format!("{UNSAVED_FILE} couldn't be set aside: {e}")),
            });
        }
    };
    // Told once: the file says so no more from its next update.
    for name in std::mem::take(&mut file.set_aside) {
        notices.push(Notice::SetAside { file: name });
    }
    if let Err(e) = settle_mark(lib, &mut file) {
        return Err(Replayed::Stopped(message(&e)));
    }
    Ok(Replaying { file, progress: None, marked: false, last: None, n: 0 })
}

impl Replaying {
    /// Stop here, writes left. If the last mark shows its write made, the
    /// file and its log stand as a crash here would leave them, and this
    /// session writes on under a new writer, as after a crash. If that
    /// write made nothing (an answer refused, an edit not applied), its
    /// mark would read as not written, and the item be tried again: the
    /// file is stored as it now stands instead, naming no log. Should that
    /// store fail, the mark stands, and the item is tried once more, to be
    /// refused or not applied again.
    fn pause(&mut self, held: &DataFolder, lib: &mut Library) -> Replayed {
        let made =
            self.last.is_none_or(|mark| lib.written_by(mark.device).is_ok_and(|reached| reached > mark.seq));
        if !made && held.is_held() {
            self.file.writing = None;
            match store(held, &self.file) {
                Ok(()) => return Replayed::Paused,
                Err(e) => eprintln!("kata: {UNSAVED_FILE} couldn't be updated as replay paused: {e}"),
            }
        }
        leave_mark(lib, self.marked);
        Replayed::Paused
    }

    /// Write the next item, marked first: `None` while more are left, or
    /// how the replay ended. Not while the folder is no longer held alone:
    /// then nothing more is written, and the writes wait.
    pub(crate) fn write_next(
        &mut self,
        held: &DataFolder,
        lib: &mut Library,
        notices: &mut Vec<Notice>,
        step: &mut impl FnMut(Step),
    ) -> Option<Replayed> {
        // Checked before the file is stored or removed at the end too: by
        // then it may be another Kata's.
        if !held.is_held() {
            leave_mark(lib, self.marked);
            return Some(Replayed::Unguarded);
        }
        let file = &mut self.file;
        let Some(next) = file.head().cloned() else {
            let file = std::mem::replace(file, UnsavedFile::begun());
            return Some(finished(held, lib, file, self.marked, notices));
        };
        let reached = match lib.written_by(lib.device()) {
            Ok(seq) => seq,
            Err(e) => return Some(stopped(lib, self.marked, e.to_string())),
        };
        let log = match &mut self.progress {
            Some(log) => log,
            None => match Progress::begin(held, file) {
                Ok(log) => self.progress.insert(log),
                Err(e) => {
                    return Some(stopped(
                        lib,
                        self.marked,
                        format!("{UNSAVED_FILE} couldn't be updated: {e}"),
                    ));
                }
            },
        };
        self.marked = true;
        let mark = Mark { device: lib.device(), seq: reached };
        self.last = Some(mark);
        if let Err(e) = log.log(held, mark) {
            return Some(stopped(lib, self.marked, format!("{PROGRESS_FILE} couldn't be added to: {e}")));
        }
        step(Step::Marked(self.n));
        let mut followed = false;
        match write_kept(lib, &next) {
            Err(e) if !lasting(&e) => {
                // Certainly not written: the mark goes, the file stored as
                // it stands, naming no log, or this session's later writes
                // would pass it and the head be taken as written. If it
                // can't go, this session writes on under a new writer id,
                // which leaves the mark's writer where it stopped: the mark
                // then always reads as not written.
                file.writing = None;
                let cleared = store(held, file);
                return Some(stopped(lib, cleared.is_err(), message(&e)));
            }
            done => match (not_applied(lib, &next, &done), &next) {
                (Some((why, front)), Kept::Edit { card, fields, .. }) => {
                    let edit =
                        NotApplied { card: *card, why, card_reads_now: front, your_edit: fields.clone() };
                    // Not kept aside: it stays the head, its mark standing
                    // for nothing written, and is met again when tried again.
                    if let Err(e) = keep_not_applied(held, edit, notices) {
                        let why = format!("an edit kept from quitting couldn't be kept aside: {e}");
                        return Some(stopped(lib, self.marked, why));
                    }
                }
                // An answer for a card deleted since, or an undo of an answer
                // never stored, is dropped as the queue drops it while open.
                (_, _) => match done {
                    Err(e) => eprintln!("kata: a write kept from quitting was dropped: {}", message(&e)),
                    Ok(done) => followed = follow(file.head_batch(), &next, &done),
                },
            },
        }
        step(Step::Written(self.n));
        self.n += 1;
        file.pop_head();
        // What a write told those after it is in no mark: the file is
        // stored as it now stands, beginning a new log, before the library
        // is let go.
        if followed {
            self.progress = None;
            if file.head().is_some() {
                match Progress::begin(held, file) {
                    Ok(log) => self.progress = Some(log),
                    Err(e) => {
                        return Some(stopped(
                            lib,
                            self.marked,
                            format!("{UNSAVED_FILE} couldn't be updated: {e}"),
                        ));
                    }
                }
            }
        }
        None
    }
}

/// Every write in `file` is written: remove it, or keep it while it names
/// files of their own taken in that still stand. `marked` as in [`stopped`].
fn finished(
    held: &DataFolder,
    lib: &mut Library,
    mut file: UnsavedFile,
    marked: bool,
    notices: &mut Vec<Notice>,
) -> Replayed {
    // Files of their own taken in that still stand: the file stays, naming
    // them, so they are never taken in again.
    file.gathered.retain(|id| own_file_of(held.path(), *id).exists());
    let gathered = file.gathered.clone();
    file.told_not_removed.retain(|id| gathered.contains(id));
    if !file.gathered.is_empty() {
        file.writing = None;
        // Stored only if it says something new: a file that only names
        // files standing is left as it is, open after open.
        if let Ok(bytes) = serde_json::to_vec(&file)
            && fs::read(path_in(held.path())).is_ok_and(|stored| stored == bytes)
        {
            return Replayed::Written;
        }
        return match store(held, &file) {
            Ok(()) => Replayed::Written,
            Err(e) => stopped(lib, marked, format!("{UNSAVED_FILE} couldn't be updated: {e}")),
        };
    }
    // Every item is written and marked done but the head's: a file left
    // behind is found written by its mark at the next replay, and removed
    // then.
    if let Err(e) = fs::remove_file(path_in(held.path())) {
        notices.push(Notice::NotRemoved { file: UNSAVED_FILE.into() });
        leave_mark(lib, marked);
        return Replayed::NotRemoved(format!("{UNSAVED_FILE} couldn't be removed: {e}"));
    }
    // Removed. Should the removal not last, the file comes back as it was
    // last stored, with its log, so nothing is written twice.
    if let Err(e) = held.sync_names() {
        // The file may come back naming its log: the log stays with it.
        eprintln!("kata: {UNSAVED_FILE} is removed, but the data folder couldn't be synced: {e}");
        return Replayed::Written;
    }
    // Belonging to no file now, the log marks nothing: removed only to tidy.
    if let Err(e) = fs::remove_file(progress_in(held.path()))
        && e.kind() != io::ErrorKind::NotFound
    {
        eprintln!("kata: {PROGRESS_FILE} couldn't be removed: {e}");
    }
    Replayed::Written
}

/// Add the writes kept in files of their own, by Katas that couldn't hold
/// the folder, to the file, oldest first, then remove those files. A batch
/// the file holds already (added before a stop) is added once. One that
/// can't be read is set aside, and said so in `notices`.
fn gather(held: &DataFolder, notices: &mut Vec<Notice>) -> io::Result<()> {
    let names: Vec<_> = own_files(held.path())?.into_iter().filter(|name| !held.leaves(name)).collect();
    if names.is_empty() {
        return Ok(());
    }
    let mut file = match read(held.path()) {
        Read::Kept(file) => file,
        Read::Missing => UnsavedFile::begun(),
        Read::Unsure(why) => return Err(io::Error::other(why)),
        Read::Unreadable(why) => {
            let aside = set_aside(held, UNSAVED_FILE, &why)?;
            notices.push(Notice::SetAside { file: name_of(&aside) });
            UnsavedFile::begun()
        }
    };
    let (mut gathered, mut batches) = (Vec::new(), Vec::new());
    let mut changed = false;
    // Whether the file naming files taken in surely lasts: asked once, of
    // the first such file met.
    let mut lasts = None;
    for name in names {
        let Some(id) = own_file_id(&name) else { continue };
        // Taken in before: only its file is left to remove, once the file
        // naming it surely lasts. One that can't be removed is told until
        // the page has heard it (see [`record_told`]).
        if file.gathered.contains(&id) {
            if !*lasts.get_or_insert_with(|| synced(held)) {
                continue;
            }
            match fs::remove_file(held.path().join(&name)) {
                Ok(()) => {
                    file.gathered.retain(|taken| *taken != id);
                    file.told_not_removed.retain(|taken| *taken != id);
                    changed = true;
                }
                Err(e) => not_removed(held, name, &e, file.told_not_removed.contains(&id), notices),
            }
            continue;
        }
        match read_at(&held.path().join(&name)) {
            Read::Kept(own) => {
                gathered.push((name, id, own.batches.iter().map(|batch| batch.id).collect::<Vec<_>>()));
                batches.extend(own.batches);
            }
            Read::Unreadable(why) => match set_aside(held, &name, &why) {
                Ok(aside) => notices.push(Notice::SetAside { file: name_of(&aside) }),
                Err(e) => left_as_it_was(held, name, &e, notices),
            },
            // A file of its own names no log.
            Read::Missing | Read::Unsure(_) => {}
        }
    }
    let bytes = |file: &UnsavedFile| serde_json::to_vec(file).map_err(io::Error::other);
    if gathered.is_empty() {
        if changed {
            kept_in(held, &path_in(held.path()), &bytes(&file)?)?;
        }
        return Ok(());
    }
    // Earliest begun first: the first may become the head.
    batches.sort_by_key(|batch| batch.began_ms);
    for batch in batches {
        file.add(batch);
    }
    // In the file once it stands renamed into place, each file they came
    // from named as taken in: should one of those files stay, through any
    // fault, it is never taken in again. Each then goes, but only once the
    // folder is synced: until then the file may not last, and they must.
    // One that can't go keeps its writes, left out of the file again, for
    // later; should that store fail, the file still names it as taken in.
    file.gathered.extend(gathered.iter().map(|(_, id, _)| *id));
    write_whole(held, &path_in(held.path()), &bytes(&file)?)?;
    let (mut kept_out, mut removed) = (Vec::new(), Vec::new());
    for (name, id, ids) in gathered {
        match fs::remove_file(held.path().join(&name)) {
            Ok(()) => removed.push(id),
            Err(e) => {
                left_as_it_was(held, name, &e, notices);
                kept_out.extend(ids);
                file.gathered.retain(|taken| *taken != id);
            }
        }
    }
    // A removal lasts once the folder is synced. Until then the file still
    // names it as taken in: a removal lost in a crash brings back a file
    // that would otherwise be taken in twice. Named, it is removed again
    // later, and the file stops naming it once it is gone.
    let lasts = removed.is_empty()
        || held
            .sync_names()
            .inspect_err(|e| {
                eprintln!("kata: files taken in are removed, but the data folder couldn't be synced: {e}");
            })
            .is_ok();
    if lasts {
        file.gathered.retain(|taken| !removed.contains(taken));
    }
    file.batches.retain(|batch| !kept_out.contains(&batch.id));
    if lasts || !kept_out.is_empty() {
        kept_in(held, &path_in(held.path()), &bytes(&file)?)?;
    }
    Ok(())
}

/// Whether `held`'s names are synced, so a rename made before lasts.
fn synced(held: &DataFolder) -> bool {
    held.sync_names()
        .inspect_err(|e| eprintln!("kata: files taken in are left until the data folder can be synced: {e}"))
        .is_ok()
}

/// A file of its own taken in before, its writes in the file or written,
/// that couldn't be removed for `why`: left for the rest of this session,
/// and told once, unless the page heard it at an open before (`told`).
fn not_removed(held: &DataFolder, name: String, why: &io::Error, told: bool, notices: &mut Vec<Notice>) {
    eprintln!("kata: {name}, taken in, couldn't be removed ({why})");
    if held.leave(&name) && !told {
        notices.push(Notice::NotRemoved { file: name });
    }
}

/// The page has heard that the files `heard` couldn't be removed: record
/// it in the file in `held`, so no later open tells them again. Never
/// while the file is being replayed; a fault only means they are told
/// again.
pub(crate) fn record_told(held: &DataFolder, heard: &[String]) {
    if !held.is_held() {
        return;
    }
    let Read::Kept(mut file) = read(held.path()) else { return };
    let before = file.told_not_removed.len();
    for id in heard.iter().filter_map(|name| own_file_id(name)) {
        if file.gathered.contains(&id) && !file.told_not_removed.contains(&id) {
            file.told_not_removed.push(id);
        }
    }
    if file.told_not_removed.len() != before
        && let Err(e) = store(held, &file)
    {
        eprintln!("kata: {UNSAVED_FILE} couldn't record what was told: {e}");
    }
}

/// Leave the file `name` in `held` as it is for the rest of this session,
/// for `why`, and tell the person once.
fn left_as_it_was(held: &DataFolder, name: String, why: &io::Error, notices: &mut Vec<Notice>) {
    eprintln!("kata: {name} couldn't be taken in or set aside ({why}); left as it was");
    if held.leave(&name) {
        notices.push(Notice::LeftAsItWas { file: name });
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
    let Some(head) = file.head().cloned() else { return Ok(()) };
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
    follow(file.head_batch(), &head, &done);
    file.pop_head();
    Ok(())
}

/// What a written item tells those after it in its `batch`, as the queue
/// that kept them would: an undo learns its answer's review, and the same
/// editor's later edit from the same read goes from the new stamp. That
/// stamp moved on only for the fields the editor wrote. Another editor's
/// edit, or one of no editor known from an older file, goes from its own
/// read: one of another field is written all the same, and one of a field
/// or the kind this one changed meets it as a change made since (decision
/// 101). Another session's writes are never told: a ticket names an
/// answer only in its own session, and an edit read in another session
/// meets this one as a change made since. `batch` begins with the written
/// item itself, never told. `true` if any after it was.
fn follow(batch: Option<&mut VecDeque<Kept>>, written: &Kept, done: &Done) -> bool {
    let Some(items) = batch else { return false };
    let mut told = false;
    match (written, done) {
        (Kept::Review { ticket, .. }, Done::Review(review)) => {
            for item in items.iter_mut().skip(1) {
                if let Kept::Retract { ticket: t, review: r @ None } = item
                    && t == ticket
                {
                    *r = Some(*review);
                    told = true;
                }
            }
        }
        (
            Kept::Edit { card, seen, editor: Some(editor), .. },
            Done::Edit(EditOutcomeView::Saved { seen: now }),
        ) => {
            for item in items.iter_mut().skip(1) {
                if let Kept::Edit { card: c, seen: s, editor: Some(e), .. } = item
                    && c == card
                    && s == seen
                    && e == editor
                {
                    s.clone_from(now);
                    told = true;
                }
            }
        }
        _ => {}
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::{Arc, Mutex};

    #[test]
    fn a_file_written_whole_syncs_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whole.json");
        let local = tempfile::tempdir().unwrap();
        write_whole(
            &DataFolder::hold_in(dir.path(), &[local.path()], fs::File::try_lock).unwrap(),
            &path,
            b"first",
        )
        .unwrap();
        // The folder is synced once the new file stands in the old one's place.
        let synced = Arc::new(Mutex::new(Vec::new()));
        let held =
            DataFolder::hold_in(dir.path(), &[local.path()], fs::File::try_lock).unwrap().syncing_with({
                let synced = Arc::clone(&synced);
                move |folder| {
                    synced.lock().unwrap().push((folder.to_path_buf(), fs::read(folder.join("whole.json"))?));
                    Ok(())
                }
            });
        write_whole(&held, &path, b"second").unwrap();
        assert_eq!(*synced.lock().unwrap(), [(dir.path().to_path_buf(), b"second".to_vec())]);
        assert_eq!(fs::read(&path).unwrap(), b"second");
    }

    #[test]
    fn a_notice_names_a_cloze_card_without_its_answers() {
        assert_eq!(named("{{c1::secret\nsecret}} over lines\nsecond"), "[\u{2026}] over lines");
        assert_eq!(named(&format!("{{{{c1::{}}}}} end", "secret ".repeat(20))), "[\u{2026}] end");
    }

    #[test]
    fn an_edit_kept_alone_again_reuses_its_copy_and_another_edit_gets_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        let held = DataFolder::hold_in(dir.path(), &[local.path()], fs::File::try_lock).unwrap();
        let edit = |front: &str| serde_json::json!({"card": "made-up", "why": "changedElsewhere", "yourEdit": [front]});
        let first = keep_alone(&held, edit("one")).unwrap();
        assert_eq!(keep_alone(&held, edit("one")).unwrap(), first, "the same edit, one copy");
        let other = keep_alone(&held, edit("two")).unwrap();
        assert_ne!(other, first, "another edit, a copy of its own");
        assert_eq!(keep_alone(&held, edit("two")).unwrap(), other);
    }

    #[test]
    fn an_edit_not_applied_met_again_is_listed_once_with_why_and_how_the_card_reads_as_last_found() {
        let dir = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        let held = DataFolder::hold_in(dir.path(), &[local.path()], fs::File::try_lock).unwrap();
        let edit = |why: &str, now: &str| serde_json::json!({"card": "made-up", "why": why, "cardReadsNow": now, "yourEdit": ["one"]});
        let other = serde_json::json!({"card": "another", "why": "cardDeleted", "cardReadsNow": "", "yourEdit": ["two"]});
        let mut notices = Vec::new();
        keep_with_others(&held, &edit("changedElsewhere", "Before"), &mut notices).unwrap();
        keep_with_others(&held, &other, &mut notices).unwrap();
        keep_with_others(&held, &edit("cardDeleted", "After"), &mut notices).unwrap();
        let kept: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join(NOT_APPLIED_FILE)).unwrap()).unwrap();
        assert_eq!(kept["edits"], serde_json::json!([edit("cardDeleted", "After"), other]));
    }

    #[test]
    fn an_edit_kept_alone_again_tells_why_and_how_the_card_reads_as_last_found() {
        let dir = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        let held = DataFolder::hold_in(dir.path(), &[local.path()], fs::File::try_lock).unwrap();
        let edit = |why: &str, now: &str| serde_json::json!({"card": "made-up", "why": why, "cardReadsNow": now, "yourEdit": ["one"]});
        let first = keep_alone(&held, edit("changedElsewhere", "Before")).unwrap();
        assert_eq!(keep_alone(&held, edit("cardDeleted", "After")).unwrap(), first, "one copy");
        let kept: serde_json::Value = serde_json::from_slice(&fs::read(&first).unwrap()).unwrap();
        assert_eq!(kept["edits"], serde_json::json!([edit("cardDeleted", "After")]));
    }
}
