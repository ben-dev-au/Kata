// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync service: one thread with its own handle on the library, so a
//! round never holds study up. It runs a round when the schedule says (a
//! write gone quiet, the folder changing, focus, a safety round), keeps
//! the status the page reads, and never writes to a folder once used that
//! now looks new.

use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use kata_core::CoreError;
use kata_core::clock::WallClock;
use kata_core::ids::DeviceId;
use kata_core::store::Library;
use kata_sync::backup::DeviceBackups;
use kata_sync::folder::{Folder, Listed, LocalFolder};
use kata_sync::{FolderTransport, RoundProgress, SyncError, SyncReport, Transport};

use super::folder_choice::SyncSettings;
use super::schedule::{Nudge, Schedule, Timing};
use super::status::{ClockAhead, SyncState, SyncStatus, line};

/// Any folder, so one service serves the Mac's and the iPhone's.
pub struct AnyFolder(pub Box<dyn Folder>);

impl Folder for AnyFolder {
    fn round_begins(&self) {
        self.0.round_begins();
    }
    fn round_ends(&self) {
        self.0.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.0.list(dir)
    }
    fn request(&self, path: &str) -> io::Result<()> {
        self.0.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.0.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.0.create(path, bytes)
    }
    fn remove(&self, path: &str) -> io::Result<()> {
        self.0.remove(path)
    }
    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.0.remove_dir(dir)
    }
    fn place(&self) -> String {
        self.0.place()
    }
}

/// One clock shared by the schedule and the transport.
#[derive(Clone)]
pub struct SharedClock(pub Arc<dyn WallClock + Sync>);

impl WallClock for SharedClock {
    fn now_ms(&self) -> i64 {
        self.0.now_ms()
    }
}

/// A folder to sync through, and the name the page shows for it.
pub struct Picked {
    pub folder: Box<dyn Folder>,
    pub name: String,
    /// Whether it may list nothing for a while after launch (a provider
    /// such as iCloud still starting), so a known folder looking new waits
    /// a minute before it is called missing. One known unreachable doesn't.
    pub may_lag: bool,
    /// Known not to be reachable now (a bookmark that didn't resolve): the
    /// day's backup is made beside the library meanwhile, as with no folder.
    pub unreachable: bool,
}

/// What the service is made from.
pub struct Parts {
    /// The service's own handle on the library file.
    pub library: Library,
    /// `None` when sync is off.
    pub folder: Option<Picked>,
    /// Where `sync.json` is kept.
    pub data_dir: PathBuf,
    /// Settings just chosen that couldn't be saved: used in place of the
    /// file's, and saved as soon as they can be.
    pub unsaved: Option<SyncSettings>,
    /// The handle study writes through, answered for as this device.
    pub study_writer: Option<DeviceId>,
    pub timing: Timing,
    pub clock: SharedClock,
    /// Told after a round that brought changes into the library, so the
    /// page reads it again.
    pub on_changes: Option<OnChanges>,
}

/// What a round that brought changes tells.
pub type OnChanges = Arc<dyn Fn() + Send + Sync>;

/// What the page reads, kept between rounds.
#[derive(Clone)]
struct Seen {
    folder: Option<String>,
    state: SyncState,
    last_ok_ms: Option<i64>,
    brought_ms: Option<i64>,
    waiting: u32,
    asking: u32,
    unread: bool,
    clock_doubt: Option<String>,
    clock_ahead: Option<ClockAhead>,
    /// Decision 92: the latest rewind, by its first change, once changes
    /// from before it came in on top of it.
    late_rewind: Option<String>,
}

impl Seen {
    /// What a round took in at `now`, and whether it read everything, even
    /// one that then stopped.
    fn took_in(&mut self, report: &SyncReport, now: i64) {
        if report.applied > 0 {
            self.brought_ms = Some(now);
        }
        self.unread = report.unread;
    }
}

