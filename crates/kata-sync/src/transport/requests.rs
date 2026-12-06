// SPDX-License-Identifier: AGPL-3.0-or-later
//! Asking for events no usable file holds, and answering such requests.
//!
//! Only a device that lacks a file's events finds out it can't use the
//! file: its own copy may be damaged while every other copy is fine. So it
//! asks, with a file in `wanted/<its id>/` naming the events and the time it
//! asked, and a device holding them publishes them again as a new archive,
//! for that device alone. The writer answers at once; other devices wait,
//! so one request costs one archive unless the writer is away. An answer's
//! id comes from the request and the events it holds, not from who answers,
//! so a request seen again, after a restart or by another holder, is never
//! answered twice. A request for many events is answered a part at a time,
//! one part a round, the parts fixed by the events' numbers.
//! The asking device removes its request once events for it arrive, or once
//! no file claims its events (when every file could be listed and read); if
//! none arrive, it asks again under a new attempt, waiting twice as long
//! each time. Every wait is measured from the time in the request's name,
//! so it lasts across restarts.

use std::cmp::Reverse;

use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::ops::ControlFlow;

use kata_core::ids::DeviceId;
use kata_core::store::{Library, StoredEvent};
use kata_core::version_vector::VersionVector;
use uuid::Uuid;

use super::coverage::Coverage;
use super::survey::{Request, Survey};
use super::{Already, FolderTransport, Runs, SyncError, SyncReport, failed};
use crate::folder::Folder;
use crate::format::{self, MAX_ATTEMPT, Range, Wanted};

const MINUTE_MS: i64 = 60_000;

/// How long other devices give a request's writer to answer before they
/// answer it themselves: time for the request to reach the writer, its
/// answer to reach the asker, and the asker's removal of the request to
/// reach everyone else.
const WRITER_FIRST_MS: i64 = 20 * MINUTE_MS;

/// How long a request stands unanswered before its first new attempt; each
/// attempt after waits twice as long. Long enough for an answer to be
/// written, to arrive, and to finish downloading.
const ASK_AGAIN_MS: i64 = 2 * WRITER_FIRST_MS;

/// The most answers written in one round, so many requests at once (junk,
/// say) cost a little each round rather than much at once.
const MAX_ANSWERS: usize = 4;

/// The most requests a round writes, new or asked again. A damaged archive
/// may claim the events of thousands of writers, one request each; the rest
/// are asked in the rounds after, so no one file makes a round write without
/// end. A request not asked again this round stays due for the next.
const MAX_NEW_REQUESTS: usize = 64;

/// The most answers waiting on a download in one round. Each still loads
/// and encodes its part, so they are capped too.
const MAX_WAITING: usize = 2 * MAX_ANSWERS;

/// The most events read for one answer, and the events read in a round
/// after which no other request is taken up, so a round's answers cost
/// little in time however many requests stand; they are held a run at a
/// time. A request for more is answered a part at a time, each part the
/// events numbered from one multiple of this to the next.
const MAX_LOADED: usize = 10_000;
const PART: u64 = MAX_LOADED as u64;

/// How long a request stands, at least, before a device takes its asker
/// for gone (an app opened again asks under a new id) and removes it.
const GONE_MS: i64 = 30 * 24 * 60 * MINUTE_MS;

// The longest wait before asking again must fit the clock's numbers.
const _: () = assert!(ASK_AGAIN_MS <= i64::MAX >> MAX_ATTEMPT);

