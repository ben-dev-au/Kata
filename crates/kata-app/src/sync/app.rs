// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync in the running app: the service for the folder chosen, the watch on
//! that folder, and the commands the page calls. The page never sees a
//! path, and never picks the folder itself.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kata_core::clock::SystemClock;
use kata_core::ids::DeviceId;
use kata_core::store::Library;

use super::folder_choice::{FolderChoice, SyncFolder, SyncSettings, Within, followed};
use super::schedule::Timing;
use super::service::{HeldPause, OnChanges, Parts, Picked, SharedClock, SyncService};
use super::status::{SyncState, SyncStatus};

/// What runs while a folder is chosen.
struct Running {
    service: Arc<SyncService>,
    /// The service's share of the handle's pauses, while any is held.
    held: Option<HeldPause>,
    /// The sync folder, to watch once it is there if it wasn't at start.
    root: Option<PathBuf>,
    /// Dropped with the service, which ends the watch.
    watch: Option<Watch>,
    /// The library it runs for with the kept folder out of reach, if so.
    out_of_reach: Option<PathBuf>,
}

/// A kept bookmark made a folder again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub path: PathBuf,
    /// A new bookmark to keep, when the old one had gone stale.
    pub fresh: Option<Vec<u8>>,
}

/// Turns the iPhone's kept bookmark back into its folder, holding access
/// to it while Kata runs: the plugin on the iPhone, made up in tests.
pub trait Bookmarks: Send + Sync {
    /// # Errors
    /// The folder is gone, or the bookmark can't be read.
    fn resolve(&self, bookmark: &[u8]) -> std::io::Result<Resolved>;
}

/// Sync for the app's one library.
#[derive(Default)]
pub struct SyncHandle {
    running: Mutex<Option<Running>>,
    /// The app's data folder, holding the library file and `sync.json`.
    data_dir: Mutex<Option<PathBuf>>,
    study_writer: Mutex<Option<DeviceId>>,
    /// The folder sync uses, with a kept bookmark's resolved this run.
    folder: Mutex<Option<SyncFolder>>,
    bookmarks: Mutex<Option<Arc<dyn Bookmarks>>>,
    /// Told when a round brings changes in.
    on_changes: Mutex<Option<OnChanges>>,
    /// The kept bookmark couldn't be resolved: tried again whenever Kata
    /// comes to the front.
    unreachable: Mutex<bool>,
    /// The choice kept in `sync.json` couldn't be read: sync runs on the
    /// device alone, and it is read again whenever Kata comes to the front.
    unread: Mutex<bool>,
    /// Services started, for tests.
    started: std::sync::atomic::AtomicU64,
    /// Pauses held through the handle. A service started while any is
    /// held starts held too. Taken before `running` wherever both are.
    pauses: Mutex<u32>,
    /// Held while sync is started from the kept choice or a new choice is
    /// kept, so one never lands half way through the other (an old
    /// bookmark tried again as a new folder is picked). Taken first.
    lifecycle: Mutex<()>,
}

/// Sync held still through the handle, across any restart, until dropped.
pub struct SyncPause {
    handle: Arc<SyncHandle>,
}