/// What other threads ask of the service.
#[derive(Default)]
struct Inbox {
    nudges: Vec<Nudge>,
    in_front: Option<bool>,
    use_folder: bool,
    /// Asked to stop, and how.
    stop: Option<Stop>,
    /// Pauses held: no round starts while any is.
    paused: u32,
    /// A round is under way on the thread.
    in_round: bool,
    /// Asks to settle, and the last the thread has taken in.
    asked: u64,
    settled: u64,
    rounds: u64,
}

/// How the thread stops.
#[derive(Clone, Copy)]
enum Stop {
    /// Once the round in hand (if any) finishes.
    Now,
    /// As `Now`, after a last round for a write still waiting (quitting).
    SendingWaiting,
}

struct Shared {
    inbox: Mutex<Inbox>,
    wake: Condvar,
    idle: Condvar,
    seen: Mutex<Seen>,
    clock: SharedClock,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The longest the thread sleeps before looking at the clock again.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// How long after starting a folder without its format is still taken to
/// be on its way: iCloud took 13.6 s to list a folder after a restart.
const START_GRACE_MS: i64 = 60_000;

/// A day, for the backup kept on this device only.
const DAY_MS: i64 = 86_400_000;

/// The background sync service.
pub struct SyncService {
    shared: Arc<Shared>,
    /// Ends with the settings it couldn't save, if any.
    thread: Mutex<Option<JoinHandle<Option<SyncSettings>>>>,
}

impl SyncService {
    /// Starts the service; it owes a round at once.
    ///
    /// # Panics
    /// If the system can't start a thread.
    #[must_use]
    pub fn start(parts: Parts) -> SyncService {
        Self::begin(parts, 0)
    }

    /// As [`SyncService::start`], held still from its first moment: no
    /// round runs until the pause it gives back is let go.
    ///
    /// # Panics
    /// If the system can't start a thread.
    #[must_use]
    pub fn start_held(parts: Parts) -> (Arc<SyncService>, HeldPause) {
        let service = Arc::new(Self::begin(parts, 1));
        let held = HeldPause { service: Arc::clone(&service) };
        (service, held)
    }

