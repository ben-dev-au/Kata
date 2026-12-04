// SPDX-License-Identifier: AGPL-3.0-or-later
//! Asking for events no usable file holds, and answering such requests.
//!
//! Only a device that lacks a file's events finds out it can't use the
//! file: its own copy may be damaged while every other copy is fine. So it
//! asks, with a file in `wanted/<its id>/` naming the events, and a device
//! holding them publishes them again as a new archive. The writer answers
//! at once; other devices wait, so one request costs one archive unless the
//! writer is away. The asking device removes its request once events for
//! it arrive, and asks again from there if it still lacks some.

use std::collections::HashSet;
use std::io::ErrorKind;

use kata_core::event::Event;
use kata_core::ids::DeviceId;
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

use super::survey::Request;
use super::{FolderTransport, Runs, SyncError, SyncReport, failed};
use crate::folder::Folder;
use crate::format::{self, Range};

impl<F: Folder> FolderTransport<F> {
    /// Remove this device's requests that something arrived for, and ask
    /// for each wanted range not already asked for.
    pub(super) fn ask(
        &self,
        me: DeviceId,
        known: &VersionVector,
        wants: &[Range],
        own: &[Request],
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let mut asked = HashSet::new();
        for request in own {
            let Range { writer, first, .. } = request.range;
            if known.get(writer) >= first {
                if let Err(e) = self.folder.remove(&request.path) {
                    failed(e, report)?;
                }
            } else {
                asked.insert((writer, first));
            }
        }
        for want in wants {
            let first = want.first.max(known.get(want.writer) + 1);
            if first > want.last || !asked.insert((want.writer, first)) {
                continue;
            }
            let path = format::wanted_path(me, &Range { first, ..*want });
            match self.folder.create(&path, &format::encode_wanted()) {
                // An answer may now come.
                Ok(()) => report.waiting += 1,
                Err(e) if e.kind() != ErrorKind::AlreadyExists => failed(e, report)?,
                Err(_) => {}
            }
        }
        Ok(())
    }

    /// Publish again, as new archives, the events each due request asks
    /// for that this device holds. Each request is answered once a session.
    pub(super) fn answer(
        &mut self,
        library: &Library,
        requests: &[Request],
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let due: Vec<&Request> =
            requests.iter().filter(|r| r.due && !self.memory.answered.contains(&r.path)).collect();
        if due.is_empty() {
            return Ok(());
        }
        let held = library.version_vector()?;
        for request in due {
            let Range { writer, first, last } = request.range;
            if held.get(writer) < first {
                continue;
            }
            // Every other writer as held, so only this writer's events come.
            let mut seen = held.clone();
            seen.set(writer, first - 1);
            let mut runs = Runs::default();
            for event in library.events_since(&seen)? {
                if event.id.device == writer && event.id.seq <= last {
                    runs.push(event);
                }
            }
            for run in runs.finish() {
                self.publish_archive(&run, report)?;
            }
            self.memory.answered.insert(request.path.clone());
        }
        Ok(())
    }

    /// Write one run of events as a new archive and its cover.
    pub(super) fn publish_archive(&self, run: &[Event], report: &mut SyncReport) -> Result<(), SyncError> {
        let (Some(first), Some(last)) = (run.first(), run.last()) else { return Ok(()) };
        let range = Range { writer: first.id.device, first: first.id.seq, last: last.id.seq };
        let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], run);
        if archive.len() as u64 > format::MAX_FILE {
            // One event too big for any file; it can't sync.
            report.skipped += 1;
            return Ok(());
        }
        if let Err(e) = self.folder.create(&format::archive_path(cover.id), &archive) {
            return failed(e, report);
        }
        if let Err(e) = self.folder.create(&format::cover_path(cover.id), &format::encode_cover(&cover)) {
            return failed(e, report);
        }
        report.published += run.len() as u64;
        Ok(())
    }
}
