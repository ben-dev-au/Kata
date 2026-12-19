// SPDX-License-Identifier: AGPL-3.0-or-later
//! One sync round through a shared folder: check the format, see what the
//! folder holds, take in what the library lacks, publish what the folder
//! lacks, ask for events no usable file holds, answer other devices'
//! requests, keep the day's backup, and compact the folder.

mod compact;
mod coverage;
mod media;
pub mod media_use;
mod requests;
mod survey;

use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::ops::ControlFlow;
use std::sync::Arc;

use kata_core::CoreError;
use kata_core::clock::WallClock;
use kata_core::ids::DeviceId;
use kata_core::store::{Library, StoredEvent};
use kata_core::version_vector::VersionVector;

use crate::backup;
use crate::folder::{Folder, Listed};
use crate::format::{self, EventLines, FormatError, MAX_FILE, Range};
pub use compact::{COMPACT_SEGMENTS, MERGE_ARCHIVES, Thresholds};
use coverage::Coverage;
use survey::{CoverState, Fetched, Found, Survey};

/// About the most bytes of event lines applied in one transaction, so a big
/// archive never holds the library's write lock for long, and few events
/// are held decoded at once (a line of empty tags decodes to about 20
/// times its size).
const APPLY_BYTES: usize = 1024 * 1024;

/// Roughly the most bytes in one published segment, well under `MAX_FILE`.
const SEGMENT_BYTES: usize = 8 * 1024 * 1024;

/// Rounds in a row before giving up on waiting: for a needed file that is
/// cut short, damaged or refused (then its events are asked for); for a
/// cover that can't be read (then publishing goes ahead without it); and
/// for a damaged `format.json` (then it is reported).
const PATIENCE: u32 = 3;

/// Rounds a whole file or cover judged unusable is passed over unread
/// before it is read again: a provider may repair it under the same name
/// and length, and no other device may be left to answer for it.
const REREAD_ROUNDS: u32 = 20;

/// Rounds in a row a needed file or a cover may stay undownloaded (or
/// listed yet not found) before giving up on waiting. Big files take a
/// while.
pub const DOWNLOAD_PATIENCE: u32 = 20;

/// Rounds a needed file may stay listed as downloading before giving up on
/// waiting: far longer, since the provider is fetching it, but not for
/// ever, since a provider can show a download stuck. Giving up only asks
/// other devices for its events.
pub const DOWNLOADING_PATIENCE: u32 = 10 * DOWNLOAD_PATIENCE;

/// A way to keep a library in step with other devices.
pub trait Transport {
    /// Run one sync round.
    ///
    /// # Errors
    /// `NewerFormat` when a newer Kata wrote the folder (nothing changes);
    /// `Damaged` when `format.json` stays unreadable (files are still taken
    /// in, but nothing is written); `NotDownloaded` when `format.json`
    /// hasn't downloaded to this device for 20 rounds (nothing is written);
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
    /// Files needed but not downloaded or whole yet, writes that failed for a
    /// moment, and requests made this round. The app shows quiet progress.
    /// A write that keeps failing for a moment (a backup's too) is tried
    /// every round, with no limit: trying again is harmless.
    pub waiting: u32,
    /// Files needed but not usable (damaged, refused, or unreadable, or
    /// still not downloaded after waiting), and files that couldn't be
    /// written for good.
    pub skipped: u32,
    /// Part of the folder couldn't be listed or read, or a newer Kata wrote
    /// it, so it may hold events this library lacks.
    pub unread: bool,
    /// This device's requests for events no usable file holds, still
    /// unanswered. The app shows it is waiting for another device.
    pub asking: u32,
    /// Files removed by compaction.
    pub compacted: u32,
    /// Whether this round wrote today's full backup. A partial one, written
    /// by a round behind the folder, doesn't count.
    pub backed_up: bool,
    /// Whether this round wrote a partial backup for today instead.
    pub partial_backup: bool,
    /// A backup's date that says some device's clock looks wrong: a new
    /// backup dated more than 2 days ahead of this device's today (this
    /// clock is behind, or another is ahead). Reported when this device
    /// first sees such a backup, so once each; a device new to the folder is
    /// told of those still there. The app asks the person to check each
    /// device's date and time.
    pub clock_doubt: Option<backup::Day>,
}