impl<F: Folder> FolderTransport<F> {
    /// Remove this device's requests that something arrived for, or whose
    /// events no file claims any more; ask again for any left unanswered too
    /// long; and ask for each wanted range not already asked for. Count the
    /// requests left standing.
    pub(super) fn ask(
        &self,
        me: DeviceId,
        known: &VersionVector,
        wants: &[Range],
        survey: &Survey,
        coverage: &Coverage,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        // Names hold no time before 1970, as the system clock gives none.
        let now = self.wall.now_ms().max(0);
        // Newest first among a request's names, so only the newest is acted
        // on and the older ones (left by a failed removal) are removed.
        let mut own: Vec<_> = survey.own.iter().collect();
        own.sort_unstable_by_key(|r| {
            let Wanted { range, attempt, asked } = r.wanted;
            (range.writer, range.first, Reverse((attempt, asked)))
        });
        // Each standing request by writer and first event: its last event
        // and attempt.
        let mut asked: HashMap<(DeviceId, u64), (u64, u32)> = HashMap::new();
        let mut made = 0;
        for request in own {
            let Wanted { range, attempt, asked: at } = request.wanted;
            let older = asked.contains_key(&(range.writer, range.first));
            let arrived = known.get(range.writer) >= range.first;
            let unclaimed = survey.whole && !coverage.claims_any(&range);
            if older || arrived || unclaimed {
                if let Err(e) = self.folder.remove(&request.path) {
                    failed(e, report)?;
                }
                continue;
            }
            asked.insert((range.writer, range.first), (range.last, attempt));
            report.asking += 1;
            if attempt < MAX_ATTEMPT && waited(at, now, ASK_AGAIN_MS << attempt) && made < MAX_NEW_REQUESTS {
                made += 1;
                let path = format::wanted_path(me, &Wanted { range, attempt: attempt + 1, asked: now });
                if self.create_request(&path, report)? {
                    // Only once the new one stands, so a request always does.
                    if let Err(e) = self.folder.remove(&request.path) {
                        failed(e, report)?;
                    }
                }
            }
        }
        for range in longest_from_each_first(wants, known) {
            // A request already standing from the same event stands for
            // this one if it reaches as far. One that falls short is asked
            // again for the whole, at its attempt, so the events past its
            // end are asked for too: a holder of only those can't answer
            // it. The shorter one is then older, and removed.
            let attempt = match asked.get(&(range.writer, range.first)) {
                Some(&(last, _)) if last >= range.last => continue,
                Some(&(_, attempt)) => attempt,
                None => 0,
            };
            if made == MAX_NEW_REQUESTS {
                break;
            }
            made += 1;
            let path = format::wanted_path(me, &Wanted { range, attempt, asked: now });
            let new = !asked.contains_key(&(range.writer, range.first));
            if self.create_request(&path, report)? && new {
                report.asking += 1;
            }
            asked.insert((range.writer, range.first), (range.last, attempt));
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
    /// for that this device holds, a few archives and a few thousand events
    /// a round. A request is answered once all its answer's archives stand
    /// in the folder, each with its cover; one that loses either is answered
    /// again.
    pub(super) fn answer(
        &mut self,
        library: &Library,
        survey: &Survey,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let me = library.device();
        let now = self.wall.now_ms();
        let mut loaded = 0;
        let listed: HashSet<&str> = survey.requests.iter().map(|r| r.path.as_str()).collect();
        self.memory.answered.retain(|path, _| listed.contains(path.as_str()));
        self.memory.parts.retain(|path, _| listed.contains(path.as_str()));
        self.memory.stuck.retain(|path, _| listed.contains(path.as_str()));
        self.memory.held_up.retain(|path| listed.contains(path.as_str()));
        let (mut written, mut waiting) = (0, 0);
        // Newest first, so a new request never waits behind old ones a
        // device opened again must check again; those held up by a download
        // or a failed write after the rest.
        let mut requests: Vec<_> = survey.requests.iter().collect();
        requests.sort_by_key(|r| (self.memory.held_up.contains(&r.path), Reverse(r.wanted.asked)));
        for request in requests {
            let Wanted { range, attempt, asked } = request.wanted;
            // The writer answers at once; others wait, in case it does.
            let mine = range.writer == me || self.study_writer == Some(range.writer);
            let due = mine || waited(asked, now, WRITER_FIRST_MS);
            let stands = |ids: &Vec<Uuid>| ids.iter().all(|id| survey.standing.contains(id));
            if !due || self.memory.answered.get(&request.path).is_some_and(stands) {
                continue;
            }
            // Stuck until one of the part's names leaves the folder.
            if let Some(&first) = self.memory.stuck.get(&request.path) {
                if self.free_name(first).is_none() {
                    continue;
                }
                self.memory.stuck.remove(&request.path);
            }
            if written >= MAX_ANSWERS || waiting >= MAX_WAITING || loaded >= MAX_LOADED {
                break;
            }
            // Carry on from the part an earlier round reached.
            let (from, mut ids) =
                self.memory.parts.remove(&request.path).unwrap_or((range.first, Vec::new()));
            // As stored: events are sent on without decoding them, and each
            // run is written as soon as it closes, so a part is never held
            // whole.
            let last = range.last.min(part_end(from));
            let (mut part, mut done, mut progressed, mut load) = (Vec::new(), true, false, 0);
            let mut answer = |run: Vec<StoredEvent>| -> Result<ControlFlow<()>, SyncError> {
                let run = (run_range(&run), run);
                let first =
                    format::answer_id(request.requester, &run.0, answer_attempt(&range, attempt, &run.0));
                // An answer standing under either name is the answer.
                let standing =
                    [first, format::second_id(first)].into_iter().find(|id| survey.standing.contains(id));
                let Some(id) = standing.or_else(|| self.free_name(first)) else {
                    // Every name for this part is taken: nothing more can
                    // be sent for this request.
                    self.memory.stuck.insert(request.path.clone(), first);
                    done = false;
                    return Ok(ControlFlow::Break(()));
                };
                part.push(id);
                if survey.standing.contains(&id) {
                    return Ok(ControlFlow::Continue(()));
                }
                if written >= MAX_ANSWERS {
                    done = false;
                    return Ok(ControlFlow::Break(()));
                }
                match self.publish_archive(id, &run.1, report)? {
                    Published::Stands => {
                        written += 1;
                        progressed = true;
                    }
                    // Only asked for: no write spent.
                    Published::Waiting => {
                        waiting += 1;
                        self.memory.held_up.insert(request.path.clone());
                        done = false;
                        return Ok(ControlFlow::Break(()));
                    }
                    Published::Not => {
                        written += 1;
                        self.memory.held_up.insert(request.path.clone());
                        done = false;
                    }
                }
                Ok(ControlFlow::Continue(()))
            };
            let mut runs = Runs::default();
            let read = library.each_stored_between(range.writer, from, last, |event| {
                load += 1;
                runs.push(event).map_or(Ok(ControlFlow::Continue(())), &mut answer)
            })?;
            if read.is_continue()
                && let Some(run) = runs.finish()
            {
                // The last run: nothing follows for a break to stop.
                let _ = answer(run)?;
            }
            loaded += load;
            if !done {
                // A part that went nowhere doesn't keep other requests from
                // being taken up.
                if !progressed {
                    loaded -= load;
                }
                self.memory.parts.insert(request.path.clone(), (from, ids));
                continue;
            }
            self.memory.held_up.remove(&request.path);
            ids.extend(part);
            if last < range.last {
                self.memory.parts.insert(request.path.clone(), (last + 1, ids));
            } else if !ids.is_empty() {
                self.memory.answered.insert(request.path.clone(), ids);
            }
            // Nothing held: it may be later, so the request is taken up again.
        }
        Ok(())
    }

    /// Write one run of events as archive `id` and its cover. An archive
    /// already there under `id` (a write that stopped before its cover) is
    /// kept, and its cover written, if it holds what this one would; one
    /// that doesn't, or doesn't download, gets no cover, and the run is
    /// written under a second name next time.
    pub(super) fn publish_archive(
        &mut self,
        id: Uuid,
        run: &[StoredEvent],
        report: &mut SyncReport,
    ) -> Result<Published, SyncError> {
        if run.is_empty() {
            return Ok(Published::Stands);
        }
        let (archive, cover) = format::encode_archive_stored(id, vec![run_range(run)], run);
        if archive.len() as u64 > format::MAX_FILE {
            // One event too big for any file; it can't sync.
            report.skipped += 1;
            return Ok(Published::Not);
        }
        let path = format::archive_path(id);
        match self.folder.create(&path, &archive) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                // Another release's encoding, or damage, would leave a cover
                // claiming a length the archive hasn't.
                // One cut short may still be arriving.
                let read = self.folder.read(&path, format::MAX_FILE).and_then(|bytes| {
                    if bytes.len() < archive.len() && archive.starts_with(&bytes) {
                        Err(io::Error::new(ErrorKind::WouldBlock, "still arriving"))
                    } else {
                        Ok(bytes == archive)
                    }
                });
                match self.judge(id, &path, read, report) {
                    Already::Same => {}
                    Already::Waiting => return Ok(Published::Waiting),
                    Already::Foreign => return Ok(Published::Not),
                }
            }
            Err(e) => return failed(e, report).map(|()| Published::Not),
        }
        // The events are published once the cover is written, and only then:
        // an answer met again, or finished after a failure, counts once.
        match self.folder.create(&format::cover_path(id), &format::encode_cover(&cover)) {
            Ok(()) => report.published += run.len() as u64,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return failed(e, report).map(|()| Published::Not),
        }
        self.memory.covered.insert(path);
        Ok(Published::Stands)
    }
}