impl Drop for SyncPause {
    fn drop(&mut self) {
        let mut pauses = lock(&self.handle.pauses);
        *pauses -= 1;
        if *pauses == 0 {
            let held = lock(&self.handle.running).as_mut().and_then(|r| r.held.take());
            drop(held);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SyncHandle {
    /// Tell `on_changes` after each round that brings changes in, from the
    /// next start on.
    pub fn tell_changes_with(&self, on_changes: OnChanges) {
        *lock(&self.on_changes) = Some(on_changes);
    }

    /// How bookmarks are resolved, on the iPhone.
    pub fn bookmarks(&self, bookmarks: Arc<dyn Bookmarks>) {
        *lock(&self.bookmarks) = Some(bookmarks);
    }

    /// Before the library opens: where it lives, so a command asking about
    /// sync (the first launch's, say) never finds it unknown.
    pub fn will_open(&self, data_dir: &Path) {
        *lock(&self.data_dir) = Some(data_dir.to_path_buf());
    }

    /// Once the library is open: remember where it lives and which writer
    /// study uses, and start syncing if a folder was chosen before.
    pub fn opened(&self, data_dir: &Path, study_writer: DeviceId) {
        let _turn = lock(&self.lifecycle);
        self.opened_in_turn(data_dir, study_writer);
    }

    /// As [`SyncHandle::opened`], `lifecycle` held.
    fn opened_in_turn(&self, data_dir: &Path, study_writer: DeviceId) {
        *lock(&self.unread) = false;
        *lock(&self.data_dir) = Some(data_dir.to_path_buf());
        *lock(&self.study_writer) = Some(study_writer);
        match SyncSettings::load(data_dir) {
            Ok(settings) => match &settings.choice {
                Some(FolderChoice::Path(path)) => {
                    self.start(Some(SyncFolder::kept(path, &settings)));
                }
                Some(FolderChoice::Bookmark(bookmark)) => match self.resolve(data_dir, bookmark) {
                    Some(path) => self.start(Some(SyncFolder::kept(&path, &settings))),
                    None => self.start_unreachable(),
                },
                // No folder: the day's backup still runs, in the library's own folder.
                _ => self.start(None),
            },
            Err(e) => {
                eprintln!("kata: sync settings couldn't be read: {e}");
                self.start(None);
                *lock(&self.unread) = true;
            }
        }
    }

    /// Read the kept choice again and start as it says: a bookmark syncs if
    /// its folder can now be reached, and stays missing (tried again later)
    /// if not; a choice that still can't be read is read again later. In
    /// the turn a library switch takes, so it starts sync on the library
    /// open by then, never on one switched away from.
    fn resume(&self) {
        let _turn = lock(&self.lifecycle);
        self.resume_in_turn();
    }

    /// As [`SyncHandle::resume`], `lifecycle` held.
    fn resume_in_turn(&self) {
        let (Some(data_dir), Some(writer)) = (self.data_dir(), self.study_writer()) else { return };
        self.opened_in_turn(&data_dir, writer);
    }

    /// Whether the kept choice is to be tried again, which it then is.
    fn take_retry(&self) -> bool {
        let unreachable = std::mem::take(&mut *lock(&self.unreachable));
        std::mem::take(&mut *lock(&self.unread)) || unreachable
    }

    /// The folder a kept bookmark leads to, keeping a fresh bookmark when
    /// the old one had gone stale. `None` when it can't be reached.
    fn resolve(&self, data_dir: &Path, bookmark: &[u8]) -> Option<PathBuf> {
        let bookmarks = lock(&self.bookmarks).clone()?;
        let resolved = bookmarks
            .resolve(bookmark)
            .map_err(|e| eprintln!("kata: the sync folder can't be reached: {e}"))
            .ok()?;
        if let Some(fresh) = resolved.fresh
            && let Err(e) = keep_fresh(data_dir, fresh)
        {
            eprintln!("kata: the sync folder's new bookmark couldn't be kept: {e}");
        }
        Some(resolved.path)
    }

    /// The writer study uses, which the service answers for.
    #[must_use]
    pub fn study_writer(&self) -> Option<DeviceId> {
        *lock(&self.study_writer)
    }

    /// The open library's folder, holding its file and `sync.json`.
    #[must_use]
    pub fn data_dir(&self) -> Option<PathBuf> {
        lock(&self.data_dir).clone()
    }

    /// Where the backups are: the sync folder's, or with none chosen, the
    /// open library's own folder's.
    #[must_use]
    pub fn backup_root(&self) -> Option<PathBuf> {
        let data_dir = self.data_dir()?;
        // The folder sync uses now: with none (on this device only, or one
        // that can't be reached or read), the library's own.
        Some(lock(&self.folder).as_ref().map_or(data_dir, |f| f.root().to_path_buf()))
    }

    /// Until a round has run. For tests, which must not guess at timing.
    #[doc(hidden)]
    pub fn settle(&self) {
        if let Some(s) = self.service() {
            s.settle();
        }
    }

    /// Whether a service runs: syncing, or backing up on this device only.
    #[must_use]
    pub fn running(&self) -> bool {
        self.service().is_some()
    }

    fn service(&self) -> Option<Arc<SyncService>> {
        lock(&self.running).as_ref().map(|r| Arc::clone(&r.service))
    }

    /// A write happened.
    pub fn poke(&self) {
        if let Some(s) = self.service() {
            s.poke();
        }
    }

    /// The window came to the front, or went to the back.
    pub fn focus(&self, front: bool) {
        if front && self.take_retry() {
            self.resume();
        }
        if front {
            self.watch_if_back();
        }
        if let Some(s) = self.service() {
            if front { s.focus() } else { s.blur() }
        }
    }

    /// A sync folder missing at start (a drive not yet mounted) is watched
    /// once it is there. The folder is looked at outside the lock, and only
    /// where folders can be watched at all.
    fn watch_if_back(&self) {
        if !CAN_WATCH {
            return;
        }
        let unwatched = lock(&self.running)
            .as_ref()
            .filter(|r| r.watch.is_none())
            .and_then(|r| r.root.clone().map(|root| (root, Arc::clone(&r.service))));
        let Some((root, service)) = unwatched else { return };
        if !root.is_dir() {
            return;
        }
        let mut running = lock(&self.running);
        if let Some(r) = running.as_mut()
            && r.watch.is_none()
            && Arc::ptr_eq(&r.service, &service)
        {
            r.watch = watch(&root, &r.service);
        }
    }

    /// Hold sync still: the round in hand finishes, and none starts until
    /// the pause is let go, in this service or any started meanwhile.
    #[must_use]
    pub fn pause(self: &Arc<Self>) -> SyncPause {
        let mut pauses = lock(&self.pauses);
        *pauses += 1;
        if *pauses == 1
            && let Some(service) = self.service()
        {
            let held = service.hold();
            if let Some(r) = lock(&self.running).as_mut()
                && Arc::ptr_eq(&r.service, &service)
            {
                r.held = Some(held);
            }
        }
        drop(pauses);
        SyncPause { handle: Arc::clone(self) }
    }

    /// `parts` started, held still if a pause is out; kept as the running
    /// service with `root` and its watch.
    fn run(&self, parts: Parts, root: Option<PathBuf>) {
        self.started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let out_of_reach =
            parts.folder.as_ref().filter(|picked| picked.unreachable).map(|_| parts.data_dir.clone());
        let pauses = lock(&self.pauses);
        let (service, held) = if *pauses > 0 {
            let (service, held) = SyncService::start_held(parts);
            (service, Some(held))
        } else {
            (Arc::new(SyncService::start(parts)), None)
        };
        let watch = root.as_ref().and_then(|root| watch(root, &service));
        *lock(&self.running) = Some(Running { service, held, root, watch, out_of_reach });
        drop(pauses);
    }

    /// How many services have started. For tests.
    #[doc(hidden)]
    #[must_use]
    pub fn services_started(&self) -> u64 {
        self.started.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// "Sync now".
    pub fn now(&self) {
        if let Some(s) = self.service() {
            s.now();
        }
    }

    /// As [`SyncHandle::use_folder`], pressed on a page that showed the
    /// library in `asked` (`None`: pressed while none was open, mid-switch):
    /// nothing unless that is the one open, checked in the turn a switch
    /// takes.
    ///
    /// # Errors
    /// The folder couldn't be reached or made again: nothing has changed.
    pub fn use_folder_for(&self, asked: Option<&Path>) -> std::io::Result<()> {
        self.use_folder_as(Asked::Page(asked))
    }

    /// "Use this folder", though it looks new.
    ///
    /// # Errors
    /// The folder couldn't be reached or made again: nothing has changed.
    pub fn use_folder(&self) -> std::io::Result<()> {
        self.use_folder_as(Asked::Any)
    }

    fn use_folder_as(&self, asked: Asked<'_>) -> std::io::Result<()> {
        let _turn = lock(&self.lifecycle);
        if !self.still_open(asked) {
            return Ok(());
        }
        // A kept bookmark that can't be reached isn't a folder that looks
        // new: try it again, keeping the guard for when it comes back.
        if self.take_retry() {
            self.resume_in_turn();
            if *lock(&self.unreachable) || *lock(&self.unread) {
                return Err(std::io::Error::other("the sync folder still can't be reached"));
            }
        } else if let Some(gone) = self.gone_folder() {
            return self.choose_again(&gone);
        } else if let Some(s) = self.service() {
            s.use_this_folder();
        }
        Ok(())
    }

    /// The sync folder in use, while it is said to be missing and isn't there.
    fn gone_folder(&self) -> Option<SyncFolder> {
        if self.status().state != SyncState::FolderGone {
            return None;
        }
        // Let go before looking, which can be slow.
        let folder = lock(&self.folder).clone();
        folder.filter(|folder| !folder.root().is_dir())
    }

    /// Choose `gone` afresh, as the person said to use it though it is
    /// missing. `lifecycle` held. Nothing is kept until the folder is there:
    /// one whose drive is away keeps its name and its guard for when it is
    /// back. One that is there is used even if that can't be kept, which the
    /// service then tries again.
    fn choose_again(&self, gone: &SyncFolder) -> std::io::Result<()> {
        let Some(data_dir) = self.data_dir() else { return Ok(()) };
        let again = gone.made_again()?;
        // Stopped first, as its thread saves `sync.json` too.
        self.stop();
        let mut unsaved = None;
        let kept = SyncSettings::load(&data_dir).and_then(|mut settings| {
            settings.seen_format = false;
            settings.within = again.within();
            settings.save(&data_dir).inspect_err(|_| unsaved = Some(settings))
        });
        if let Err(e) = kept {
            eprintln!("kata: the sync folder's new choice couldn't be kept: {e}");
        }
        self.start_with(Some(again), unsaved);
        Ok(())
    }

    /// Whether the sync folder is watched for changes.
    #[must_use]
    pub fn watching(&self) -> bool {
        lock(&self.running).as_ref().is_some_and(|r| r.watch.is_some())
    }

    /// How sync stands.
    #[must_use]
    pub fn status(&self) -> SyncStatus {
        match self.service() {
            Some(s) => s.status(),
            None => SyncStatus::off(),
        }
    }

    /// Start syncing through `folder`, or with none only backing up each day
    /// into the data folder, stopping any earlier service first.
    fn start(&self, folder: Option<SyncFolder>) {
        self.start_with(folder, None);
    }

    /// As [`SyncHandle::start`], by settings that couldn't be saved, if any,
    /// rather than the older ones kept.
    fn start_with(&self, folder: Option<SyncFolder>, unsaved: Option<SyncSettings>) {
        self.stop();
        // Started as the choice says: nothing left to try again.
        *lock(&self.unreachable) = false;
        *lock(&self.unread) = false;
        (*lock(&self.folder)).clone_from(&folder);
        let (Some(data_dir), Some(writer)) = (lock(&self.data_dir).clone(), *lock(&self.study_writer)) else {
            return;
        };
        let root = folder.as_ref().map(|folder| folder.root().to_path_buf());
        // Only inside a folder that is there: the one it goes in, deleted
        // meanwhile, is reported missing.
        if let Some(root) = &root
            && folder.as_ref().is_some_and(SyncFolder::to_be_made)
            && let Err(e) = std::fs::create_dir(root)
            && !matches!(e.kind(), std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotFound)
        {
            eprintln!("kata: the sync folder couldn't be made: {e}");
        }
        let library = match Library::open(&data_dir.join(crate::state::LIBRARY_FILE), Box::new(SystemClock)) {
            Ok(library) => library,
            Err(e) => {
                eprintln!("kata: sync couldn't open the library: {e}");
                return;
            }
        };
        let parts = Parts {
            library,
            folder: folder.map(|folder| Picked {
                folder: Box::new(folder.files()),
                name: folder.name(),
                may_lag: true,
                unreachable: false,
            }),
            data_dir,
            unsaved,
            study_writer: Some(writer),
            timing: timing_for(CAN_WATCH),
            clock: SharedClock(Arc::new(SystemClock)),
            on_changes: lock(&self.on_changes).clone(),
        };
        self.run(parts, root);
    }

    /// The kept folder can't be reached: say it's missing, and keep the
    /// choice so it can come back.
    fn start_unreachable(&self) {
        *lock(&self.folder) = None;
        *lock(&self.unreachable) = true;
        *lock(&self.unread) = false;
        // Already running so for this library (tried again on a return to
        // Kata): it goes on, rather than stopping and starting for nothing.
        let data_dir = lock(&self.data_dir).clone();
        if data_dir.is_some() && lock(&self.running).as_ref().is_some_and(|r| r.out_of_reach == data_dir) {
            return;
        }
        self.stop();
        let (Some(data_dir), Some(writer)) = (lock(&self.data_dir).clone(), *lock(&self.study_writer)) else {
            return;
        };
        let library = match Library::open(&data_dir.join(crate::state::LIBRARY_FILE), Box::new(SystemClock)) {
            Ok(library) => library,
            Err(e) => {
                eprintln!("kata: sync couldn't open the library: {e}");
                return;
            }
        };
        let parts = Parts {
            library,
            folder: Some(Picked {
                folder: Box::new(Unreachable),
                name: "the sync folder".to_string(),
                may_lag: false,
                unreachable: true,
            }),
            data_dir,
            unsaved: None,
            study_writer: Some(writer),
            timing: timing_for(CAN_WATCH),
            clock: SharedClock(Arc::new(SystemClock)),
            on_changes: lock(&self.on_changes).clone(),
        };
        self.run(parts, None);
    }

    /// Whether the library a change was asked for is the one open now.
    fn still_open(&self, asked: Asked<'_>) -> bool {
        match asked {
            Asked::Any => true,
            Asked::Page(page) => lock(&self.data_dir).as_deref() == page,
        }
    }

    /// The library is let go (another opens in its place): sync stops and
    /// forgets it, in the turn the rest take, so nothing (a return to Kata
    /// trying the choice again, a choice made) starts sync on it again
    /// before the next one opens.
    pub fn closing(&self) {
        let _turn = lock(&self.lifecycle);
        self.stop();
        *lock(&self.data_dir) = None;
        *lock(&self.study_writer) = None;
        *lock(&self.folder) = None;
        *lock(&self.unreachable) = false;
        *lock(&self.unread) = false;
    }

    /// Stops the service: the round in hand finishes first. Never holds the
    /// lock while waiting, so a write telling sync never waits on a round.
    pub fn stop(&self) {
        self.stop_unsaved();
    }

    /// As [`SyncHandle::stop`], giving back settings the service used but
    /// couldn't save.
    fn stop_unsaved(&self) -> Option<SyncSettings> {
        let running = lock(&self.running).take()?;
        running.service.stop_unsaved()
    }

    /// Stops the service on quitting: a write still waiting goes out in
    /// one last round first.
    pub fn finish(&self) {
        let running = lock(&self.running).take();
        if let Some(running) = running {
            running.service.finish();
        }
    }

    /// As [`SyncHandle::choose`], for a page that asked about the library
    /// in `asked` (refused if another has opened since).
    ///
    /// # Errors
    /// The choice couldn't be kept.
    pub fn choose_for(&self, asked: Option<&Path>, folder: &Path) -> std::io::Result<()> {
        self.keep_path(folder, Asked::Page(asked))
    }

    /// As [`SyncHandle::choose_bookmark`], for a page that asked about the
    /// library in `asked`.
    ///
    /// # Errors
    /// The choice couldn't be kept.
    pub fn choose_bookmark_for(
        &self,
        asked: Option<&Path>,
        bookmark: Vec<u8>,
        path: &Path,
    ) -> std::io::Result<()> {
        self.keep(FolderChoice::Bookmark(bookmark), Some(SyncFolder::picked(path)), Asked::Page(asked))
    }

    /// As [`SyncHandle::device_only`], for a page that asked about the
    /// library in `asked`.
    ///
    /// # Errors
    /// The choice couldn't be kept.
    pub fn device_only_for(&self, asked: Option<&Path>) -> std::io::Result<()> {
        self.keep(FolderChoice::DeviceOnly, None, Asked::Page(asked))
    }

    /// Sync through `folder` from now on.
    ///
    /// # Errors
    /// The choice couldn't be kept.
    pub fn choose(&self, folder: &Path) -> std::io::Result<()> {
        self.keep_path(folder, Asked::Any)
    }

    /// Sync through the folder the iPhone's picker gave, kept as its
    /// bookmark; `path` is where it is now.
    ///
    /// # Errors
    /// The choice couldn't be kept.
    pub fn choose_bookmark(&self, bookmark: Vec<u8>, path: &Path) -> std::io::Result<()> {
        self.keep(FolderChoice::Bookmark(bookmark), Some(SyncFolder::picked(path)), Asked::Any)
    }

    /// Keep the library on this device only.
    ///
    /// # Errors
    /// The choice couldn't be kept.
    pub fn device_only(&self) -> std::io::Result<()> {
        self.keep(FolderChoice::DeviceOnly, None, Asked::Any)
    }

    /// As [`SyncHandle::keep`], for a folder on the Mac's own file system.
    fn keep_path(&self, folder: &Path, asked: Asked<'_>) -> std::io::Result<()> {
        let folder = followed(folder)?;
        let picked = SyncFolder::picked(&folder);
        self.keep(FolderChoice::Path(folder), Some(picked), asked)
    }

    /// Keep `choice`, then sync through `folder`. A choice that can't be
    /// kept changes nothing: sync goes on as it was. One a page asked for
    /// is refused unless the library it named is the one open (a switch
    /// while the picker was up), in the turn a switch takes.
    fn keep(
        &self,
        choice: FolderChoice,
        folder: Option<SyncFolder>,
        asked: Asked<'_>,
    ) -> std::io::Result<()> {
        let _turn = lock(&self.lifecycle);
        if !self.still_open(asked) {
            return Err(another_opened());
        }
        let Some(data_dir) = lock(&self.data_dir).clone() else { return Ok(()) };
        let before = lock(&self.folder).clone();
        let unreachable = *lock(&self.unreachable);
        let unread = *lock(&self.unread);
        // Stopped first: its thread saves `sync.json` too, and must not
        // write the old folder back over the new choice.
        let unsaved = self.stop_unsaved();
        if let Err(e) = save_choice(&data_dir, choice, folder.as_ref()) {
            if unreachable {
                self.start_unreachable();
            } else {
                self.start_with(before, unsaved);
            }
            // Still to be read again, as before.
            *lock(&self.unread) = unread;
            return Err(e);
        }
        self.start(folder);
        Ok(())
    }
}

/// The same folder's new bookmark: still known to hold a format.
fn keep_fresh(data_dir: &Path, fresh: Vec<u8>) -> std::io::Result<()> {
    let mut settings = SyncSettings::load(data_dir)?;
    settings.choice = Some(FolderChoice::Bookmark(fresh));
    settings.save(data_dir)
}

fn save_choice(data_dir: &Path, choice: FolderChoice, folder: Option<&SyncFolder>) -> std::io::Result<()> {
    let mut settings = SyncSettings::load(data_dir)?;
    settings.choose(choice);
    settings.within = folder.map_or_else(Within::default, SyncFolder::within);
    settings.save(data_dir)
}

#[cfg(desktop)]
type Watch = notify::RecommendedWatcher;
/// The iPhone's folder watch is the plugin's (or a check every 5 s while
/// in front), not this one.
#[cfg(mobile)]
type Watch = ();

/// Whether this platform can watch the sync folder for changes.
const CAN_WATCH: bool = cfg!(desktop);

/// A folder that can't be watched is checked every 5 s while Kata is in
/// front, so another device's changes still arrive within seconds.
fn timing_for(can_watch: bool) -> Timing {
    if can_watch { Timing::WATCHING } else { Timing::POLLING }
}

#[cfg(mobile)]
fn watch(_root: &Path, _service: &Arc<SyncService>) -> Option<Watch> {
    None
}

/// Watch the sync folder: any change starts a round soon. A watch that
/// can't be made leaves the safety round every 60 s.
#[cfg(desktop)]
fn watch(root: &Path, service: &Arc<SyncService>) -> Option<Watch> {
    use notify::Watcher as _;
    let told = Arc::downgrade(service);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok()
            && let Some(service) = told.upgrade()
        {
            service.folder_changed();
        }
    })
    .map_err(|e| eprintln!("kata: the sync folder can't be watched: {e}"))
    .ok()?;
    watcher
        .watch(root, notify::RecursiveMode::Recursive)
        .map_err(|e| eprintln!("kata: the sync folder can't be watched: {e}"))
        .ok()?;
    Some(watcher)
}

/// The system's own folder picker, on the main thread. `None` when the
/// person cancels.
#[cfg(target_os = "macos")]
pub fn pick_folder<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    let (send, receive) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(macos::pick());
    })
    .ok()?;
    receive.recv().ok().flatten()
}