/// Why a round stopped.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// A newer Kata wrote the folder, in this format version. Update to sync.
    #[error("the sync folder was written by a newer Kata (format {0}); update Kata to keep syncing")]
    NewerFormat(u32),
    /// A file sync can't do without stayed unreadable. Files were still
    /// taken in, as `report` says, but nothing was written.
    #[error("the sync folder's {file} is damaged; delete it and Kata will write it again")]
    Damaged { file: String, report: SyncReport },
    /// A file sync can't do without stayed not downloaded here, so nothing
    /// was written. Files were still taken in, as `report` says.
    #[error(
        "the sync folder's {file} hasn't downloaded to this device; download it (in Finder, Download Now) to keep syncing"
    )]
    NotDownloaded { file: String, report: SyncReport },
    #[error("sync folder error: {0}")]
    Folder(#[from] io::Error),
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl SyncError {
    /// What the round did before it stopped, for one that took files in.
    #[must_use]
    pub fn report(&self) -> Option<&SyncReport> {
        match self {
            SyncError::Damaged { report, .. } | SyncError::NotDownloaded { report, .. } => Some(report),
            _ => None,
        }
    }
}

/// What a transport remembers between rounds about one library's folder.
#[derive(Default)]
struct Memory {
    /// Files taken in, by path. A file never changes under its name, so
    /// none is read twice, even past a gap in the events.
    taken: HashSet<String>,
    /// Whole files that wouldn't decode or apply, by path and length, with
    /// the rounds left before reading each again, so they aren't read every
    /// round.
    unusable: HashMap<(String, u64), u32>,
    /// Originals of conflict copies read and checked whole, by path, so
    /// each is read once.
    verified: HashSet<String>,
    /// Compactions' pairs read back whole, by archive id: when this device
    /// first did. Their files go once a pair has stood a day.
    standing: HashMap<uuid::Uuid, i64>,
    /// Covers read, by path: the length read, and what it gave.
    covers: HashMap<String, (u64, CoverState)>,
    /// Other devices' requests answered, by path, with their answers'
    /// archives. Answered again if any of those stops standing.
    answered: HashMap<String, Vec<uuid::Uuid>>,
    /// Other devices' requests answered part of the way, by path: the first
    /// event of the next part, and the archives so far.
    parts: HashMap<String, (u64, Vec<uuid::Uuid>)>,
    /// Archive ids taken by an archive that isn't the one this device would
    /// write there, or that never downloads; it writes under a second name.
    /// Forgotten once the id is listed no more.
    foreign: HashSet<uuid::Uuid>,
    /// Rounds spent waiting for an archive already under a name this device
    /// would write to download.
    waits: HashMap<uuid::Uuid, u32>,
    /// Other devices' requests that can't be answered further, as each name
    /// for a part is taken, by path, with the first of those names: not
    /// taken up again until one of the names is free.
    stuck: HashMap<String, uuid::Uuid>,
    /// Other devices' requests whose answers have waited on a download, or
    /// failed to write, since last sent, by path: taken up after the
    /// others, so they never keep the rest from being answered.
    held_up: HashSet<String>,
    /// Archives whose covers this round wrote or found, by path, so the
    /// tidy after never takes one for an archive left alone: the survey
    /// it would go by was taken before.
    covered: HashSet<String>,
    /// Archives judged this round, so one read twice a round (by a twin's
    /// removal and a merge onto its name) counts one round of waiting.
    judged: HashMap<uuid::Uuid, Already>,
    /// Archives listed without their covers and request and writer folders
    /// listed empty, by path: when this device began watching each so.
    alone: HashMap<String, i64>,
    /// When this device last tidied the folder.
    tidied: Option<i64>,
    /// How many rounds in a row each path has been struck.
    strikes: HashMap<String, u32>,
    /// The library's counts as last loaded or saved, keyed as `counts` gives
    /// them: at first every count, this folder's and any other's, so the
    /// first save drops the rest.
    saved: HashMap<String, u32>,
    /// The order this device first saw each backup date in.
    seen: backup::Seen,
}

impl Memory {
    /// Forget files the folder no longer lists, after a survey that listed
    /// it whole, so a session left open for months remembers no more than
    /// the folder holds. A file forgotten and listed again is only read
    /// again.
    fn forget_unlisted(&mut self, survey: &Survey) {
        let segments: HashSet<&str> =
            survey.found.iter().filter(|f| f.cover.is_none()).map(|f| f.path.as_str()).collect();
        let listed = |path: &str| match path.strip_prefix("archive/") {
            Some(name) => format::parse_archive_name(name).is_some_and(|(id, _)| survey.listed.contains(&id)),
            None => segments.contains(path),
        };
        self.taken.retain(|path| listed(path));
        self.covers.retain(|path, _| listed(path));
        self.unusable.retain(|(path, _), _| listed(path));
        self.verified.retain(|path| listed(path));
        self.standing.retain(|id, _| survey.listed.contains(id));
    }

    /// Memory as the library's counts for the folder at `place` leave it,
    /// from an earlier session. Every other count (another folder's, or of a
    /// kind no longer kept) counts as saved, so the first save drops it: a
    /// library syncs through one folder, and a folder left behind would
    /// keep its counts for ever.
    fn from_counts(all: &HashMap<String, u32>, place: &str) -> Self {
        let mut memory = Self::default();
        let (strike, wait) = (key(place, STRIKE, ""), key(place, WAIT, ""));
        let standing = key(place, STANDING, "");
        memory.seen = seen_from_counts(all, place);
        for (k, &count) in all {
            if let Some(path) = k.strip_prefix(&strike) {
                memory.strikes.insert(path.to_owned(), count);
            } else if let Some(id) = k.strip_prefix(&wait).and_then(|id| uuid::Uuid::parse_str(id).ok()) {
                memory.waits.insert(id, count);
            } else if let Some(id) = k.strip_prefix(&standing).and_then(|id| uuid::Uuid::parse_str(id).ok()) {
                memory.standing.insert(id, i64::from(count) * MINUTE_MS);
            }
            memory.saved.insert(k.clone(), count);
        }
        memory
    }

    /// The counts worth keeping past this session: strikes, waits, the
    /// order backups appeared in, and the minute each standing pair was
    /// first read back.
    fn counts(&self, place: &str) -> HashMap<String, u32> {
        let strikes = self.strikes.iter().map(|(path, &n)| (key(place, STRIKE, path), n));
        let waits = self.waits.iter().map(|(id, &n)| (key(place, WAIT, &id.to_string()), n));
        let seen = seen_counts(&self.seen, place);
        // A clock before 1970 or past 10,000 counts as far ahead, so the
        // day starts again when it is read.
        let standing = self.standing.iter().map(|(id, &ms)| {
            (key(place, STANDING, &id.to_string()), u32::try_from(ms / MINUTE_MS).unwrap_or(u32::MAX))
        });
        strikes.chain(waits).chain(seen).chain(standing).collect()
    }
}

/// The order backups appeared in, as the library's counts for the folder
/// at `place` keep it.
pub(crate) fn seen_from_counts(all: &HashMap<String, u32>, place: &str) -> backup::Seen {
    let mut seen = backup::Seen::default();
    let (order, on, fresh) = (key(place, SEEN, ""), key(place, SEEN_ON, ""), key(place, SEEN_FRESH, ""));
    let since = key(place, SEEN_SINCE, "");
    for (k, &count) in all {
        if let Some(day) = k.strip_prefix(&order) {
            seen.restore(backup::Kept::Order, day, count);
        } else if let Some(day) = k.strip_prefix(&on) {
            seen.restore(backup::Kept::On, day, count);
        } else if let Some(day) = k.strip_prefix(&fresh) {
            seen.restore(backup::Kept::FreshOrder, day, count);
        } else if *k == since {
            seen.restore(backup::Kept::Since, "", count);
        }
    }
    seen
}

/// `seen` as the library's counts for the folder at `place`.
pub(crate) fn seen_counts<'a>(
    seen: &'a backup::Seen,
    place: &'a str,
) -> impl Iterator<Item = (String, u32)> + 'a {
    seen.saved().map(move |(kept, day, n)| {
        let kind = match kept {
            backup::Kept::Order => SEEN,
            backup::Kept::On => SEEN_ON,
            backup::Kept::FreshOrder => SEEN_FRESH,
            backup::Kept::Since => SEEN_SINCE,
        };
        (key(place, kind, &day), n)
    })
}

