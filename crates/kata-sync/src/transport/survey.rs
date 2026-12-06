// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a round finds in the folder: segments, archives with their covers,
//! and requests for events.

use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;

use kata_core::ids::DeviceId;

use super::{
    DOWNLOAD_PATIENCE, FolderTransport, PATIENCE, REREAD_ROUNDS, Strikes, SyncReport, downloading, is_passing,
};
use crate::folder::{Folder, Listed};
use crate::format::{self, Cover, FormatError, MAX_FILE, Range, Wanted};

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
    pub(super) requester: DeviceId,
    pub(super) wanted: Wanted,
}

/// What a round found in the folder.
pub(super) struct Survey {
    pub(super) found: Vec<Found>,
    /// Whether a cover couldn't be read yet, and hasn't run out of patience.
    /// Until it is read, its archive may hold any events.
    pub(super) cover_pending: bool,
    /// Whether every folder of segments and archives was listed and every
    /// cover read. Only then are events no file claims known to be in none.
    pub(super) whole: bool,
    /// Other devices' requests.
    pub(super) requests: Vec<Request>,
    /// This device's own requests.
    pub(super) own: Vec<Request>,
    /// The archives listed with their covers, readable or not.
    pub(super) standing: HashSet<uuid::Uuid>,
    /// Every archive id listed, by its archive, its cover or both, or by a
    /// name that differs only in case.
    pub(super) listed: HashSet<uuid::Uuid>,
    /// The paths of archives listed without their covers. A cover without
    /// its archive is left: it claims nothing, and its archive may only be
    /// listed late.
    pub(super) alone: Vec<String>,
    /// Request and writer folders listed empty.
    pub(super) empty: Vec<String>,
    /// Providers' conflict copies of segments and archives listed beside
    /// their originals. They never count as holding events.
    pub(super) copies: Vec<Copied>,
}

/// A provider's conflict copy and the original it copies, by path.
pub(super) struct Copied {
    pub(super) path: String,
    pub(super) original: String,
}

/// What reading a cover gave.
#[derive(Clone)]
pub(super) enum CoverState {
    Read(Cover),
    /// Not this format's: a newer Kata wrote it. Its archive is passed over.
    Newer,
    /// Cut short, damaged, or not the archive's, with the rounds left
    /// before it is read again.
    Damaged(u32),
}

/// What fetching a file gave.
pub(super) enum Fetched {
    Bytes(Vec<u8>),
    /// Not downloaded yet, or not readable for a moment: asked for.
    Waiting,
    /// Listed, but not found: removed since, or not there yet. Counted as
    /// waiting.
    Gone,
    /// Too big, not a file, or not allowed.
    Unusable,
}

impl<F: Folder> FolderTransport<F> {
    /// Every segment, every archive whose cover can be read, and every
    /// request. Files not downloaded yet are asked for.
    pub(super) fn survey(&mut self, me: DeviceId, report: &mut SyncReport, round: &mut Strikes) -> Survey {
        let mut whole = true;
        let mut empty = Vec::new();
        let mut copies = Vec::new();
        let mut found = self.segments(report, &mut whole, &mut empty, &mut copies);
        let (cover_pending, standing, alone, listed) =
            self.archives(&mut found, report, round, &mut whole, &mut copies);
        let (requests, own) = self.requests(me, report, &mut empty);
        Survey { found, cover_pending, whole, requests, own, standing, listed, alone, empty, copies }
    }

    /// A folder's entries. One that can't be listed (not a folder, or no
    /// access) is skipped, so one bad entry never stops a round, and the
    /// survey isn't `whole`.
    fn list(&self, dir: &str, report: &mut SyncReport, whole: &mut bool) -> Vec<Listed> {
        self.folder.list(dir).unwrap_or_else(|_| {
            report.skipped += 1;
            *whole = false;
            Vec::new()
        })
    }