    fn begin(parts: Parts, paused: u32) -> SyncService {
        let seen = Seen {
            folder: parts.folder.as_ref().map(|p| p.name.clone()),
            state: if parts.folder.is_some() { SyncState::Starting } else { SyncState::Off },
            last_ok_ms: None,
            brought_ms: None,
            waiting: 0,
            asking: 0,
            unread: false,
            clock_doubt: None,
            clock_ahead: None,
            late_rewind: None,
        };
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox { paused, ..Inbox::default() }),
            wake: Condvar::new(),
            idle: Condvar::new(),
            seen: Mutex::new(seen),
            clock: parts.clock.clone(),
        });
        let worker = Worker::new(parts, Arc::clone(&shared));
        let thread = std::thread::Builder::new()
            .name("kata-sync".into())
            .spawn(move || worker.run())
            .expect("the sync thread starts");
        SyncService { shared, thread: Mutex::new(Some(thread)) }
    }

    fn tell(&self, f: impl FnOnce(&mut Inbox)) {
        f(&mut lock(&self.shared.inbox));
        self.shared.wake.notify_all();
    }

    /// A write happened: a round once writes go quiet.
    pub fn poke(&self) {
        self.tell(|i| i.nudges.push(Nudge::Wrote));
    }

    /// The folder changed.
    pub fn folder_changed(&self) {
        self.tell(|i| i.nudges.push(Nudge::FolderChanged));
    }

    /// The app came to the front.
    pub fn focus(&self) {
        self.tell(|i| {
            i.nudges.push(Nudge::Focus);
            i.in_front = Some(true);
        });
    }

    /// The app went to the back.
    pub fn blur(&self) {
        self.tell(|i| i.in_front = Some(false));
    }

    /// A round now ("Sync now").
    pub fn now(&self) {
        self.tell(|i| i.nudges.push(Nudge::Now));
    }

    /// The person says to use the folder as it is, though it looks new.
    pub fn use_this_folder(&self) {
        self.tell(|i| i.use_folder = true);
    }

    /// Waits until the service has taken in everything asked of it so far
    /// and run every round then due, for tests and before quitting.
    pub fn settle(&self) {
        let mut inbox = lock(&self.shared.inbox);
        inbox.asked += 1;
        let want = inbox.asked;
        self.shared.wake.notify_all();
        while inbox.settled < want && inbox.stop.is_none() {
            inbox = self.shared.idle.wait(inbox).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Once the round in hand (if any) finishes, no round starts until the
    /// pause is dropped: for a rewind, whose writes no round may wait on.
    /// What is asked meanwhile runs once it is.
    pub fn pause(&self) -> Paused<'_> {
        self.hold_still();
        Paused { service: self }
    }

    /// As [`SyncService::pause`], for one who shares the service.
    #[must_use]
    pub fn hold(self: &Arc<Self>) -> HeldPause {
        self.hold_still();
        HeldPause { service: Arc::clone(self) }
    }

    fn hold_still(&self) {
        let mut inbox = lock(&self.shared.inbox);
        inbox.paused += 1;
        while inbox.in_round {
            inbox = self.shared.idle.wait(inbox).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Rounds run so far.
    #[must_use]
    pub fn rounds(&self) -> u64 {
        lock(&self.shared.inbox).rounds
    }

    /// How sync stands, in words as of now.
    #[must_use]
    pub fn status(&self) -> SyncStatus {
        let seen = lock(&self.shared.seen).clone();
        let now = self.shared.clock.now_ms();
        SyncStatus {
            line: line(&seen.state, seen.last_ok_ms, now),
            folder: seen.folder,
            state: seen.state,
            last_ok_ms: seen.last_ok_ms,
            brought_ms: seen.brought_ms,
            waiting: seen.waiting,
            asking: seen.asking,
            unread: seen.unread,
            clock_doubt: seen.clock_doubt,
            offline_note: seen.late_rewind.is_some(),
            clock_ahead: seen.clock_ahead,
        }
    }

    /// As [`SyncService::stop`], on quitting: a write still waiting for
    /// its quiet goes out in one last round first.
    pub fn finish(&self) {
        self.end(Stop::SendingWaiting);
    }

    /// Finishes the round in hand, then stops the thread.
    pub fn stop(&self) {
        self.stop_unsaved();
    }

    /// As [`SyncService::stop`], giving back settings that still couldn't
    /// be saved.
    pub(super) fn stop_unsaved(&self) -> Option<SyncSettings> {
        self.end(Stop::Now)
    }

    fn end(&self, how: Stop) -> Option<SyncSettings> {
        self.tell(|i| {
            i.stop.get_or_insert(how);
        });
        let thread = lock(&self.thread).take()?;
        thread.join().ok().flatten()
    }
}

/// Sync paused until this is dropped.
#[must_use = "sync resumes as soon as this is dropped"]
pub struct Paused<'a> {
    service: &'a SyncService,
}

/// As [`Paused`], held by one who shares the service.
pub struct HeldPause {
    service: Arc<SyncService>,
}

impl Drop for HeldPause {
    fn drop(&mut self) {
        self.service.tell(|i| i.paused -= 1);
    }
}

impl Drop for Paused<'_> {
    fn drop(&mut self) {
        self.service.tell(|i| i.paused -= 1);
    }
}