/// Kinds of count kept in the library.
const STRIKE: &str = "strike";
const WAIT: &str = "wait";
const SEEN: &str = "seen";
const SEEN_ON: &str = "seen-on";
const SEEN_FRESH: &str = "seen-fresh";
const SEEN_SINCE: &str = "seen-since";
const STANDING: &str = "standing";

/// A standing pair's time is kept to the minute.
const MINUTE_MS: i64 = 60_000;

/// The library's key for a count of `kind` about `what` in the folder at
/// `place`. The place comes first, so one folder's counts never match
/// another's.
fn key(place: &str, kind: &str, what: &str) -> String {
    format!("{place}\n{kind} {what}")
}

/// Sync through a folder a cloud provider keeps in step.
pub struct FolderTransport<F: Folder> {
    folder: F,
    /// The device's own clock, which dates the daily backup.
    wall: Box<dyn WallClock>,
    /// The library `memory` is about. Another library starts it afresh.
    library: Option<DeviceId>,
    memory: Memory,
    /// When to compact the folder.
    thresholds: Thresholds,
    /// Another handle on the same library file, which this device studies
    /// through: its events are this device's own too.
    study_writer: Option<DeviceId>,
    /// Told how far a round has got, as each file is applied.
    progress: Option<Arc<dyn Fn(RoundProgress) + Send + Sync>>,
    /// The install whose notes of image use this device writes, which
    /// outlives each opening's writer id.
    install: Option<String>,
}

/// How far a round has got taking changes in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RoundProgress {
    /// Events applied so far this round.
    pub applied: u64,
    /// Events the folder's files hold beyond what the library had when the
    /// round began: for each writer, the furthest any file reaches. Files
    /// that turn out unusable or already covered mean fewer arrive.
    pub claimed: u64,
}

/// What taking in one file gave.
enum Taken {
    Applied,
    Waiting,
    Gone,
    Unusable,
}

impl<F: Folder> FolderTransport<F> {
    #[must_use]
    pub fn new(folder: F, wall: Box<dyn WallClock>) -> Self {
        Self {
            folder,
            wall,
            library: None,
            memory: Memory::default(),
            thresholds: Thresholds::default(),
            study_writer: None,
            progress: None,
            install: None,
        }
    }

    /// Tell `progress` how far each round has got, as each file is applied.
    #[must_use]
    pub fn with_progress(mut self, progress: impl Fn(RoundProgress) + Send + Sync + 'static) -> Self {
        self.progress = Some(Arc::new(progress));
        self
    }

    /// Answer requests for `writer`'s events at once, as their writer: the
    /// device studies through a second handle on the same file, under that
    /// writer id, so a long round never holds study up.
    #[must_use]
    pub fn answering_for(mut self, writer: DeviceId) -> Self {
        self.study_writer = Some(writer);
        self
    }

    /// Name this device's notes of image use by `install`, the id kept with
    /// the app's sync settings, so a relaunch carries on its own notes.
    #[must_use]
    pub fn for_install(mut self, install: uuid::Uuid) -> Self {
        self.install = Some(install.to_string());
        self
    }