    /// Every segment, adding the writer folders listed empty (compaction
    /// empties them, and every session writes under a new writer) to
    /// `empty`.
    fn segments(
        &self,
        report: &mut SyncReport,
        whole: &mut bool,
        empty: &mut Vec<String>,
        copies: &mut Vec<Copied>,
    ) -> Vec<Found> {
        let mut found = Vec::new();
        for dir in self.list("log", report, whole) {
            if format::parse_writer(&dir.name).is_none() {
                continue;
            }
            let folder = format!("log/{}", dir.name);
            let Ok(files) = self.folder.list(&folder) else {
                report.skipped += 1;
                *whole = false;
                continue;
            };
            if files.is_empty() {
                empty.push(folder);
                continue;
            }
            let names: HashSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
            let original_of = |name: &str| {
                format::copied_from(name).filter(|original| {
                    names.contains(original.as_str())
                        && format::parse_segment_name(&dir.name, original).is_some()
                })
            };
            for file in &files {
                if let Some((range, len)) = format::parse_segment_name(&dir.name, &file.name) {
                    let path = format!("log/{}/{}", dir.name, file.name);
                    found.push(Found { path, listed: file.clone(), len, cover: None, ranges: vec![range] });
                } else if let Some(original) = original_of(&file.name) {
                    copies.push(Copied {
                        path: format!("log/{}/{}", dir.name, file.name),
                        original: format!("log/{}/{original}", dir.name),
                    });
                }
            }
        }
        found
    }

    /// Add each archive whose cover can be read to `found`. Return whether a
    /// cover that can't be read yet holds back publishing, the archives
    /// listed with their covers, the paths of archives listed alone, and every
    /// archive id listed.
    fn archives(
        &mut self,
        found: &mut Vec<Found>,
        report: &mut SyncReport,
        round: &mut Strikes,
        whole: &mut bool,
        copies: &mut Vec<Copied>,
    ) -> (bool, HashSet<uuid::Uuid>, Vec<String>, HashSet<uuid::Uuid>) {
        let mut pairs: BTreeMap<uuid::Uuid, (Option<Listed>, Option<Listed>)> = BTreeMap::new();
        // Ids under names that differ only in case, which hold a name on a
        // file system that ignores case, though they aren't Kata's.
        let mut look_alikes = HashSet::new();
        let files = self.list("archive", report, whole);
        let names: HashSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
        for file in &files {
            if format::parse_archive_name(&file.name).is_some() {
                continue;
            }
            let original = format::copied_from(&file.name)
                .filter(|o| names.contains(o.as_str()) && format::parse_archive_name(o).is_some());
            if let Some(original) = original {
                copies.push(Copied {
                    path: format!("archive/{}", file.name),
                    original: format!("archive/{original}"),
                });
            }
        }
        for file in files {
            if let Some((id, is_cover)) = format::parse_archive_name(&file.name) {
                let entry = pairs.entry(id).or_default();
                if is_cover { entry.1 = Some(file) } else { entry.0 = Some(file) }
            } else if let Some((id, _)) = format::parse_archive_name(&file.name.to_ascii_lowercase()) {
                look_alikes.insert(id);
            }
        }
        let standing = pairs
            .iter()
            .filter(|(_, pair)| pair.0.is_some() && pair.1.is_some())
            .map(|(&id, _)| id)
            .collect();
        let alone = pairs
            .iter()
            .filter(|(_, pair)| matches!(pair, (Some(_), None)))
            .map(|(&id, _)| format::archive_path(id))
            .collect();
        let listed = pairs.keys().copied().chain(look_alikes).collect();
        let mut pending = false;
        for (id, pair) in pairs {
            // An archive counts only with its cover, which is written after it.
            let (Some(archive), Some(listed)) = pair else { continue };
            let path = format::cover_path(id);
            // A damaged cover is read again now and then: a provider may
            // repair it.
            if let Some((_, CoverState::Damaged(left))) = self.memory.covers.get_mut(&path) {
                *left -= 1;
                if *left == 0 {
                    self.memory.covers.remove(&path);
                }
            }
            // A cover never changes under its name, so one read stays read
            // once evicted, listed with no length.
            let state = match self.memory.covers.get(&path) {
                Some((len, state)) if *len == listed.len && listed.ready => Some(state.clone()),
                Some((_, state @ (CoverState::Read(_) | CoverState::Newer))) if !listed.ready => {
                    Some(state.clone())
                }
                _ => self.read_cover(id, &path, &listed),
            };
            // A newer Kata's archive is passed over at once, so it can't be
            // waited on.
            *whole &= matches!(state, Some(CoverState::Read(_) | CoverState::Newer));
            match state {
                Some(CoverState::Read(cover)) => {
                    let ranges = cover.ranges.clone();
                    let path = format::archive_path(id);
                    found.push(Found { path, listed: archive, len: cover.len, cover: Some(cover), ranges });
                }
                Some(CoverState::Newer) => report.skipped += 1,
                // Perhaps still arriving: waited on, then passed over.
                Some(CoverState::Damaged(_)) => {
                    if round.strike(&self.memory.strikes, &path) < PATIENCE {
                        pending = true;
                        report.waiting += 1;
                    } else {
                        report.skipped += 1;
                    }
                }
                // Downloading: waited on, then passed over.
                None => {
                    if round.strike(&self.memory.strikes, &downloading(&path)) < DOWNLOAD_PATIENCE {
                        pending = true;
                        report.waiting += 1;
                    } else {
                        report.skipped += 1;
                    }
                }
            }
        }
        (pending, standing, alone, listed)
    }