impl Drop for SyncService {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The thread's side: the library handle, the transport and the schedule.
struct Worker {
    library: Library,
    /// This device's own writers: the study handle's and this one's.
    mine: Vec<DeviceId>,
    transport: Option<FolderTransport<AnyFolder>>,
    /// With no folder: the day's backup, in the library's own folder.
    device_backups: Option<DeviceBackups<LocalFolder>>,
    /// The day (UTC, by the service's clock) a device backup last ran.
    backed_up_day: Option<i64>,
    settings: SyncSettings,
    data_dir: PathBuf,
    schedule: Schedule,
    shared: Arc<Shared>,
    on_changes: Option<OnChanges>,
    /// When this worker started, by the service's clock.
    /// Until when a known folder that looks new is waited for (see
    /// [`Picked::may_lag`]).
    grace_until: i64,
    /// Whether `settings` came from the file: ones made up because it
    /// couldn't be read are never saved over it.
    settings_read: bool,
    /// `settings` couldn't be saved, so saving them is tried again.
    unsaved: bool,
}

impl Worker {
    fn new(parts: Parts, shared: Arc<Shared>) -> Worker {
        let now = parts.clock.now_ms();
        let unsaved = parts.unsaved.is_some();
        let read = parts
            .unsaved
            .map_or_else(|| SyncSettings::load(&parts.data_dir), Ok)
            .map_err(|e| eprintln!("kata: sync settings couldn't be read: {e}"));
        let settings_read = read.is_ok();
        let settings = read.unwrap_or_else(|()| SyncSettings::fresh());
        let may_lag = parts.folder.as_ref().is_some_and(|picked| picked.may_lag);
        let back_up_here = parts.folder.as_ref().is_none_or(|picked| picked.unreachable);
        let transport = parts.folder.map(|picked| {
            let progress = Arc::clone(&shared);
            let mut t = FolderTransport::new(AnyFolder(picked.folder), Box::new(parts.clock.clone()))
                .for_install(settings.install)
                .with_progress(move |p: RoundProgress| {
                    lock(&progress.seen).state =
                        SyncState::Syncing { applied: p.applied, claimed: p.claimed };
                });
            if let Some(writer) = parts.study_writer {
                t = t.answering_for(writer);
            }
            t
        });
        let mine = std::iter::once(parts.library.device()).chain(parts.study_writer).collect();
        let device_backups = back_up_here.then(|| {
            DeviceBackups::new(LocalFolder::new(parts.data_dir.clone()), Box::new(parts.clock.clone()))
        });
        Worker {
            mine,
            library: parts.library,
            transport,
            device_backups,
            backed_up_day: None,
            settings,
            data_dir: parts.data_dir,
            schedule: Schedule::new(parts.timing, now),
            shared,
            on_changes: parts.on_changes,
            settings_read,
            unsaved,
            grace_until: if may_lag { now.saturating_add(START_GRACE_MS) } else { now },
        }
    }

    fn run(mut self) -> Option<SyncSettings> {
        // Its own hold on it, so the settings can be saved with the inbox held.
        let shared = Arc::clone(&self.shared);
        loop {
            // The time is read holding the inbox, so whoever asks to settle
            // after moving a clock is answered from the time as moved.
            let mut inbox = lock(&shared.inbox);
            let now = shared.clock.now_ms();
            for nudge in inbox.nudges.drain(..) {
                self.schedule.nudge(nudge, now);
            }
            if let Some(front) = inbox.in_front.take() {
                self.schedule.set_in_front(front, now);
            }
            // Only an answer to the folder waiting for the person: a press
            // that finds nothing waiting leaves the guard as it is.
            if std::mem::take(&mut inbox.use_folder) && lock(&shared.seen).state == SyncState::FolderGone {
                self.settings.seen_format = false;
                self.save_settings();
                self.schedule.nudge(Nudge::Now, now);
            }
            if let Some(how) = inbox.stop {
                let last =
                    matches!(how, Stop::SendingWaiting) && inbox.paused == 0 && self.schedule.owes_write();
                if last && self.transport.is_some() {
                    inbox.in_round = true;
                    drop(inbox);
                    self.round(now);
                    inbox = lock(&shared.inbox);
                    inbox.in_round = false;
                    inbox.rounds += 1;
                }
                inbox.settled = inbox.asked;
                shared.idle.notify_all();
                drop(inbox);
                self.save_unsaved();
                return self.unsaved.then_some(self.settings);
            }
            if inbox.paused == 0 && self.device_backup_due(now) {
                inbox.in_round = true;
                drop(inbox);
                self.device_backup(now);
                lock(&shared.inbox).in_round = false;
                shared.idle.notify_all();
                continue;
            }
            if self.transport.is_none() || inbox.paused > 0 || !self.schedule.due(now) {
                inbox.settled = inbox.asked;
                shared.idle.notify_all();
                let wait = idle_wait(&self.schedule, now, self.transport.is_some() && inbox.paused == 0);
                let (inbox, _) =
                    shared.wake.wait_timeout(inbox, wait).unwrap_or_else(PoisonError::into_inner);
                drop(inbox);
                continue;
            }
            inbox.in_round = true;
            drop(inbox);
            self.round(now);
            self.schedule.ran(now);
            let mut inbox = lock(&shared.inbox);
            inbox.rounds += 1;
            inbox.in_round = false;
            shared.idle.notify_all();
        }
    }