    /// Compact the folder at `thresholds` instead: lower ones make a busy
    /// folder's compactions and merges common, for tests and measurements.
    #[doc(hidden)]
    #[must_use]
    pub fn with_thresholds(mut self, thresholds: Thresholds) -> Self {
        self.thresholds = thresholds;
        self
    }

    /// The folder this transport syncs through.
    pub fn folder(&self) -> &F {
        &self.folder
    }

    /// Check `format.json`, writing it into a new folder.
    fn check_format(&self, report: &mut SyncReport, round: &mut Strikes) -> Result<Format, SyncError> {
        let top = self.folder.list("")?;
        let Some(listed) = top.iter().find(|l| l.name == "format.json") else {
            return match self.folder.create("format.json", &format::encode_format()) {
                Ok(()) => Ok(Format::Ready),
                // Taken by something the listing doesn't show: a file
                // arriving meanwhile, a look-alike name on a file system
                // that ignores case, or a link. Damaged if it stays so.
                Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::InvalidInput) => {
                    Ok(self.format_unusable(report, round))
                }
                Err(e) => Err(e.into()),
            };
        };
        if !listed.ready {
            self.ask_download("format.json");
            return Ok(self.format_downloading(listed, report, round));
        }
        let decoded = match self.folder.read("format.json", 4096) {
            Ok(bytes) => format::decode_format(&bytes),
            // Listed but not readable yet: waited on as a download is, so
            // a read that never works is reported, not waited on for ever.
            Err(e) if is_passing(&e) || e.kind() == ErrorKind::NotFound => {
                return Ok(self.format_downloading(listed, report, round));
            }
            Err(e) => Err(FormatError::Invalid(e.to_string())),
        };
        match decoded {
            Ok(_) => Ok(Format::Ready),
            Err(FormatError::Newer(v)) => Err(SyncError::NewerFormat(v)),
            Err(FormatError::Invalid(_)) => Ok(self.format_unusable(report, round)),
        }
    }

    /// Count a round `format.json` couldn't be read for now, and give up on
    /// it once that has lasted as long as any download is waited on.
    fn format_downloading(&self, listed: &Listed, report: &mut SyncReport, round: &mut Strikes) -> Format {
        if count_wait(round.waiting(&self.memory.strikes, "format.json", listed), report) {
            Format::NotYet
        } else {
            Format::NotDownloaded
        }
    }

    /// Count a round `format.json` couldn't be used: perhaps still arriving,
    /// so waiting, and damaged, so skipped, once it stays this way. Either
    /// way nothing is published, and the report says so.
    fn format_unusable(&self, report: &mut SyncReport, round: &mut Strikes) -> Format {
        if count_wait(round.strike(&self.memory.strikes, "format.json") < PATIENCE, report) {
            Format::NotYet
        } else {
            Format::Damaged
        }
    }

    /// Take in every file holding events the library lacks: archives first
    /// (they hold the most), then segments in order, so each file usually
    /// extends what came before and later files covered by it are passed
    /// over unread. Return what the library then holds, and the ranges of
    /// files it still can't use after waiting, to ask for.
    fn pull(
        &mut self,
        library: &mut Library,
        found: &[Found],
        report: &mut SyncReport,
        round: &mut Strikes,
    ) -> Result<(VersionVector, Vec<Range>), SyncError> {
        let mut known = library.version_vector()?;
        let claimed = Self::claimed(found, &known);
        let progress = self.progress.clone();
        let tell = |report: &SyncReport| {
            if let Some(progress) = &progress {
                progress(RoundProgress { applied: report.applied, claimed });
            }
        };
        if claimed > 0 {
            tell(report);
        }
        let mut order: Vec<&Found> = found.iter().collect();
        order.sort_by_key(|f| (f.cover.is_none(), f.ranges.first().map(|r| (r.writer, r.first))));
        let mut wants = Vec::new();
        for file in order {
            if self.memory.taken.contains(&file.path)
                || file.ranges.iter().all(|r| r.last <= known.get(r.writer))
            {
                continue;
            }
            // Waited on while it may still come right; then its events are
            // asked for, and one unusable counts as skipped.
            let wait_on = match self.take(library, file, report)? {
                Taken::Applied => {
                    tell(report);
                    self.memory.taken.insert(file.path.clone());
                    for range in &file.ranges {
                        if range.first <= known.get(range.writer) + 1 && range.last > known.get(range.writer)
                        {
                            known.set(range.writer, range.last);
                        }
                    }
                    continue;
                }
                // Listed but not found: like a file not downloaded yet.
                Taken::Waiting | Taken::Gone => {
                    count_wait(round.waiting(&self.memory.strikes, &file.path, &file.listed), report)
                }
                Taken::Unusable => {
                    count_wait(round.strike(&self.memory.strikes, &file.path) < PATIENCE, report)
                }
            };
            if !wait_on {
                wants.extend(
                    file.ranges
                        .iter()
                        .filter(|r| r.last > known.get(r.writer))
                        .map(|r| Range { first: r.first.max(known.get(r.writer) + 1), ..*r }),
                );
            }
        }
        // Another file may have held them after all.
        report.unread |= wants.iter().any(|r: &Range| r.last > known.get(r.writer));
        Ok((known, wants))
    }

    /// The events `found` holds beyond `known`: for each writer, the
    /// furthest any file reaches past what is known.
    fn claimed(found: &[Found], known: &VersionVector) -> u64 {
        let mut furthest: HashMap<DeviceId, u64> = HashMap::new();
        for range in found.iter().flat_map(|f| &f.ranges) {
            let at = furthest.entry(range.writer).or_insert(0);
            *at = (*at).max(range.last);
        }
        furthest.into_iter().map(|(writer, last)| last.saturating_sub(known.get(writer))).sum()
    }

    /// Read, check and apply one file. The caller counts a file it can't use.
    fn take(
        &mut self,
        library: &mut Library,
        file: &Found,
        report: &mut SyncReport,
    ) -> Result<Taken, SyncError> {
        let seen = (file.path.clone(), file.len);
        // Shorter than promised (still arriving, or damaged), or known bad.
        // One not downloaded is listed with no length, so it is asked for.
        if file.listed.ready && file.listed.len != file.len {
            return Ok(Taken::Unusable);
        }
        if let Some(left) = self.memory.unusable.get_mut(&seen) {
            *left -= 1;
            if *left > 0 {
                return Ok(Taken::Unusable);
            }
            self.memory.unusable.remove(&seen);
        }
        let bytes = match self.fetch(&file.path, &file.listed) {
            Fetched::Bytes(bytes) => bytes,
            Fetched::Waiting => return Ok(Taken::Waiting),
            Fetched::Gone => return Ok(Taken::Gone),
            Fetched::Unusable => return Ok(Taken::Unusable),
        };
        let checked = match &file.cover {
            Some(cover) => format::check_archive(cover, &bytes),
            None if bytes.len() as u64 == file.len => format::check_segment(&file.ranges[0], &bytes),
            None => Err(FormatError::Invalid("not the length its name says".into())),
        };
        // A file from a newer Kata in a folder of this format is passed
        // over like any other this Kata can't use.
        if let Ok(lines) = checked
            && apply(library, lines, report)?
        {
            return Ok(Taken::Applied);
        }
        if bytes.len() as u64 == file.len {
            // Whole, yet unusable: reading it again won't help until the
            // provider repairs it, if it ever does.
            self.memory.unusable.insert(seen, REREAD_ROUNDS);
        }
        Ok(Taken::Unusable)
    }

    /// Publish every event the library holds and the folder lacks, as
    /// segments of consecutive events of one writer. Every file listed
    /// counts as holding its events: a device that can't use one asks.
    fn push(
        &mut self,
        library: &Library,
        survey: &Survey,
        coverage: &Coverage,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        if survey.cover_pending {
            return Ok(());
        }
        let mut runs = Runs::default();
        // As stored: events are sent on without decoding them, and each run
        // is written as soon as it closes, so a long history is never held.
        library.each_stored_since(&coverage.unbroken(), |event| {
            if !coverage.covers(event.id().device, event.id().seq)
                && let Some(run) = runs.push(event)
            {
                self.publish(&run, report)?;
            }
            Ok::<_, SyncError>(ControlFlow::Continue(()))
        })?;
        if let Some(run) = runs.finish() {
            self.publish(&run, report)?;
        }
        Ok(())
    }

    /// Write one segment of consecutive events of one writer. If its name
    /// is taken by anything but this very segment (a damaged copy, or a
    /// look-alike name on a file system that ignores case), write the
    /// events as an archive instead, under a fresh name.
    fn publish(&mut self, run: &[StoredEvent], report: &mut SyncReport) -> Result<(), SyncError> {
        let (Some(first), Some(last)) = (run.first(), run.last()) else { return Ok(()) };
        let range = Range { writer: first.id().device, first: first.id().seq, last: last.id().seq };
        let bytes = format::encode_segment_stored(&range, run);
        let len = bytes.len() as u64;
        if len > MAX_FILE {
            // One event too big for any file; it can't sync.
            report.skipped += 1;
            return Ok(());
        }
        let path = format::segment_path(&range, len);
        match self.folder.create(&path, &bytes) {
            Ok(()) => {
                report.published += run.len() as u64;
                Ok(())
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let (dir, name) = path.rsplit_once('/').unwrap_or(("", &path));
                let there = match self.folder.list(dir) {
                    Ok(listed) => listed.into_iter().any(|l| l.name == name && l.len == len),
                    Err(e) => return failed(e, report),
                };
                // Another device published the same events under the same name.
                if there {
                    return Ok(());
                }
                self.publish_archive(uuid::Uuid::new_v4(), run, report).map(|_| ())
            }
            Err(e) => failed(e, report),
        }
    }
}