    /// Read and decode a cover, keeping what it gave for later rounds.
    /// `None` while it is downloading or gone.
    fn read_cover(&mut self, id: uuid::Uuid, path: &str, listed: &Listed) -> Option<CoverState> {
        let bytes = match self.fetch(path, listed) {
            Fetched::Bytes(bytes) => bytes,
            Fetched::Waiting | Fetched::Gone => return None,
            Fetched::Unusable => return Some(CoverState::Damaged(REREAD_ROUNDS)),
        };
        let state = match format::decode_cover(&bytes) {
            Ok(cover) if cover.id == id => CoverState::Read(cover),
            Err(FormatError::Newer(_)) => CoverState::Newer,
            _ => CoverState::Damaged(REREAD_ROUNDS),
        };
        self.memory.covers.insert(path.to_owned(), (bytes.len() as u64, state.clone()));
        Some(state)
    }

    /// Other devices' requests and this device's own, adding the request
    /// folders listed empty to `empty`.
    fn requests(
        &self,
        me: DeviceId,
        report: &mut SyncReport,
        empty: &mut Vec<String>,
    ) -> (Vec<Request>, Vec<Request>) {
        let (mut theirs, mut own) = (Vec::new(), Vec::new());
        for dir in self.list("wanted", report, &mut true) {
            let Some(requester) = format::parse_writer(&dir.name) else { continue };
            let folder = format!("wanted/{}", dir.name);
            let Ok(files) = self.folder.list(&folder) else {
                report.skipped += 1;
                continue;
            };
            if files.is_empty() {
                empty.push(folder);
                continue;
            }
            for file in files {
                let Some(wanted) = format::parse_wanted_name(&file.name) else { continue };
                let path = format!("{folder}/{}", file.name);
                let request = Request { path, requester, wanted };
                if requester == me { own.push(request) } else { theirs.push(request) }
            }
        }
        (theirs, own)
    }

    /// A file's bytes, if it can be read now. A placeholder is asked for.
    /// The caller counts a file it can't read now as waiting or skipped, by
    /// how long it has waited.
    pub(super) fn fetch(&self, path: &str, listed: &Listed) -> Fetched {
        if listed.len > MAX_FILE {
            return Fetched::Unusable;
        }
        if !listed.ready {
            if self.folder.request(path).is_ok() {
                return Fetched::Waiting;
            }
            return Fetched::Unusable;
        }
        match self.folder.read(path, MAX_FILE) {
            Ok(bytes) => Fetched::Bytes(bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => Fetched::Gone,
            Err(e) if is_passing(&e) => Fetched::Waiting,
            // Too big, not a file, no access: this file only.
            Err(_) => Fetched::Unusable,
        }
    }
}
