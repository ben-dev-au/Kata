// SPDX-License-Identifier: AGPL-3.0-or-later
//! One sync round through a shared folder: check the format, see what the
//! folder holds, take in what the library lacks, and publish what the folder
//! lacks.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, ErrorKind};

use kata_core::CoreError;
use kata_core::event::Event;
use kata_core::ids::DeviceId;
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

use crate::folder::{Folder, Listed};
use crate::format::{self, Cover, FormatError, MAX_FILE, Range};

/// The most events applied in one transaction, so a big archive never holds
/// the library's write lock for long.
const APPLY_CHUNK: usize = 10_000;

/// Roughly the most bytes in one published segment, well under `MAX_FILE`.
const SEGMENT_BYTES: usize = 8 * 1024 * 1024;

/// A way to keep a library in step with other devices.
pub trait Transport {
    /// Run one sync round.
    ///
    /// # Errors
    /// `NewerFormat` when a newer Kata wrote the folder (nothing changes);
    /// folder or database errors.
    fn sync(&mut self, library: &mut Library) -> Result<SyncReport, SyncError>;
}

/// What one round did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SyncReport {
    /// Events taken in from the folder for the first time.
    pub applied: u64,
    /// Events published to the folder.
    pub published: u64,
    /// Files needed but not downloaded yet. The app shows quiet progress.
    pub waiting: u32,
    /// Files needed but not usable: still arriving, damaged, or refused.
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
    #[error("sync folder error: {0}")]
    Folder(#[from] io::Error),
    #[error(transparent)]
    Core(#[from] CoreError),
}

/// A segment or archive in the folder, and the events it promises.
struct Found {
    path: String,
    listed: Listed,
    /// `None` for a segment; an archive's cover.
    cover: Option<Cover>,
    ranges: Vec<Range>,
}

/// Sync through a folder a cloud provider keeps in step.
pub struct FolderTransport<F: Folder> {
    folder: F,
}

impl<F: Folder> FolderTransport<F> {
    #[must_use]
    pub fn new(folder: F) -> Self {
        Self { folder }
    }

    /// The folder this transport syncs through.
    pub fn folder(&self) -> &F {
        &self.folder
    }

    /// Check `format.json`, writing it into a new folder. `false` while it
    /// can't be read yet: the round may read, but must not write.
    fn check_format(&self, report: &mut SyncReport) -> Result<bool, SyncError> {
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
        let bytes = match self.folder.read("format.json", 4096) {
            Ok(bytes) => bytes,
            Err(e) if is_passing(&e) => {
                report.waiting += 1;
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        };
        match format::decode_format(&bytes) {
            Ok(_) => Ok(true),
            Err(FormatError::Newer(v)) => Err(SyncError::NewerFormat(v)),
            Err(FormatError::Invalid(_)) => {
                report.skipped += 1;
                Ok(false)
            }
        }
    }

    /// Every segment, and every archive whose cover can be read. Covers not
    /// downloaded yet are requested.
    fn survey(&self, report: &mut SyncReport) -> Result<Vec<Found>, SyncError> {
        let mut found = Vec::new();
        for dir in self.folder.list("log")? {
            if format::parse_writer(&dir.name).is_none() {
                continue;
            }
            for file in self.folder.list(&format!("log/{}", dir.name))? {
                if let Some(range) = format::parse_segment_name(&dir.name, &file.name) {
                    found.push(Found {
                        path: format::segment_path(&range),
                        listed: file,
                        cover: None,
                        ranges: vec![range],
                    });
                }
            }
        }
        let mut archives: BTreeMap<uuid::Uuid, (Option<Listed>, Option<Listed>)> = BTreeMap::new();
        for file in self.folder.list("archive")? {
            if let Some((id, is_cover)) = format::parse_archive_name(&file.name) {
                let entry = archives.entry(id).or_default();
                if is_cover { entry.1 = Some(file) } else { entry.0 = Some(file) }
            }
        }
        for (id, entry) in archives {
            // An archive counts only with its cover, which is written after it.
            let (Some(archive), Some(cover)) = entry else { continue };
            let path = format::cover_path(id);
            let Some(bytes) = self.fetch(&path, &cover, report)? else { continue };
            match format::decode_cover(&bytes) {
                Ok(c) if c.id == id => {
                    let ranges = c.ranges.clone();
                    found.push(Found {
                        path: format::archive_path(id),
                        listed: archive,
                        cover: Some(c),
                        ranges,
                    });
                }
                Ok(_) | Err(FormatError::Invalid(_)) => report.skipped += 1,
                Err(FormatError::Newer(v)) => return Err(SyncError::NewerFormat(v)),
            }
        }
        Ok(found)
    }

    /// A file's bytes, if it can be read now. A placeholder is requested and
    /// counted as waiting; a file too big or unreadable is counted as
    /// skipped; a file gone meanwhile is passed over.
    fn fetch(
        &self,
        path: &str,
        listed: &Listed,
        report: &mut SyncReport,
    ) -> Result<Option<Vec<u8>>, SyncError> {
        if listed.len > MAX_FILE {
            report.skipped += 1;
            return Ok(None);
        }
        if !listed.ready {
            self.folder.request(path)?;
            report.waiting += 1;
            return Ok(None);
        }
        match self.folder.read(path, MAX_FILE) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) if is_passing(&e) => {
                report.waiting += 1;
                Ok(None)
            }
            Err(e) if e.kind() == ErrorKind::InvalidData => {
                report.skipped += 1;
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Take in every file holding events the library lacks: archives first
    /// (they hold the most), then segments in order, so each file usually
    /// extends what came before and later files covered by it are passed
    /// over unread.
    fn pull(&self, library: &mut Library, found: &[Found], report: &mut SyncReport) -> Result<(), SyncError> {
        let mut known = library.version_vector()?;
        let mut order: Vec<&Found> = found.iter().collect();
        order.sort_by_key(|f| (f.cover.is_none(), f.ranges.first().map(|r| (r.writer, r.first))));
        for file in order {
            if file.ranges.iter().all(|r| r.last <= known.get(r.writer)) {
                continue;
            }
            let Some(bytes) = self.fetch(&file.path, &file.listed, report)? else { continue };
            let decoded = match &file.cover {
                Some(cover) => format::decode_archive(cover, &bytes),
                None => format::decode_segment(&file.ranges[0], &bytes),
            };
            let events = match decoded {
                Ok(events) => events,
                Err(FormatError::Invalid(_)) => {
                    report.skipped += 1;
                    continue;
                }
                Err(FormatError::Newer(v)) => return Err(SyncError::NewerFormat(v)),
            };
            if !apply(library, &events, report)? {
                report.skipped += 1;
                continue;
            }
            for range in &file.ranges {
                if range.first <= known.get(range.writer) + 1 && range.last > known.get(range.writer) {
                    known.set(range.writer, range.last);
                }
            }
        }
        Ok(())
    }

    /// Publish every event the library holds and the folder lacks, as
    /// segments of consecutive events of one writer.
    fn push(&self, library: &Library, found: &[Found], report: &mut SyncReport) -> Result<(), SyncError> {
        let coverage = Coverage::of(found);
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

    /// Write one segment of consecutive events of one writer.
    fn publish(&self, run: &[Event], report: &mut SyncReport) -> Result<(), SyncError> {
        let (Some(first), Some(last)) = (run.first(), run.last()) else { return Ok(()) };
        let range = Range { writer: first.id.device, first: first.id.seq, last: last.id.seq };
        match self.folder.create(&format::segment_path(&range), &format::encode_segment(&range, run)) {
            Ok(()) => {
                report.published += run.len() as u64;
                Ok(())
            }
            // Another device published the same events under the same name.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

impl<F: Folder> Transport for FolderTransport<F> {
    fn sync(&mut self, library: &mut Library) -> Result<SyncReport, SyncError> {
        let mut report = SyncReport::default();
        // Reading is safe before the format is known (each file names its
        // own version), so a new device asks for every file at once.
        let may_write = self.check_format(&mut report)?;
        let found = self.survey(&mut report)?;
        self.pull(library, &found, &mut report)?;
        if may_write {
            self.push(library, &found, &mut report)?;
        }
        Ok(report)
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

/// A file that may become readable soon: a placeholder read too early.
fn is_passing(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::TimedOut)
}

/// Which events the folder holds, by the names and covers of its files.
struct Coverage(HashMap<DeviceId, Vec<(u64, u64)>>);

impl Coverage {
    fn of(found: &[Found]) -> Self {
        let mut by_writer: HashMap<DeviceId, Vec<(u64, u64)>> = HashMap::new();
        for range in found.iter().flat_map(|f| &f.ranges) {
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
