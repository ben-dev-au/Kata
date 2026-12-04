// SPDX-License-Identifier: AGPL-3.0-or-later
//! One sync round through a shared folder: check the format, see what the
//! folder holds, take in what the library lacks, and publish what the folder
//! lacks.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, ErrorKind};

use kata_core::CoreError;
use kata_core::clock::WallClock;
use kata_core::event::Event;
use kata_core::ids::DeviceId;
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

use crate::backup;
use crate::folder::{Folder, Listed};
use crate::format::{self, Cover, FormatError, MAX_FILE, Range};

/// The most events applied in one transaction, so a big archive never holds
/// the library's write lock for long.
const APPLY_CHUNK: usize = 10_000;

/// Roughly the most bytes in one published segment, well under `MAX_FILE`.
const SEGMENT_BYTES: usize = 8 * 1024 * 1024;

/// How many rounds in a row a file may stay shorter than its name says, or
/// a cover stay undownloaded, before a device stops waiting for it: it then
/// publishes the events again itself. A damaged `format.json` is reported
/// after as many.
const PATIENCE: u32 = 3;

/// A way to keep a library in step with other devices.
pub trait Transport {
    /// Run one sync round.
    ///
    /// # Errors
    /// `NewerFormat` when a newer Kata wrote the folder (nothing changes);
    /// `Damaged` when `format.json` stays unreadable; folder or database
    /// errors.
    fn sync(&mut self, library: &mut Library) -> Result<SyncReport, SyncError>;
}

/// What one round did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SyncReport {
    /// Events taken in from the folder for the first time.
    pub applied: u64,
    /// Events published to the folder.
    pub published: u64,
    /// Files needed but not downloaded or whole yet. The app shows quiet
    /// progress.
    pub waiting: u32,
    /// Files needed but not usable: damaged, refused, or unreadable.
    pub skipped: u32,
    /// Files removed by compaction.
    pub compacted: u32,
    /// Whether this round wrote today's backup.
    pub backed_up: bool,
}