impl<F: Folder> Transport for FolderTransport<F> {
    fn sync(&mut self, library: &mut Library) -> Result<SyncReport, SyncError> {
        // The round holds the folder from here to its end, however it ends.
        self.folder.round_begins();
        let done = self.sync_round(library);
        self.folder.round_ends();
        done
    }
}

/// What a round found of `format.json`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    /// Read and of this format: the round may write.
    Ready,
    /// Not readable yet: the round may read, but must not write.
    NotYet,
    /// Unreadable for `PATIENCE` rounds: reported, after reading.
    Damaged,
    /// Not downloaded for `DOWNLOAD_PATIENCE` rounds: reported, after
    /// reading.
    NotDownloaded,
}

/// What an archive already under a name this device would write is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Already {
    /// What this device would write there.
    Same,
    /// Not downloaded yet: asked for, and waited on.
    Waiting,
    /// Something else, or never downloading: this device writes under a
    /// second name.
    Foreign,
}

impl<F: Folder> FolderTransport<F> {
    /// One round of `sync`, between the folder's `round_begins` and
    /// `round_ends`.
    fn sync_round(&mut self, library: &mut Library) -> Result<SyncReport, SyncError> {
        let me = library.device();
        if self.library != Some(me) {
            // Counts that can't be read start again from nothing.
            self.memory =
                Memory::from_counts(&library.sync_counts().unwrap_or_default(), &self.folder.place());
            self.library = Some(me);
        }
        let mut report = SyncReport::default();
        let mut round = Strikes::default();
        self.memory.judged.clear();
        self.memory.covered.clear();
        // Reading is safe before the format is known (each file names its
        // own version), so a new device asks for every file at once, and
        // one whose `format.json` is damaged still takes files in.
        let format = self.check_format(&mut report, &mut round)?;
        let survey = self.survey(me, &mut report, &mut round);
        report.unread |= !survey.whole;
        // Judgements of archives no longer in the folder are forgotten, so
        // a name freed is used again.
        if survey.whole {
            self.memory.foreign.retain(|id| survey.listed.contains(id));
            self.memory.waits.retain(|id, _| survey.listed.contains(id));
            self.memory.forget_unlisted(&survey);
        }
        let (known, wants) = self.pull(library, &survey.found, &mut report, &mut round)?;
        let coverage = Coverage::of(survey.found.iter());
        self.media(library, format == Format::Ready, &mut report, &mut round)?;
        if format == Format::Ready {
            self.push(library, &survey, &coverage, &mut report)?;
            self.ask(me, &known, &wants, &survey, &coverage, &mut report)?;
            self.answer(library, &survey, &mut report)?;
            self.media_use(library, &mut report)?;
            // A backup that can't be made (a junk entry where `backups/`
            // goes, say) is skipped, and one failing for a moment waited
            // on: it never stops sync.
            let holds = survey.whole && coverage.held_by(&known);
            match backup::back_up(&self.folder, library, self.wall.now_ms(), holds, &mut self.memory.seen) {
                Ok(done) => {
                    report.backed_up = done.wrote && !done.partial;
                    report.partial_backup = done.wrote && done.partial;
                    report.clock_doubt = done.clock_doubt;
                    match done.unread {
                        Some(backup::Unread::Arriving) => report.waiting += 1,
                        Some(backup::Unread::Damaged) => report.skipped += 1,
                        None => {}
                    }
                }
                Err(SyncError::Folder(e)) if is_passing(&e) => report.waiting += 1,
                Err(_) => report.skipped += 1,
            }
            self.compact(library, &survey, &known, &mut report)?;
        }
        if format != Format::Ready {
            // Nothing asked or removed, but the requests still stand.
            report.asking = requests::standing(&survey.own, &known);
        }
        // A path not struck this round starts again from nothing.
        self.memory.strikes = round.0;
        self.save_counts(library);
        // A folder gone or refused partway failed every call since, each
        // counted as skipped: the round didn't happen, so it fails as it
        // would at its first look rather than passing as one with nothing
        // to do. On Apple systems a root replaced partway counts as gone,
        // as the round holds the one it began with. A listing that only
        // hiccups (a passing error) leaves the round as it was.
        if let Err(e) = self.folder.list("")
            && !is_passing(&e)
        {
            return Err(e.into());
        }
        match format {
            Format::Damaged => Err(SyncError::Damaged { file: "format.json".into(), report }),
            Format::NotDownloaded => Err(SyncError::NotDownloaded { file: "format.json".into(), report }),
            Format::Ready | Format::NotYet => Ok(report),
        }
    }