    fn save_settings(&mut self) {
        if !self.settings_read {
            return;
        }
        let saved = self.settings.save(&self.data_dir);
        // Said once, not at every try.
        if let Err(e) = &saved
            && !self.unsaved
        {
            eprintln!("kata: sync settings couldn't be saved: {e}");
        }
        self.unsaved = saved.is_err();
    }

    /// Try again to save settings that couldn't be.
    fn save_unsaved(&mut self) {
        if self.unsaved {
            self.save_settings();
        }
    }

    fn set(&self, f: impl FnOnce(&mut Seen)) {
        f(&mut lock(&self.shared.seen));
    }

    /// One round: its format checks and its sync read the folder the path
    /// names now (one replaced since the last round is used, not refused),
    /// and nothing of the folder is held once it ends.
    fn round(&mut self, now: i64) {
        self.save_unsaved();
        let Some(transport) = self.transport.as_ref() else { return };
        transport.folder().round_begins();
        self.round_in(now);
        if let Some(transport) = self.transport.as_ref() {
            transport.folder().round_ends();
        }
    }

    fn round_in(&mut self, now: i64) {
        let Some(transport) = self.transport.as_mut() else { return };
        // A folder that has held a format and no longer does was emptied
        // or swapped: write nothing until the person says to use it. Right
        // after starting, a provider may list nothing yet, and a listing
        // that fails for a moment says nothing either way: those wait.
        if self.settings.seen_format {
            let gone = match format_there(transport.folder()) {
                Some(true) => None,
                Some(false) if now >= self.grace_until => Some(SyncState::FolderGone),
                Some(false) | None => Some(SyncState::Waiting),
            };
            if let Some(state) = gone {
                self.set(|s| s.state = state);
                return;
            }
        }
        let mark = self.library.change_mark();
        let result = transport.sync(&mut self.library);
        // Changes stored by the round, even one that then stopped, are
        // in the library now: the page reads it again.
        if let (Ok(before), Ok(after)) = (&mark, self.library.change_mark())
            && after > *before
            && let Some(tell) = &self.on_changes
        {
            tell();
        }
        match result {
            Ok(report) => {
                if !self.settings.seen_format && holds_format(transport.folder()) {
                    self.settings.seen_format = true;
                    self.save_settings();
                }
                let late = self.late_rewind(mark.ok());
                self.set(|s| s.late_rewind = late);
                self.set(|s| {
                    s.state = if report.waiting > 0 || report.asking > 0 {
                        SyncState::Waiting
                    } else {
                        SyncState::Synced
                    };
                    s.last_ok_ms = Some(now);
                    s.took_in(&report, now);
                    s.waiting = report.waiting;
                    s.asking = report.asking;
                    if let Some(day) = report.clock_doubt {
                        s.clock_doubt = Some(day.to_string());
                    }
                });
                let ahead = self.clock_ahead(now);
                self.set(|s| s.clock_ahead = ahead);
            }
            Err(e) => {
                let state = classify(&e);
                if state == SyncState::Failed || state == SyncState::DiskFull {
                    eprintln!("kata: a sync round stopped: {e}");
                }
                self.set(|s| {
                    s.state = state;
                    if let Some(report) = e.report() {
                        s.took_in(report, now);
                    }
                });
            }
        }
    }
}

impl Worker {
    /// Kept on this device only, and today's backup not yet looked for.
    fn device_backup_due(&self, now: i64) -> bool {
        self.device_backups.is_some() && self.backed_up_day != Some(now.div_euclid(DAY_MS))
    }

