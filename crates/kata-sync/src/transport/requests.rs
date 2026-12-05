//! Asking for events no usable file holds, and answering such requests.
//!
//! Only a device that lacks a file's events finds out it can't use the
//! file: its own copy may be damaged while every other copy is fine. So it
//! asks, with a file in `wanted/<its id>/` naming the events, and a device
//! holding them publishes them again as a new archive. The writer answers
//! at once; other devices wait, so one request costs one archive unless the
//! writer is away. An answer's id comes from the request and the answerer,
//! so a request seen again is never answered twice. The asking device
//! removes its request once events for it arrive; if none arrive, it asks
//! again under a new attempt, waiting twice as long each time.

use std::collections::HashSet;
use std::io::ErrorKind;

use kata_core::event::Event;
use kata_core::ids::DeviceId;
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use uuid::Uuid;

use super::survey::{Request, Survey};
use super::{DOWNLOAD_PATIENCE, FolderTransport, Runs, Strikes, SyncError, SyncReport, failed};
use crate::folder::Folder;
use crate::format::{self, MAX_ATTEMPT, Range};

/// Rounds a request stands unanswered before its first new attempt; each
/// attempt after waits twice as long. Long enough for an answer to be
/// written, to arrive, and to finish downloading.
const ASK_AGAIN: u32 = 2 * DOWNLOAD_PATIENCE;

/// The most answers written in one round, so many requests at once (junk,
/// say) cost a little each round rather than much at once.
const MAX_ANSWERS: usize = 4;

impl<F: Folder> FolderTransport<F> {
    /// Remove this device's requests that something arrived for, ask again
    /// for any left unanswered too long, and ask for each wanted range not
    /// already asked for. Count the requests left standing.
    pub(super) fn ask(
        &self,
        me: DeviceId,
        known: &VersionVector,
        wants: &[Range],
        own: &[Request],
        report: &mut SyncReport,
        round: &mut Strikes,
    ) -> Result<(), SyncError> {
        let mut asked = HashSet::new();
        for request in own {
            let Range { writer, first, .. } = request.range;
            if known.get(writer) >= first {
                if let Err(e) = self.folder.remove(&request.path) {
                    failed(e, report)?;
                }
                continue;
            }
            asked.insert((writer, first));
            report.asking += 1;
            let stood = round.strike(&self.memory.strikes, &request.path);
            let attempt = request.attempt;
            if attempt < MAX_ATTEMPT && stood >= ASK_AGAIN.saturating_mul(1 << attempt.min(16)) {
                let path = format::wanted_path(me, &request.range, attempt + 1);
                if self.create_request(&path, report)? {
                    // Only once the new one stands, so a request always does.
                    if let Err(e) = self.folder.remove(&request.path) {
                        failed(e, report)?;
                    }
                }
            }
        }
        for want in wants {
            let first = want.first.max(known.get(want.writer) + 1);
            if first > want.last || !asked.insert((want.writer, first)) {
                continue;
            }
            let path = format::wanted_path(me, &Range { first, ..*want }, 0);
            if self.create_request(&path, report)? {
                report.asking += 1;
            }
        }
        Ok(())
    }

    /// Create a request file. `true` if it stands, new or not.
    fn create_request(&self, path: &str, report: &mut SyncReport) -> Result<bool, SyncError> {
        match self.folder.create(path, &format::encode_wanted()) {
            // An answer may now come.
            Ok(()) => {
                report.waiting += 1;
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(true),
            Err(e) => failed(e, report).map(|()| false),
        }
    }

    /// Publish again, as new archives, the events each due request asks
    /// for that this device holds, a few answers a round. A request is
    /// answered once its answer stands in the folder, whoever wrote it.
    pub(super) fn answer(
        &mut self,
        library: &Library,
        survey: &Survey,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let me = library.device();
        let mut written = 0;
        for request in &survey.requests {
            if !request.due || self.memory.answered.contains(&request.path) {
                continue;
            }
            if written >= MAX_ANSWERS {
                break;
            }
            let Range { writer, first, last } = request.range;
            // Every other writer as held, so only this writer's events come,
            // all of those held from `first`, past any gap.
            let mut seen = library.version_vector()?;
            seen.set(writer, first - 1);
            let mut runs = Runs::default();
            for event in library.events_since(&seen)? {
                if event.id.device == writer && event.id.seq <= last {
                    runs.push(event);
                }
            }
            let runs = runs.finish();
            if runs.is_empty() {
                // Nothing held yet; it may be later.
                continue;
            }
            let mut done = true;
            for run in runs {
                let id = format::answer_id(me, &run_range(&run), request.attempt);
                if survey.covers.contains(&id) {
                    continue;
                }
                done &= self.publish_archive(id, &run, report)?;
                written += 1;
            }
            if done {
                self.memory.answered.insert(request.path.clone());
            }
        }
        Ok(())
    }

    /// Write one run of events as archive `id` and its cover. An archive
    /// already there under `id` (a write that stopped before its cover) is
    /// kept, and its cover written. `true` once both stand.
    pub(super) fn publish_archive(
        &self,
        id: Uuid,
        run: &[Event],
        report: &mut SyncReport,
    ) -> Result<bool, SyncError> {
        if run.is_empty() {
            return Ok(true);
        }
        let (archive, cover) = format::encode_archive(id, vec![run_range(run)], run);
        if archive.len() as u64 > format::MAX_FILE {
            // One event too big for any file; it can't sync.
            report.skipped += 1;
            return Ok(false);
        }
        for (path, bytes) in
            [(format::archive_path(id), archive), (format::cover_path(id), format::encode_cover(&cover))]
        {
            match self.folder.create(&path, &bytes) {
                Err(e) if e.kind() != ErrorKind::AlreadyExists => return failed(e, report).map(|()| false),
                _ => {}
            }
        }
        report.published += run.len() as u64;
        Ok(true)
    }
}

/// The events a run of one writer's consecutive events holds.
fn run_range(run: &[Event]) -> Range {
    let (first, last) = (&run[0], &run[run.len() - 1]);
    Range { writer: first.id.device, first: first.id.seq, last: last.id.seq }
}