    /// Ask the provider to download `path`. Asking is all that can be done:
    /// a refusal (signed out, out of space, a path through a link) leaves the
    /// file waited on, with the same patience as any other, and then
    /// reported or asked of another device.
    fn ask_download(&self, path: &str) {
        let _ = self.folder.request(path);
    }

    /// Keep this round's counts in the library, changing only those that
    /// changed. One not kept only means waiting longer in a later session.
    fn save_counts(&mut self, library: &mut Library) {
        let counts = self.memory.counts(&self.folder.place());
        let saved = &self.memory.saved;
        let changed: HashMap<_, _> =
            counts.iter().filter(|&(k, n)| saved.get(k) != Some(n)).map(|(k, &n)| (k.clone(), n)).collect();
        let removed: Vec<_> = saved.keys().filter(|k| !counts.contains_key(*k)).cloned().collect();
        if (!changed.is_empty() || !removed.is_empty())
            && library.update_sync_counts(&changed, &removed).is_ok()
        {
            self.memory.saved = counts;
        }
    }

    /// Judge archive `id`, already in the folder, by `read`: whether reading
    /// `path`, one of its files, gave what this device would write. One not
    /// downloaded yet is asked for and waited on, as long as a file not
    /// downloaded; then it, like one that differs, is foreign.
    fn judge(
        &mut self,
        id: uuid::Uuid,
        path: &str,
        read: io::Result<bool>,
        report: &mut SyncReport,
    ) -> Already {
        if let Some(&already) = self.memory.judged.get(&id) {
            return already;
        }
        let already = self.judge_once(id, path, read, report);
        self.memory.judged.insert(id, already);
        already
    }