#[cfg(not(target_os = "macos"))]
pub fn pick_folder<R: tauri::Runtime>(_app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::NSString;

    pub fn pick() -> Option<PathBuf> {
        let mtm = MainThreadMarker::new()?;
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setCanCreateDirectories(true);
        panel.setAllowsMultipleSelection(false);
        panel.setMessage(Some(&NSString::from_str(
            "Choose a folder your devices share, such as iCloud Drive. Kata makes its own folder there, called Kata, or uses the one already there.",
        )));
        panel.setPrompt(Some(&NSString::from_str("Sync here")));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URLs().firstObject()?;
        url.path().map(|p| PathBuf::from(p.to_string()))
    }
}

/// The kept folder that can't be reached this run: every step finds it
/// missing, so sync says so until another folder is chosen.
struct Unreachable;

impl Unreachable {
    fn missing<T>() -> std::io::Result<T> {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "the sync folder can't be reached"))
    }
}

impl kata_sync::folder::Folder for Unreachable {
    fn round_begins(&self) {}
    fn round_ends(&self) {}
    fn list(&self, _dir: &str) -> std::io::Result<Vec<kata_sync::folder::Listed>> {
        Self::missing()
    }
    fn request(&self, _path: &str) -> std::io::Result<()> {
        Self::missing()
    }
    fn read(&self, _path: &str, _limit: u64) -> std::io::Result<Vec<u8>> {
        Self::missing()
    }
    fn create(&self, _path: &str, _bytes: &[u8]) -> std::io::Result<()> {
        Self::missing()
    }
    fn remove(&self, _path: &str) -> std::io::Result<()> {
        Self::missing()
    }
    fn remove_dir(&self, _dir: &str) -> std::io::Result<()> {
        Self::missing()
    }
    fn place(&self) -> String {
        "the sync folder".to_string()
    }
}

/// Which library a change was asked for.
#[derive(Clone, Copy)]
enum Asked<'a> {
    /// Whichever is open: the app's own calls, and tests.
    Any,
    /// The one a page showed; `None` when none was open (mid-switch).
    Page(Option<&'a Path>),
}

/// A choice for a library that isn't open any more.
fn another_opened() -> std::io::Error {
    std::io::Error::other("another library opened meanwhile, so nothing changed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_cant_be_watched_is_polled() {
        assert_eq!(timing_for(false), Timing::POLLING);
        assert_eq!(timing_for(true), Timing::WATCHING);
    }
}
