// SPDX-License-Identifier: AGPL-3.0-or-later
//! Compaction: many small files in the folder become a few archives. A file
//! is removed only once an archive holding every event its name or cover
//! claims has stood in the folder a day, read back by this device every
//! round (written by it, or by another device compacting the same events),
//! so no event is lost wherever a compaction stops, however many devices
//! compact at once, or if a provider loses the pair soon after.
//! Every round the folder is also tidied: requests whose askers have gone,
//! archives left without their covers, request and writer folders left
//! empty, and second-named twins.

use std::collections::HashMap;
use std::io::{self, ErrorKind};

use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

use super::requests::is_gone;
use super::survey::{CoverState, Fetched, Found, Survey};
use super::{Already, FolderTransport, SyncError, SyncReport, failed};
use crate::folder::Folder;
use crate::format::{self, Cover, MAX_FILE, Range};

/// Segments in the folder past which they are compacted into archives.
pub const COMPACT_SEGMENTS: usize = 256;

/// Small archives in the folder past which they are merged.
pub const MERGE_ARCHIVES: usize = 8;

/// How many files the folder holds before a round compacts it. For tests
/// and measurements only: the app keeps the defaults, which
/// `docs/sync-format.md` documents.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Thresholds {
    /// Segments past which they are compacted into archives.
    pub segments: usize,
    /// Small archives past which they are merged.
    pub small_archives: usize,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self { segments: COMPACT_SEGMENTS, small_archives: MERGE_ARCHIVES }
    }
}

/// About the most a compaction puts in one archive, so archives stay well
/// within the largest file read and a round's compaction costs little.
const ARCHIVE_BYTES: u64 = 16 * 1024 * 1024;

/// How long a compaction's pair stands, read back whole every round,
/// before the files it replaces go.
const STAND_MS: i64 = 24 * 60 * 60 * 1000;

/// The most pairs standing at once, as each is read whole every round. No
/// compaction starts while this many stand.
const MAX_STANDING: usize = 4;

/// The most originals of conflict copies read in a round to check they
/// are whole before their copies go.
const MAX_ORIGINAL_READS: usize = 4;

/// How long an archive stands without its cover, by this device's watch,
/// before it is taken for one whose writing or removal stopped between the
/// two (alone, it claims nothing, so it can go); and how long a request or
/// writer folder stands empty before it goes.
const ALONE_MS: i64 = 24 * 60 * 60 * 1000;

/// The longest gap between rounds that still counts as watching. After a
/// longer one (a device asleep, or its clock jumping) the folder may not
/// have caught up, so the day starts again.
const WATCH_GAP_MS: i64 = 60 * 60 * 1000;

impl<F: Folder> FolderTransport<F> {
    /// Tidy the folder, then compact it if it holds too many segments or
    /// small archives: one archive a round, of files whose events the
    /// library holds. Archives holding events a listed request asks for
    /// aren't merged, as an answerer would write the answers again.
    pub(super) fn compact(
        &mut self,
        library: &Library,
        survey: &Survey,
        known: &VersionVector,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        self.tidy(survey, report)?;
        let (segments, archives): (Vec<&Found>, Vec<&Found>) =
            survey.found.iter().partition(|f| f.cover.is_none());
        // One pair a round, the first whose first-named archive may still
        // read back here.
        if let Some(first) = twins(&archives)
            .into_iter()
            .find(|f| f.cover.as_ref().is_some_and(|c| !self.memory.foreign.contains(&c.id)))
        {
            self.drop_twin(first, report)?;
        }
        let held = self.stand(&archives, &survey.found, report)?;
        if self.memory.standing.len() >= MAX_STANDING {
            return Ok(());
        }
        // Files a standing pair holds wait for it, uncounted.
        let standing = &self.memory.standing;
        let free = |f: &&Found| {
            !f.cover.as_ref().is_some_and(|c| standing.contains_key(&c.id))
                && !f.ranges.iter().all(|r| within(&held, r))
        };
        let segments: Vec<&Found> = segments.into_iter().filter(free).collect();
        let archives: Vec<&Found> = archives.into_iter().filter(free).collect();
        let asked = merged(survey.requests.iter().chain(&survey.own).map(|r| r.wanted.range).collect());
        let asked_for = |f: &Found| f.ranges.iter().any(|r| overlaps(&asked, r));
        let small: Vec<&Found> =
            archives.into_iter().filter(|f| f.len < ARCHIVE_BYTES / 2 && !asked_for(f)).collect();
        let candidates = if segments.len() > self.thresholds.segments {
            segments
        } else if small.len() > self.thresholds.small_archives {
            small
        } else {
            return Ok(());
        };
        let held = |f: &&Found| f.ranges.iter().all(|r| r.last <= known.get(r.writer));
        let picked = pack(candidates.into_iter().filter(held).collect());
        if picked.len() >= 2 {
            self.supersede(library, &picked, report)?;
        }
        Ok(())
    }