    /// Judge `id` for the first time this round.
    fn judge_once(
        &mut self,
        id: uuid::Uuid,
        path: &str,
        read: io::Result<bool>,
        report: &mut SyncReport,
    ) -> Already {
        match read {
            Ok(true) => {
                self.memory.waits.remove(&id);
                return Already::Same;
            }
            Err(e) if is_passing(&e) || e.kind() == ErrorKind::NotFound => {
                self.ask_download(path);
                let waited = self.memory.waits.entry(id).or_default();
                *waited = waited.saturating_add(1);
                if *waited < DOWNLOAD_PATIENCE {
                    report.waiting += 1;
                    return Already::Waiting;
                }
                // The count is kept, so a later session gives up at once.
                self.memory.foreign.insert(id);
                report.skipped += 1;
                return Already::Foreign;
            }
            _ => {}
        }
        self.memory.waits.remove(&id);
        self.memory.foreign.insert(id);
        report.skipped += 1;
        Already::Foreign
    }

    /// The name to write archive `id` under: a second one if another
    /// archive holds `id`. `None` if that is taken too.
    fn free_name(&self, id: uuid::Uuid) -> Option<uuid::Uuid> {
        if !self.memory.foreign.contains(&id) {
            return Some(id);
        }
        let second = format::second_id(id);
        (!self.memory.foreign.contains(&second)).then_some(second)
    }
}

/// The strike key for rounds `path` has spent not downloaded, counted
/// apart from rounds it has spent unusable.
fn downloading(path: &str) -> String {
    format!("{path} downloading")
}

/// The strike key for rounds `path` has spent listed as downloading now.
fn fetching(path: &str) -> String {
    format!("{path} fetching")
}

/// The strikes counted this round.
#[derive(Default)]
struct Strikes(HashMap<String, u32>);

impl Strikes {
    /// Count a strike against `path` this round, after `before`'s, and
    /// return the count. A path is struck at most once a round.
    fn strike(&mut self, before: &HashMap<String, u32>, path: &str) -> u32 {
        if let Some(&count) = self.0.get(path) {
            return count;
        }
        let count = before.get(path).copied().unwrap_or(0) + 1;
        self.0.insert(path.to_owned(), count);
        count
    }

    /// Carry `path`'s count from `before` into this round unchanged, unless
    /// it was struck this round already.
    fn keep(&mut self, before: &HashMap<String, u32>, path: &str) {
        if let Some(&count) = before.get(path) {
            self.0.entry(path.to_owned()).or_insert(count);
        }
    }

    /// Count a round `path` waited to download, as `listed`, and return
    /// whether to wait on. A round it is listed as downloading spends none
    /// of `DOWNLOAD_PATIENCE`, only of the far longer
    /// `DOWNLOADING_PATIENCE`. Each count is kept while the other is spent,
    /// so a file that flips between the two still runs out of patience.
    fn waiting(&mut self, before: &HashMap<String, u32>, path: &str, listed: &Listed) -> bool {
        let (spent, kept, patience) = if listed.downloading {
            (fetching(path), downloading(path), DOWNLOADING_PATIENCE)
        } else {
            (downloading(path), fetching(path), DOWNLOAD_PATIENCE)
        };
        self.keep(before, &kept);
        self.strike(before, &spent) < patience
    }
}

/// Events split into runs of consecutive events of one writer, each about
/// `SEGMENT_BYTES` at most, handed back one at a time as each closes: only
/// the run being gathered is held.
#[derive(Default)]
struct Runs {
    run: Vec<StoredEvent>,
    size: usize,
}

impl Runs {
    /// Add `event`, returning the run it closes, if it starts a new one.
    fn push(&mut self, event: StoredEvent) -> Option<Vec<StoredEvent>> {
        let line = event.body().len() + 1;
        let follows = self
            .run
            .last()
            .is_some_and(|last| last.id().device == event.id().device && last.id().seq + 1 == event.id().seq);
        if follows && self.size + line <= SEGMENT_BYTES {
            self.run.push(event);
            self.size += line;
            return None;
        }
        self.size = line;
        let closed = std::mem::replace(&mut self.run, vec![event]);
        (!closed.is_empty()).then_some(closed)
    }

    /// The last run, if any.
    fn finish(self) -> Option<Vec<StoredEvent>> {
        (!self.run.is_empty()).then_some(self.run)
    }
}

/// Count a file this round couldn't use: waiting while `wait_on`, as it
/// may still come right, and skipped once given up on. Returns `wait_on`.
fn count_wait(wait_on: bool, report: &mut SyncReport) -> bool {
    if wait_on {
        report.waiting += 1;
    } else {
        report.skipped += 1;
    }
    wait_on
}

/// A file that couldn't be written. Only a full folder stops the round. A
/// failure for a moment (timed out, interrupted) is waited on, to try again
/// next round; any other (a file where a folder belongs, a name refused) is
/// this file's alone, and skipped.
fn failed(e: io::Error, report: &mut SyncReport) -> Result<(), SyncError> {
    if matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) {
        return Err(e.into());
    }
    if is_passing(&e) {
        report.waiting += 1;
    } else {
        report.skipped += 1;
    }
    Ok(())
}