/// Why a round stopped.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// A newer Kata wrote the folder, in this format version. Update to sync.
    #[error("the sync folder was written by a newer Kata (format {0}); update Kata to keep syncing")]
    NewerFormat(u32),
    /// A file sync can't do without stayed unreadable.
    #[error("the sync folder's {0} is damaged; delete it and Kata will write it again")]
    Damaged(String),
    #[error("sync folder error: {0}")]
    Folder(#[from] io::Error),
    #[error(transparent)]
    Core(#[from] CoreError),
}

/// A segment or archive in the folder, and the events it promises.
struct Found {
    path: String,
    listed: Listed,
    /// The length it must have: from a segment's name, or an archive's cover.
    len: u64,
    /// `None` for a segment; an archive's cover.
    cover: Option<Cover>,
    ranges: Vec<Range>,
}

impl Found {
    /// Whether it is as long as promised. One cut short, emptied, or still
    /// arriving is not.
    fn whole(&self) -> bool {
        self.listed.len == self.len
    }
}

/// What a round found in the folder.
struct Survey {
    found: Vec<Found>,
    /// Whether a cover couldn't be read yet, and hasn't run out of patience.
    cover_pending: bool,
}

/// Sync through a folder a cloud provider keeps in step.
pub struct FolderTransport<F: Folder> {
    folder: F,
    /// The device's own clock, which dates the daily backup.
    wall: Box<dyn WallClock>,
    /// Files taken in this session, by path. A file never changes under its
    /// name, so none is read twice, even past a gap in the events.
    taken: HashSet<String>,
    /// How many rounds in a row each path has been found unusable: shorter
    /// than promised, a cover undownloaded, or a damaged `format.json`.
    strikes: HashMap<String, u32>,
}

impl<F: Folder> FolderTransport<F> {
    #[must_use]
    pub fn new(folder: F, wall: Box<dyn WallClock>) -> Self {
        Self { folder, wall, taken: HashSet::new(), strikes: HashMap::new() }
    }

    /// The folder this transport syncs through.
    pub fn folder(&self) -> &F {
        &self.folder
    }

    /// Check `format.json`, writing it into a new folder. `false` while it
    /// can't be read yet: the round may read, but must not write.
    fn check_format(&self, report: &mut SyncReport, round: &mut Strikes) -> Result<bool, SyncError> {
        let top = self.folder.list("")?;
        let Some(listed) = top.iter().find(|l| l.name == "format.json") else {
            return match self.folder.create("format.json", &format::encode_format()) {
                Ok(()) => Ok(true),
                // Another device's arrived meanwhile: read it next round.
                Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
                Err(e) => Err(e.into()),
            };
        };
        if !listed.ready {
            self.folder.request("format.json")?;
            report.waiting += 1;
            return Ok(false);
        }
        let decoded = match self.folder.read("format.json", 4096) {
            Ok(bytes) => format::decode_format(&bytes),
            Err(e) if is_passing(&e) || e.kind() == ErrorKind::NotFound => {
                report.waiting += 1;
                return Ok(false);
            }
            Err(e) => Err(FormatError::Invalid(e.to_string())),
        };
        match decoded {
            Ok(_) => Ok(true),
            Err(FormatError::Newer(v)) => Err(SyncError::NewerFormat(v)),
            Err(FormatError::Invalid(_)) => {
                // Perhaps still arriving; damaged if it stays this way.
                if round.strike(&self.strikes, "format.json") >= PATIENCE {
                    return Err(SyncError::Damaged("format.json".into()));
                }
                report.skipped += 1;
                Ok(false)
            }
        }
    }

    /// A folder's entries. One that can't be listed (not a folder, or no
    /// access) is skipped, so one bad entry never stops a round.
    fn list(&self, dir: &str, report: &mut SyncReport) -> Vec<Listed> {
        self.folder.list(dir).unwrap_or_else(|_| {
            report.skipped += 1;
            Vec::new()
        })
    }

    /// Every segment, and every archive whose cover can be read. Covers not
    /// downloaded yet are requested.
    fn survey(&self, report: &mut SyncReport, round: &mut Strikes) -> Survey {
        let mut found = Vec::new();
        for dir in self.list("log", report) {
            if format::parse_writer(&dir.name).is_none() {
                continue;
            }
            for file in self.list(&format!("log/{}", dir.name), report) {
                if let Some((range, len)) = format::parse_segment_name(&dir.name, &file.name) {
                    found.push(Found {
                        path: format::segment_path(&range, len),
                        listed: file,
                        len,
                        cover: None,
                        ranges: vec![range],
                    });
                }
            }
        }
        let mut archives: BTreeMap<uuid::Uuid, (Option<Listed>, Option<Listed>)> = BTreeMap::new();
        for file in self.list("archive", report) {
            if let Some((id, is_cover)) = format::parse_archive_name(&file.name) {
                let entry = archives.entry(id).or_default();
                if is_cover { entry.1 = Some(file) } else { entry.0 = Some(file) }
            }
        }
        let mut cover_pending = false;
        for (id, entry) in archives {
            // An archive counts only with its cover, which is written after it.
            let (Some(archive), Some(cover)) = entry else { continue };
            let path = format::cover_path(id);
            let Some(bytes) = self.fetch(&path, &cover, report) else {
                // Until its cover is read, an archive may hold any events.
                cover_pending |= may_arrive(&cover) && round.strike(&self.strikes, &path) < PATIENCE;
                continue;
            };
            match format::decode_cover(&bytes) {
                Ok(c) if c.id == id => {
                    let ranges = c.ranges.clone();
                    found.push(Found {
                        path: format::archive_path(id),
                        listed: archive,
                        len: c.len,
                        cover: Some(c),
                        ranges,
                    });
                }
                // A cover from a newer Kata in a folder of this format is
                // skipped like any other file this Kata can't use.
                _ => report.skipped += 1,
            }
        }
        Survey { found, cover_pending }
    }

    /// A file's bytes, if it can be read now. A placeholder is requested and
    /// counted as waiting; a file too big or unreadable is counted as
    /// skipped; a file gone meanwhile is passed over.
    fn fetch(&self, path: &str, listed: &Listed, report: &mut SyncReport) -> Option<Vec<u8>> {
        if listed.len > MAX_FILE {
            report.skipped += 1;
            return None;
        }
        if !listed.ready {
            if self.folder.request(path).is_ok() {
                report.waiting += 1;
            } else {
                report.skipped += 1;
            }
            return None;
        }
        match self.folder.read(path, MAX_FILE) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) if is_passing(&e) => {
                report.waiting += 1;
                None
            }
            // Too big, not a file, no access: this file only.
            Err(_) => {
                report.skipped += 1;
                None
            }
        }
    }

    /// Take in every file holding events the library lacks: archives first
    /// (they hold the most), then segments in order, so each file usually
    /// extends what came before and later files covered by it are passed
    /// over unread.
    fn pull(
        &mut self,
        library: &mut Library,
        found: &[Found],
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let mut known = library.version_vector()?;
        let mut order: Vec<&Found> = found.iter().collect();
        order.sort_by_key(|f| (f.cover.is_none(), f.ranges.first().map(|r| (r.writer, r.first))));
        for file in order {
            if self.taken.contains(&file.path) || file.ranges.iter().all(|r| r.last <= known.get(r.writer)) {
                continue;
            }
            if !file.whole() {
                // Shorter than promised: still arriving, or damaged.
                report.skipped += 1;
                continue;
            }
            let Some(bytes) = self.fetch(&file.path, &file.listed, report) else { continue };
            let decoded = match &file.cover {
                Some(cover) => format::decode_archive(cover, &bytes),
                None if bytes.len() as u64 == file.len => format::decode_segment(&file.ranges[0], &bytes),
                None => Err(FormatError::Invalid("not the length its name says".into())),
            };
            // A file from a newer Kata in a folder of this format is skipped
            // like any other this Kata can't use.
            let Ok(events) = decoded else {
                report.skipped += 1;
                continue;
            };
            if !apply(library, &events, report)? {
                report.skipped += 1;
                continue;
            }
            self.taken.insert(file.path.clone());
            for range in &file.ranges {
                if range.first <= known.get(range.writer) + 1 && range.last > known.get(range.writer) {
                    known.set(range.writer, range.last);
                }
            }
        }
        Ok(())
    }

    /// Publish every event the library holds and the folder lacks, as
    /// segments of consecutive events of one writer. Events a file shorter
    /// than promised holds count as there while it may still arrive.
    fn push(
        &self,
        library: &Library,
        survey: &Survey,
        report: &mut SyncReport,
        round: &mut Strikes,
    ) -> Result<(), SyncError> {
        if survey.cover_pending {
            return Ok(());
        }
        let mut held = Vec::new();
        for file in &survey.found {
            if file.whole() {
                held.push(file);
            } else if round.strike(&self.strikes, &file.path) < PATIENCE {
                report.waiting += 1;
                held.push(file);
            }
        }
        let coverage = Coverage::of(held.into_iter());
        let events = library.events_since(&coverage.unbroken())?;
        let mut run: Vec<Event> = Vec::new();
        let mut size = 0;
        for event in events {
            if coverage.covers(event.id.device, event.id.seq) {
                continue;
            }
            let line = serde_json::to_vec(&event).map_or(0, |l| l.len() + 1);
            let follows = run
                .last()
                .is_some_and(|last| last.id.device == event.id.device && last.id.seq + 1 == event.id.seq);
            if !run.is_empty() && (!follows || size + line > SEGMENT_BYTES) {
                self.publish(&std::mem::take(&mut run), report)?;
                size = 0;
            }
            size += line;
            run.push(event);
        }
        if !run.is_empty() {
            self.publish(&run, report)?;
        }
        Ok(())
    }

    /// Write one segment of consecutive events of one writer. If its name
    /// is taken by anything but this very segment (a damaged copy, or a
    /// look-alike name on a file system that ignores case), write the
    /// events as an archive instead, under a fresh name.
    fn publish(&self, run: &[Event], report: &mut SyncReport) -> Result<(), SyncError> {
        let (Some(first), Some(last)) = (run.first(), run.last()) else { return Ok(()) };
        let range = Range { writer: first.id.device, first: first.id.seq, last: last.id.seq };
        let bytes = format::encode_segment(&range, run);
        let len = bytes.len() as u64;
        let path = format::segment_path(&range, len);
        match self.folder.create(&path, &bytes) {
            Ok(()) => {
                report.published += run.len() as u64;
                Ok(())
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let (dir, name) = path.rsplit_once('/').unwrap_or(("", &path));
                let there = self.folder.list(dir)?.into_iter().any(|l| l.name == name && l.len == len);
                // Another device published the same events under the same name.
                if there {
                    return Ok(());
                }
                let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], run);
                self.folder.create(&format::archive_path(cover.id), &archive)?;
                self.folder.create(&format::cover_path(cover.id), &format::encode_cover(&cover))?;
                report.published += run.len() as u64;
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }
}

