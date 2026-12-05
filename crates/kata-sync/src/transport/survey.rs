// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a round finds in the folder: segments, archives with their covers,
//! and requests for events.

use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;

use kata_core::ids::DeviceId;

use super::{DOWNLOAD_PATIENCE, FolderTransport, PATIENCE, Strikes, SyncReport, downloading, is_passing};
use crate::folder::{Folder, Listed};
use crate::format::{self, Cover, FormatError, MAX_FILE, Range};

/// A segment or archive in the folder, and the events it promises.
pub(super) struct Found {
    /// Its path, spelt as the folder lists it.
    pub(super) path: String,
    pub(super) listed: Listed,
    /// The length it must have: from a segment's name, or an archive's cover.
    pub(super) len: u64,
    /// `None` for a segment; an archive's cover.
    pub(super) cover: Option<Cover>,
    pub(super) ranges: Vec<Range>,
}

/// A request in `wanted/`.
pub(super) struct Request {
    pub(super) path: String,
    pub(super) range: Range,
    pub(super) attempt: u32,
    /// Whether this device should answer it now: at once for the events'
    /// writer, after `DOWNLOAD_PATIENCE` rounds for any other device holding
    /// them, time enough for the writer's answer to arrive.
    pub(super) due: bool,
}

/// What a round found in the folder.
pub(super) struct Survey {
    pub(super) found: Vec<Found>,
    /// Whether a cover couldn't be read yet, and hasn't run out of patience.
    /// Until it is read, its archive may hold any events.
    pub(super) cover_pending: bool,
    /// Other devices' requests.
    pub(super) requests: Vec<Request>,
    /// This device's own requests.
    pub(super) own: Vec<Request>,
    /// The archives whose covers are listed, readable or not.
    pub(super) covers: HashSet<uuid::Uuid>,
}

/// What reading a cover gave.
#[derive(Clone)]
pub(super) enum CoverState {
    Read(Cover),
    /// Not this format's: a newer Kata wrote it. Its archive is passed over.
    Newer,
    /// Cut short, damaged, or not the archive's.
    Damaged,
}

/// What fetching a file gave.
pub(super) enum Fetched {
    Bytes(Vec<u8>),
    /// Not downloaded yet, or not readable for a moment: asked for.
    Waiting,
    /// Removed since it was listed.
    Gone,
    /// Too big, not a file, or not allowed.
    Unusable,
}

impl<F: Folder> FolderTransport<F> {
    /// Every segment, every archive whose cover can be read, and every
    /// request. Files not downloaded yet are asked for.
    pub(super) fn survey(&mut self, me: DeviceId, report: &mut SyncReport, round: &mut Strikes) -> Survey {
        let mut found = self.segments(report);
        let (cover_pending, covers) = self.archives(&mut found, report, round);
        let (requests, own) = self.requests(me, report, round);
        Survey { found, cover_pending, requests, own, covers }
    }

    /// A folder's entries. One that can't be listed (not a folder, or no
    /// access) is skipped, so one bad entry never stops a round.
    fn list(&self, dir: &str, report: &mut SyncReport) -> Vec<Listed> {
        self.folder.list(dir).unwrap_or_else(|_| {
            report.skipped += 1;
            Vec::new()
        })
    }

    fn segments(&self, report: &mut SyncReport) -> Vec<Found> {
        let mut found = Vec::new();
        for dir in self.list("log", report) {
            if format::parse_writer(&dir.name).is_none() {
                continue;
            }
            for file in self.list(&format!("log/{}", dir.name), report) {
                if let Some((range, len)) = format::parse_segment_name(&dir.name, &file.name) {
                    let path = format!("log/{}/{}", dir.name, file.name);
                    found.push(Found { path, listed: file, len, cover: None, ranges: vec![range] });
                }
            }
        }
        found
    }