    /// Whether the file at `path` checks whole: taken in, read and checked
    /// before, or read and checked now, `MAX_ORIGINAL_READS` a round at most.
    fn whole_original(&mut self, path: &str, found: &HashMap<&str, &Found>, reads: &mut usize) -> bool {
        if self.memory.taken.contains(path) || self.memory.verified.contains(path) {
            return true;
        }
        let whole = match found.get(path) {
            Some(file) if *reads < MAX_ORIGINAL_READS => {
                *reads += 1;
                match self.fetch(path, &file.listed) {
                    Fetched::Bytes(bytes) => match &file.cover {
                        Some(cover) => format::check_archive(cover, &bytes).is_ok(),
                        None => {
                            bytes.len() as u64 == file.len
                                && format::check_segment(&file.ranges[0], &bytes).is_ok()
                        }
                    },
                    _ => false,
                }
            }
            // A cover is whole once read.
            None => matches!(self.memory.covers.get(path), Some((_, CoverState::Read(_)))),
            Some(_) => false,
        };
        if whole {
            self.memory.verified.insert(path.to_owned());
        }
        whole
    }

    /// Remove providers' conflict copies listed beside originals that check
    /// whole, and what this device has watched a day: requests whose askers
    /// look gone, archives standing without their covers, and request and
    /// writer folders standing empty.
    fn tidy(&mut self, survey: &Survey, report: &mut SyncReport) -> Result<(), SyncError> {
        let now = self.wall.now_ms();
        let found: HashMap<&str, &Found> = survey.found.iter().map(|f| (f.path.as_str(), f)).collect();
        let mut reads = 0;
        for copy in &survey.copies {
            // A copy may be the only good one of its file: it stays until
            // its original checks whole.
            if self.whole_original(&copy.original, &found, &mut reads)
                && let Err(e) = self.folder.remove(&copy.path)
            {
                failed(e, report)?;
            }
        }
        // After a gap, or a clock gone back, an archive's watch starts again:
        // its cover may be on its way. An empty folder's doesn't: removing it
        // can lose only a request, which is asked again.
        let watching = self.memory.tidied.is_some_and(|t| t <= now && now - t <= WATCH_GAP_MS);
        self.memory.tidied = Some(now);
        let seen = std::mem::take(&mut self.memory.alone);
        // An archive whose cover this round wrote isn't alone any more. A
        // request's name dates it by its asker's clock, which may be wrong,
        // or this device's may be: a day watched here as well means one
        // clock far ahead can't remove every request as it's made.
        let archives = survey.alone.iter().filter(|path| !self.memory.covered.contains(*path));
        let gone = survey.requests.iter().filter(|r| is_gone(&r.wanted, now)).map(|r| &r.path);
        let folders = survey.empty.iter().map(|path| (path, true));
        for (path, folder) in archives.chain(gone).map(|path| (path, false)).chain(folders) {
            let since = seen.get(path).copied().filter(|_| watching || folder).unwrap_or(now);
            // Nor is a folder removed in the first round after a gap, when
            // this device's copy of it is at its most out of date.
            if now - since <= ALONE_MS || (folder && !watching) {
                self.memory.alone.insert(path.clone(), since);
                continue;
            }
            let removed = if folder { self.folder.remove_dir(path) } else { self.folder.remove(path) };
            if let Err(e) = removed {
                failed(e, report)?;
            }
        }
        Ok(())
    }