impl<F: Folder> Transport for FolderTransport<F> {
    fn sync(&mut self, library: &mut Library) -> Result<SyncReport, SyncError> {
        let mut report = SyncReport::default();
        let mut round = Strikes::default();
        // Reading is safe before the format is known (each file names its
        // own version), so a new device asks for every file at once.
        let may_write = self.check_format(&mut report, &mut round)?;
        let survey = self.survey(&mut report, &mut round);
        self.pull(library, &survey.found, &mut report)?;
        if may_write {
            self.push(library, &survey, &mut report, &mut round)?;
            // A backup that can't be made (a junk entry where `backups/`
            // goes, say) is skipped: it never stops sync.
            match backup::back_up(&self.folder, library, self.wall.now_ms()) {
                Ok(done) => report.backed_up = done.wrote,
                Err(_) => report.skipped += 1,
            }
        }
        // A path not struck this round starts again from nothing.
        self.strikes = round.0;
        Ok(report)
    }
}

/// The strikes counted this round.
#[derive(Default)]
struct Strikes(HashMap<String, u32>);

impl Strikes {
    /// Count a strike against `path` this round, after `before`'s, and
    /// return the count.
    fn strike(&mut self, before: &HashMap<String, u32>, path: &str) -> u32 {
        let count = before.get(path).copied().unwrap_or(0) + 1;
        self.0.insert(path.to_owned(), count);
        count
    }
}

