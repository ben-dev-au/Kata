// SPDX-License-Identifier: AGPL-3.0-or-later
//! Compaction: many small files in the folder become a few archives. A file
//! is removed only once an archive holding every event its name or cover
//! claims stands in the folder, written and read back by this device, so no
//! event is lost wherever a compaction stops or however many devices
//! compact at once.

use std::io::ErrorKind;

use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

use super::requests::is_gone;
use super::survey::{Found, Survey};
use super::{FolderTransport, SyncError, SyncReport, failed};
use crate::folder::Folder;
use crate::format::{self, Cover, MAX_FILE, Range};

/// Segments in the folder past which they are compacted into archives.
pub const COMPACT_SEGMENTS: usize = 256;

/// Small archives in the folder past which they are merged.
pub const MERGE_ARCHIVES: usize = 8;

/// About the most a compaction puts in one archive, so archives stay well
/// within the largest file read and a round's compaction costs little.
const ARCHIVE_BYTES: u64 = 16 * 1024 * 1024;

impl<F: Folder> FolderTransport<F> {
    /// Compact the folder if it holds too many segments or small archives:
    /// one archive a round, of files whose events the library holds. Then
    /// remove requests whose askers have gone.
    pub(super) fn compact(
        &self,
        library: &Library,
        survey: &Survey,
        known: &VersionVector,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let (segments, archives): (Vec<&Found>, Vec<&Found>) =
            survey.found.iter().partition(|f| f.cover.is_none());
        let small: Vec<&Found> = archives.into_iter().filter(|f| f.len < ARCHIVE_BYTES / 2).collect();
        let candidates = if segments.len() > COMPACT_SEGMENTS {
            segments
        } else if small.len() > MERGE_ARCHIVES {
            small
        } else {
            return Ok(());
        };
        let held = |f: &&Found| f.ranges.iter().all(|r| r.last <= known.get(r.writer));
        let picked = pack(candidates.into_iter().filter(held).collect());
        if picked.len() < 2 || !self.supersede(library, &picked, report)? {
            return Ok(());
        }
        let now = self.wall.now_ms();
        for request in survey.requests.iter().filter(|r| is_gone(&r.wanted, now)) {
            if let Err(e) = self.folder.remove(&request.path) {
                failed(e, report)?;
            }
        }
        Ok(())
    }

    /// Write one archive holding every event `files` claim, read it back,
    /// then remove the files: segments, and covers before their archives.
    /// `true` once the archive stands.
    fn supersede(
        &self,
        library: &Library,
        files: &[&Found],
        report: &mut SyncReport,
    ) -> Result<bool, SyncError> {
        let ranges = merged(files.iter().flat_map(|f| f.ranges.iter().copied()).collect());
        let mut events = Vec::new();
        for r in &ranges {
            let part = library.events_between(r.writer, r.first, r.last, usize::MAX)?;
            // Not held whole after all: compact another time.
            if part.len() as u64 != r.count() {
                return Ok(false);
            }
            events.extend(part);
        }
        let id = format::compaction_id(&ranges);
        let (archive, cover) = format::encode_archive(id, ranges, &events);
        if archive.len() as u64 > MAX_FILE {
            return Ok(false);
        }
        // An archive already under this id is another device's compaction
        // of the same files: kept, and read back like this one.
        for (path, bytes) in
            [(format::archive_path(id), archive), (format::cover_path(id), format::encode_cover(&cover))]
        {
            if let Err(e) = self.folder.create(&path, &bytes)
                && e.kind() != ErrorKind::AlreadyExists
            {
                return failed(e, report).map(|()| false);
            }
        }
        if !self.reads_back(&cover) {
            return Ok(false);
        }
        for file in files {
            let paths = match &file.cover {
                // The archive just written, when it holds no more than one
                // of the files: kept.
                Some(c) if c.id == id => continue,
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
        Ok(true)
    }

    /// Whether the archive `cover` describes reads back whole from the
    /// folder, holding just the events its cover lists.
    fn reads_back(&self, cover: &Cover) -> bool {
        let read = |path: &str| self.folder.read(path, MAX_FILE).ok();
        let Some(Ok(there)) = read(&format::cover_path(cover.id)).map(|b| format::decode_cover(&b)) else {
            return false;
        };
        there.ranges == cover.ranges
            && read(&format::archive_path(cover.id))
                .is_some_and(|b| format::decode_archive(&there, &b).is_ok())
    }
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