/// Apply a checked file's events a batch at a time. `false` if the core
/// refused them; the batches before stay applied, since events never
/// change.
fn apply(library: &mut Library, lines: EventLines<'_>, report: &mut SyncReport) -> Result<bool, SyncError> {
    for batch in lines.batches(APPLY_BYTES) {
        let Ok(batch) = batch else { return Ok(false) };
        match library.apply_remote(&batch) {
            Ok(done) => report.applied += done.applied as u64,
            Err(CoreError::InvalidInput(_)) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

/// A read that may work if tried again soon. A file a cloud provider has
/// listed but not downloaded can also give `NotFound`: check `Listed::ready`
/// (or `NotFound` on a file listed not ready) as well.
#[must_use]
pub fn is_passing(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::TimedOut)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use kata_core::clock::ManualClock;
    use kata_core::ids::DeviceId;
    use kata_core::model::{CardKind, NewCard};
    use kata_core::store::Library;
    use kata_core::version_vector::VersionVector;

    use super::{FolderTransport, MINUTE_MS, Memory, Transport};
    use crate::backup;
    use crate::folder::LocalFolder;
    use crate::format::{self, Range};

    const T0: i64 = 1_764_800_000_000;

    fn card(i: usize) -> NewCard {
        NewCard {
            kind: CardKind::Basic,
            front: format!("Q {i}"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        }
    }

    /// What a session keeps in the library comes back whole in the next:
    /// strikes, waits, the order backups appeared in and when this device
    /// first listed one, and when each standing pair was first read back.
    #[test]
    fn counts_come_back_whole() {
        let mut memory = Memory::default();
        memory.strikes.insert("log/a/1-1-10.jsonl".into(), 2);
        memory.waits.insert(uuid::Uuid::from_u128(7), 3);
        memory.standing.insert(uuid::Uuid::from_u128(9), 29_413_334 * MINUTE_MS);
        memory.seen.restore(backup::Kept::Order, "20000", 4);
        memory.seen.restore(backup::Kept::On, "20000", 19_999);
        memory.seen.restore(backup::Kept::FreshOrder, "20001", 5);
        memory.seen.restore(backup::Kept::Since, "", 29_413_000);
        let counts = memory.counts("place");
        assert_eq!(counts.len(), 7);
        assert_eq!(Memory::from_counts(&counts, "place").counts("place"), counts);
    }

    /// Files gone from the folder are forgotten after a whole survey, so a
    /// session left open for months remembers no more than the folder holds
    /// (found by review: every path seen was kept).
    #[test]
    fn files_gone_from_the_folder_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let clock = ManualClock::new(T0);
        let open = || {
            let lib = Library::open_in_memory(Box::new(clock.clone())).unwrap();
            (lib, FolderTransport::new(LocalFolder::new(root.to_path_buf()), Box::new(clock.clone())))
        };
        let (mut a, mut sync_a) = open();
        let deck = a.create_deck("Deck", None).unwrap();
        for i in 0..3 {
            a.add_card(deck, card(i)).unwrap();
            sync_a.sync(&mut a).unwrap();
        }
        // An archive another device wrote, and a segment that won't decode.
        let events = a.events_since(&VersionVector::default()).unwrap();
        let range = Range { writer: a.device(), first: 1, last: events.len() as u64 };
        let id = uuid::Uuid::new_v4();
        let (archive, cover) = format::encode_archive(id, vec![range], &events);
        std::fs::create_dir_all(root.join("archive")).unwrap();
        std::fs::write(root.join(format::archive_path(id)), &archive).unwrap();
        std::fs::write(root.join(format::cover_path(id)), format::encode_cover(&cover)).unwrap();
        let bytes = format!("{}\n", "x".repeat(999));
        let junk = format::segment_path(&Range { writer: DeviceId::random(), first: 1, last: 1 }, 1_000);
        std::fs::create_dir_all(root.join(&junk).parent().unwrap()).unwrap();
        std::fs::write(root.join(&junk), bytes).unwrap();
        let (mut b, mut sync_b) = open();
        for _ in 0..4 {
            clock.advance(60_000);
            sync_b.sync(&mut b).unwrap();
        }
        let memory = &sync_b.memory;
        assert!(
            !memory.taken.is_empty() && !memory.covers.is_empty() && !memory.unusable.is_empty(),
            "{:?} {:?} {:?}",
            memory.taken,
            memory.covers.keys().collect::<Vec<_>>(),
            memory.unusable
        );
        for gone in ["log", "archive"] {
            std::fs::remove_dir_all(root.join(gone)).unwrap();
        }
        clock.advance(60_000);
        sync_b.sync(&mut b).unwrap();
        let there = |path: &str| Path::new(&root.join(path)).exists();
        let memory = &sync_b.memory;
        let stale: Vec<&str> = (memory.taken.iter().map(String::as_str))
            .chain(memory.covers.keys().map(String::as_str))
            .chain(memory.unusable.keys().map(|(path, _)| path.as_str()))
            .filter(|path| !there(path))
            .collect();
        assert!(stale.is_empty(), "{stale:?}");
    }
}