    /// Remove the second-named twin of archive `first`, once `first` reads
    /// back whole here. Every device takes the first name for the one to
    /// keep, so no two devices each keep a different twin.
    fn drop_twin(&mut self, first: &Found, report: &mut SyncReport) -> Result<(), SyncError> {
        let Some(cover) = &first.cover else { return Ok(()) };
        if self.read_back(cover, None, report) != Already::Same {
            return Ok(());
        }
        let second = format::second_id(cover.id);
        for path in [format::cover_path(second), format::archive_path(second)] {
            if let Err(e) = self.folder.remove(&path) {
                return failed(e, report);
            }
        }
        Ok(())
    }

    /// Read back each pair this device has seen stand, and remove the files
    /// one holds every event of once it has stood a day. The events of
    /// pairs still standing, sorted and joined.
    fn stand(
        &mut self,
        archives: &[&Found],
        found: &[Found],
        report: &mut SyncReport,
    ) -> Result<Vec<Range>, SyncError> {
        let now = self.wall.now_ms();
        let mut held = Vec::new();
        for archive in archives {
            let Some(cover) = &archive.cover else { continue };
            let Some(&since) = self.memory.standing.get(&cover.id) else { continue };
            let ranges = merged(cover.ranges.clone());
            match self.read_back(cover, None, report) {
                Already::Same => {}
                // Not here whole yet: its files wait with it.
                Already::Waiting => {
                    held.extend(ranges);
                    continue;
                }
                // Damaged or gone: the files stay, and the day starts again
                // with whatever pair next holds them.
                Already::Foreign => {
                    self.memory.standing.remove(&cover.id);
                    continue;
                }
            }
            // A clock gone back starts the day again.
            if since > now {
                self.memory.standing.insert(cover.id, now);
            }
            if since > now || now - since < STAND_MS {
                held.extend(ranges);
                continue;
            }
            // Every file whose events the pair holds, but the pair and any
            // twin of it, which another device may be keeping.
            let files: Vec<&Found> = found
                .iter()
                .filter(|f| {
                    !(f.cover.is_some() && f.ranges == cover.ranges)
                        && f.ranges.iter().all(|r| within(&ranges, r))
                })
                .collect();
            self.remove_files(&files, report)?;
            self.memory.standing.remove(&cover.id);
        }
        Ok(merged(held))
    }

    /// Remove `files`: segments, and covers before their archives.
    fn remove_files(&mut self, files: &[&Found], report: &mut SyncReport) -> Result<(), SyncError> {
        for file in files {
            let paths = match &file.cover {
                Some(c) => vec![format::cover_path(c.id), file.path.clone()],
                None => vec![file.path.clone()],
            };
            for path in paths {
                if let Err(e) = self.folder.remove(&path) {
                    // A cover that stays keeps its archive too.
                    failed(e, report)?;
                    break;
                }
                report.compacted += 1;
            }
        }
        Ok(())
    }

    /// Write one archive holding every event `files` claim and read it
    /// back. Its files go once it has stood a day (`stand`). `true` once
    /// the archive stands.
    fn supersede(
        &mut self,
        library: &Library,
        files: &[&Found],
        report: &mut SyncReport,
    ) -> Result<bool, SyncError> {
        let ranges = merged(files.iter().flat_map(|f| f.ranges.iter().copied()).collect());
        let first = format::compaction_id(&ranges);
        let Some(id) = self.free_name(first) else { return Ok(false) };
        // As stored, never decoded: a planted line of empty tags decodes to
        // about 20 times its size.
        let mut events = Vec::new();
        for r in &ranges {
            let part = library.stored_between(r.writer, r.first, r.last, usize::MAX)?;
            // Not held whole after all: compact another time.
            if part.len() as u64 != r.count() {
                return Ok(false);
            }
            events.extend(part);
        }
        let (archive, cover) = format::encode_archive_stored(id, ranges, &events);
        drop(events);
        if archive.len() as u64 > MAX_FILE {
            return Ok(false);
        }
        // An archive already under this id is another device's compaction
        // of the same events: kept, and read back like this one, so it
        // must be just what this one would be.
        for (path, bytes) in
            [(format::archive_path(id), &archive), (format::cover_path(id), &format::encode_cover(&cover))]
        {
            if let Err(e) = self.folder.create(&path, bytes)
                && e.kind() != ErrorKind::AlreadyExists
            {
                return failed(e, report).map(|()| false);
            }
        }
        if self.read_back(&cover, Some(&archive), report) != Already::Same {
            return Ok(false);
        }
        self.memory.standing.entry(id).or_insert_with(|| self.wall.now_ms());
        Ok(true)
    }