/// Apply a file's events in chunks. `false` if the core refused them; the
/// chunks before stay applied, since events never change.
fn apply(library: &mut Library, events: &[Event], report: &mut SyncReport) -> Result<bool, SyncError> {
    for chunk in events.chunks(APPLY_CHUNK) {
        match library.apply_remote(chunk) {
            Ok(done) => report.applied += done.applied as u64,
            Err(CoreError::InvalidInput(_)) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

/// Whether a file not read yet may still arrive: not downloaded yet, rather
/// than too big to read.
fn may_arrive(listed: &Listed) -> bool {
    !listed.ready && listed.len <= MAX_FILE
}

/// A file that may become readable soon: a placeholder read too early.
fn is_passing(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::TimedOut)
}

/// Which events the folder holds, by the files counted as holding them.
struct Coverage(HashMap<DeviceId, Vec<(u64, u64)>>);

impl Coverage {
    fn of<'f>(files: impl Iterator<Item = &'f Found>) -> Self {
        let mut by_writer: HashMap<DeviceId, Vec<(u64, u64)>> = HashMap::new();
        for range in files.flat_map(|f| &f.ranges) {
            by_writer.entry(range.writer).or_default().push((range.first, range.last));
        }
        for spans in by_writer.values_mut() {
            spans.sort_unstable();
            let mut merged: Vec<(u64, u64)> = Vec::with_capacity(spans.len());
            for &(first, last) in spans.iter() {
                match merged.last_mut() {
                    Some(prev) if first <= prev.1.saturating_add(1) => prev.1 = prev.1.max(last),
                    _ => merged.push((first, last)),
                }
            }
            *spans = merged;
        }
        Self(by_writer)
    }

    /// For each writer, the events held without a gap from the first.
    fn unbroken(&self) -> VersionVector {
        let mut vv = VersionVector::default();
        for (&writer, spans) in &self.0 {
            if let Some(&(1, last)) = spans.first() {
                vv.set(writer, last);
            }
        }
        vv
    }

    fn covers(&self, writer: DeviceId, seq: u64) -> bool {
        self.0.get(&writer).is_some_and(|spans| {
            let at = spans.partition_point(|&(first, _)| first <= seq);
            at > 0 && spans[at - 1].1 >= seq
        })
    }
}