/// What publishing an archive came to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Published {
    /// The archive and its cover stand.
    Stands,
    /// Another archive under its name is still downloading: asked for.
    Waiting,
    /// Not written: failed, too big, or its name taken by another archive.
    Not,
}

/// Whether a request looks abandoned by its name: it stands far longer
/// than its asker would wait before asking again, by a clock now at `now`,
/// or is dated as far ahead. Either clock may be wrong, so it's removed
/// only once this device has also watched it stand a while (`tidy`).
pub(super) fn is_gone(wanted: &Wanted, now: i64) -> bool {
    let wait = (ASK_AGAIN_MS << wanted.attempt).saturating_mul(2).max(GONE_MS);
    now.saturating_sub(wanted.asked) > wait || wanted.asked.saturating_sub(now) > wait
}

/// How many of this device's requests still stand unanswered, each counted
/// once however many names it stands under.
pub(super) fn standing(own: &[Request], known: &VersionVector) -> u32 {
    let unanswered = own.iter().map(|r| r.wanted.range).filter(|r| known.get(r.writer) < r.first);
    let count = unanswered.map(|r| (r.writer, r.first)).collect::<HashSet<_>>().len();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Whether `wait` has passed since `at`, by a clock now at `now`. A time
/// further ahead than `wait` (a clock set wrong, or one that has since gone
/// back) counts as passed, so no wait lasts more than twice `wait`.
fn waited(at: i64, now: i64, wait: i64) -> bool {
    now >= at.saturating_add(wait) || at > now.saturating_add(wait)
}

/// The ranges `wants` asks for past what `known` holds, one for each
/// writer and first event, reaching as far as any of them does, in the
/// order first wanted.
fn longest_from_each_first(wants: &[Range], known: &VersionVector) -> Vec<Range> {
    let mut longest: Vec<Range> = Vec::new();
    let mut at: HashMap<(DeviceId, u64), usize> = HashMap::new();
    for want in wants {
        let range = Range { first: want.first.max(known.get(want.writer) + 1), ..*want };
        if range.first > range.last {
            continue;
        }
        if let Some(&i) = at.get(&(range.writer, range.first)) {
            longest[i].last = longest[i].last.max(range.last);
        } else {
            at.insert((range.writer, range.first), longest.len());
            longest.push(range);
        }
    }
    longest
}

/// The last event of the part holding event `from`.
fn part_end(from: u64) -> u64 {
    (from.saturating_sub(1) / PART).saturating_add(1).saturating_mul(PART)
}

/// The attempt an answer's run is named with. Only a run starting at the
/// first event asked for completes the request, so only it differs between
/// attempts, and not on the first: a part sent before its asker asks for
/// it again is the same answer as the one it would ask for.
fn answer_attempt(asked: &Range, attempt: u32, run: &Range) -> Option<u32> {
    (run.first == asked.first && attempt > 0).then_some(attempt)
}

/// The events a run of one writer's consecutive events holds.
fn run_range(run: &[StoredEvent]) -> Range {
    let (first, last) = (&run[0], &run[run.len() - 1]);
    Range { writer: first.id().device, first: first.id().seq, last: last.id().seq }
}