    /// Read back the archive `cover` describes, and judge whether it holds
    /// just the events its cover lists, under the id its name gives. With
    /// `archive`, the bytes this device wrote, the pair must be just those
    /// and that cover: only then is it sure a new device can take in every
    /// event, as this device's own library did.
    fn read_back(&mut self, cover: &Cover, archive: Option<&[u8]>, report: &mut SyncReport) -> Already {
        let path = format::cover_path(cover.id);
        let there = match self.folder.read(&path, MAX_FILE) {
            Ok(bytes) => match format::decode_cover(&bytes) {
                Ok(there) if archive.is_some() && there == *cover => there,
                Ok(there) if archive.is_none() && there.ranges == cover.ranges && there.id == cover.id => {
                    there
                }
                // One cut short of this cover may still be arriving.
                Err(_) if format::encode_cover(cover).starts_with(&bytes) => {
                    let arriving = io::Error::new(ErrorKind::WouldBlock, "still arriving");
                    return self.judge(cover.id, &path, Err(arriving), report);
                }
                _ => return self.judge(cover.id, &path, Ok(false), report),
            },
            Err(e) => return self.judge(cover.id, &path, Err(e), report),
        };
        let path = format::archive_path(cover.id);
        let read = self.folder.read(&path, MAX_FILE).and_then(|b| match archive {
            // One cut short may still be arriving.
            Some(archive) if b.len() < archive.len() && archive.starts_with(&b) => {
                Err(io::Error::new(ErrorKind::WouldBlock, "still arriving"))
            }
            Some(archive) => Ok(b == archive),
            None if (b.len() as u64) < there.len => {
                Err(io::Error::new(ErrorKind::WouldBlock, "still arriving"))
            }
            None => Ok(format::check_archive(&there, &b).is_ok()),
        });
        self.judge(cover.id, &path, read, report)
    }
}

/// The first-named archives standing with a second-named twin holding the
/// same events, in path order.
fn twins<'a>(archives: &[&'a Found]) -> Vec<&'a Found> {
    let by_id: HashMap<_, &Found> =
        archives.iter().filter_map(|f| Some((f.cover.as_ref()?.id, *f))).collect();
    let mut twins: Vec<_> = by_id
        .iter()
        .filter(|&(&id, first)| by_id.get(&format::second_id(id)).is_some_and(|s| s.ranges == first.ranges))
        .map(|(_, &first)| first)
        .collect();
    twins.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    twins
}

/// Whether `r` shares an event with any of `ranges`, which are sorted and
/// joined as `merged` leaves them.
fn overlaps(ranges: &[Range], r: &Range) -> bool {
    let at = ranges.partition_point(|a| (a.writer, a.last) < (r.writer, r.first));
    ranges.get(at).is_some_and(|a| a.writer == r.writer && a.first <= r.last)
}

/// Whether every event of `r` is in `ranges`, which are sorted and joined
/// as `merged` leaves them.
fn within(ranges: &[Range], r: &Range) -> bool {
    let at = ranges.partition_point(|a| (a.writer, a.last) < (r.writer, r.first));
    ranges.get(at).is_some_and(|a| a.writer == r.writer && a.first <= r.first && r.last <= a.last)
}

/// The smallest files first, as many as fit one archive.
fn pack(mut files: Vec<&Found>) -> Vec<&Found> {
    files.sort_unstable_by(|a, b| (a.len, &a.path).cmp(&(b.len, &b.path)));
    let mut total = 0;
    files
        .into_iter()
        .take_while(|f| {
            total += f.len;
            total <= ARCHIVE_BYTES
        })
        .collect()
}

/// `ranges` sorted, with those of one writer that overlap or meet joined,
/// so each event is listed once.
fn merged(mut ranges: Vec<Range>) -> Vec<Range> {
    ranges.sort_unstable_by_key(|r| (r.writer, r.first));
    let mut out: Vec<Range> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            Some(last) if last.writer == r.writer && r.first <= last.last.saturating_add(1) => {
                last.last = last.last.max(r.last);
            }
            _ => out.push(r),
        }
    }
    out
}