    /// Add each archive whose cover can be read to `found`. Return whether a
    /// cover that can't be read yet holds back publishing, and the archives
    /// whose covers are listed.
    fn archives(
        &mut self,
        found: &mut Vec<Found>,
        report: &mut SyncReport,
        round: &mut Strikes,
    ) -> (bool, HashSet<uuid::Uuid>) {
        let mut pairs: BTreeMap<uuid::Uuid, (Option<Listed>, Option<Listed>)> = BTreeMap::new();
        for file in self.list("archive", report) {
            if let Some((id, is_cover)) = format::parse_archive_name(&file.name) {
                let entry = pairs.entry(id).or_default();
                if is_cover { entry.1 = Some(file) } else { entry.0 = Some(file) }
            }
        }
        let covers = pairs.iter().filter(|(_, pair)| pair.1.is_some()).map(|(&id, _)| id).collect();
        let mut pending = false;
        for (id, pair) in pairs {
            // An archive counts only with its cover, which is written after it.
            let (Some(archive), Some(listed)) = pair else { continue };
            let path = format::cover_path(id);
            let state = match self.memory.covers.get(&path) {
                Some((len, state)) if *len == listed.len && listed.ready => Some(state.clone()),
                _ => self.read_cover(id, &path, &listed, report),
            };
            match state {
                Some(CoverState::Read(cover)) => {
                    let ranges = cover.ranges.clone();
                    let path = format::archive_path(id);
                    found.push(Found { path, listed: archive, len: cover.len, cover: Some(cover), ranges });
                }
                Some(CoverState::Newer) => report.skipped += 1,
                // Perhaps still arriving: waited on, then passed over.
                Some(CoverState::Damaged) => {
                    if round.strike(&self.memory.strikes, &path) < PATIENCE {
                        pending = true;
                        report.waiting += 1;
                    } else {
                        report.skipped += 1;
                    }
                }
                None => {
                    pending |= round.strike(&self.memory.strikes, &downloading(&path)) < DOWNLOAD_PATIENCE;
                }
            }
        }
        (pending, covers)
    }

    /// Read and decode a cover, keeping what it gave for later rounds.
    /// `None` while it is downloading or gone.
    fn read_cover(
        &mut self,
        id: uuid::Uuid,
        path: &str,
        listed: &Listed,
        report: &mut SyncReport,
    ) -> Option<CoverState> {
        let bytes = match self.fetch(path, listed, report) {
            Fetched::Bytes(bytes) => bytes,
            Fetched::Waiting | Fetched::Gone => return None,
            Fetched::Unusable => return Some(CoverState::Damaged),
        };
        let state = match format::decode_cover(&bytes) {
            Ok(cover) if cover.id == id => CoverState::Read(cover),
            Err(FormatError::Newer(_)) => CoverState::Newer,
            _ => CoverState::Damaged,
        };
        self.memory.covers.insert(path.to_owned(), (bytes.len() as u64, state.clone()));
        Some(state)
    }

    /// Other devices' requests and this device's own. Every round another
    /// device's request is listed counts towards answering it.
    fn requests(
        &self,
        me: DeviceId,
        report: &mut SyncReport,
        round: &mut Strikes,
    ) -> (Vec<Request>, Vec<Request>) {
        let (mut theirs, mut own) = (Vec::new(), Vec::new());
        for dir in self.list("wanted", report) {
            let Some(requester) = format::parse_writer(&dir.name) else { continue };
            for file in self.list(&format!("wanted/{}", dir.name), report) {
                let Some((range, attempt)) = format::parse_wanted_name(&file.name) else { continue };
                let path = format!("wanted/{}/{}", dir.name, file.name);
                if requester == me {
                    own.push(Request { path, range, attempt, due: false });
                    continue;
                }
                // The writer answers at once; others wait, in case it does.
                let due =
                    range.writer == me || round.strike(&self.memory.strikes, &path) >= DOWNLOAD_PATIENCE;
                theirs.push(Request { path, range, attempt, due });
            }
        }
        (theirs, own)
    }

    /// A file's bytes, if it can be read now. A placeholder is asked for and
    /// counted as waiting; the caller counts a file it can't use.
    pub(super) fn fetch(&self, path: &str, listed: &Listed, report: &mut SyncReport) -> Fetched {
        if listed.len > MAX_FILE {
            return Fetched::Unusable;
        }
        if !listed.ready {
            if self.folder.request(path).is_ok() {
                report.waiting += 1;
                return Fetched::Waiting;
            }
            return Fetched::Unusable;
        }
        match self.folder.read(path, MAX_FILE) {
            Ok(bytes) => Fetched::Bytes(bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => Fetched::Gone,
            Err(e) if is_passing(&e) => {
                report.waiting += 1;
                Fetched::Waiting
            }
            // Too big, not a file, no access: this file only.
            Err(_) => Fetched::Unusable,
        }
    }
}