    /// Today's backup, in the library's own folder. One that fails is
    /// tried again the next day; it never stops anything else.
    fn device_backup(&mut self, now: i64) {
        self.backed_up_day = Some(now.div_euclid(DAY_MS));
        if let Some(backups) = self.device_backups.as_mut()
            && let Err(e) = backups.back_up(&mut self.library)
        {
            eprintln!("kata: today's backup couldn't be made: {e}");
        }
    }

    /// Decision 92: the rewind that changes from before it came in on top
    /// of, in this round (stored after `mark`) or an earlier one, while it
    /// is still the latest rewind.
    fn late_rewind(&self, mark: Option<i64>) -> Option<String> {
        if let Some(late) = mark.and_then(|m| self.library.late_for_rewind(m).ok().flatten()) {
            return Some(late);
        }
        let latest = self.library.rewinds().ok()?.pop()?.first_change;
        lock(&self.shared.seen).late_rewind.clone().filter(|said| *said == latest)
    }

    /// Decision 97: the newest change from another device, when it is dated
    /// more than a day after this device's clock. It changes nothing; it is
    /// only said.
    fn clock_ahead(&self, now: i64) -> Option<ClockAhead> {
        let newest = self
            .library
            .newest_change_by_others(&self.mine)
            .map_err(|e| eprintln!("kata: the newest change couldn't be read: {e}"))
            .ok()??;
        let ahead_ms = newest.wall_ms.saturating_sub(now);
        (ahead_ms > AHEAD_MS).then(|| ClockAhead { device: ANOTHER_DEVICE.into(), ahead_ms })
    }
}

/// How far ahead another device's change may be dated before it is said.
pub const AHEAD_MS: i64 = 24 * 60 * 60 * 1000;

/// How another device is named while devices don't name themselves.
pub const ANOTHER_DEVICE: &str = "another device";

/// Whether the folder's top level lists a `format.json`.
fn holds_format(folder: &AnyFolder) -> bool {
    format_there(folder) == Some(true)
}

/// Whether the folder lists its `format.json`: `None` when the listing
/// failed for a reason other than the folder not being there.
fn format_there(folder: &AnyFolder) -> Option<bool> {
    match folder.list("") {
        Ok(listed) => Some(listed.iter().any(|l| l.name == "format.json")),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

fn full(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

/// The state a failed round leaves, from its error. Only folder-relative
/// file names are kept; anything else is a fixed category.
fn classify(e: &SyncError) -> SyncState {
    match e {
        SyncError::NewerFormat(_) => SyncState::NewerKata,
        SyncError::Damaged { file, .. } => SyncState::Damaged { file: file.clone() },
        SyncError::NotDownloaded { file, .. } => SyncState::NotDownloaded { file: file.clone() },
        SyncError::Folder(io) if full(io.kind()) => SyncState::DiskFull,
        SyncError::Folder(io) if io.kind() == ErrorKind::NotFound => SyncState::FolderGone,
        SyncError::Core(CoreError::Io(io)) if full(io.kind()) => SyncState::DiskFull,
        SyncError::Core(core) if core.to_string().contains("database or disk is full") => SyncState::DiskFull,
        _ => SyncState::Failed,
    }
}

/// How long an idle worker waits before looking again, unless woken. One
/// that can't run a round (no folder, or paused) has nothing to hurry for,
/// even with a round owed: a nudge or the pause ending wakes it.
fn idle_wait(schedule: &Schedule, now: i64, can_run: bool) -> Duration {
    if !can_run {
        return LOOK_AGAIN;
    }
    let wait = u64::try_from(schedule.next_ms().saturating_sub(now)).unwrap_or(0).max(1);
    Duration::from_millis(wait).min(LOOK_AGAIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::schedule::Timing;

    #[test]
    fn a_worker_that_cant_run_a_round_waits_a_whole_look_again() {
        // A new schedule owes its opening round now.
        let owed = Schedule::new(Timing::WATCHING, 1_000);
        assert_eq!(idle_wait(&owed, 1_000, false), LOOK_AGAIN, "no folder, or paused: nothing to hurry for");
        assert_eq!(
            idle_wait(&owed, 1_000, true),
            Duration::from_millis(1),
            "a round owed and runnable: at once"
        );
    }
}
