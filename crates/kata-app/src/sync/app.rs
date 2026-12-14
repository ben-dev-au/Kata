// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync in the running app: the service for the folder chosen, the watch on
//! that folder, and the commands the page calls. The page never sees a
//! path, and never picks the folder itself.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kata_core::clock::SystemClock;
use kata_core::ids::DeviceId;
use kata_core::store::Library;
use kata_sync::folder::LocalFolder;

use super::folder_choice::{FolderChoice, SyncSettings, display_name};
use super::schedule::Timing;
use super::service::{Parts, Picked, SharedClock, SyncService};
use super::status::SyncStatus;

/// The sync folder's own top folder, inside the one chosen.
const ROOT: &str = "Kata";

/// What runs while a folder is chosen.
struct Running {
    service: Arc<SyncService>,
    /// Dropped with the service, which ends the watch.
    _watch: Option<Watch>,
}

/// Sync for the app's one library.
pub struct SyncHandle {
    running: Mutex<Option<Running>>,
    /// The app's data folder, holding the library file and `sync.json`.
    data_dir: Mutex<Option<PathBuf>>,
    study_writer: Mutex<Option<DeviceId>>,
}

impl Default for SyncHandle {
    fn default() -> Self {
        SyncHandle { running: Mutex::new(None), data_dir: Mutex::new(None), study_writer: Mutex::new(None) }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SyncHandle {
    /// Before the library opens: where it lives, so a command asking about
    /// sync (the first launch's, say) never finds it unknown.
    pub fn will_open(&self, data_dir: &Path) {
        *lock(&self.data_dir) = Some(data_dir.to_path_buf());
    }

    /// Once the library is open: remember where it lives and which writer
    /// study uses, and start syncing if a folder was chosen before.
    pub fn opened(&self, data_dir: &Path, study_writer: DeviceId) {
        *lock(&self.data_dir) = Some(data_dir.to_path_buf());
        *lock(&self.study_writer) = Some(study_writer);
        match SyncSettings::load(data_dir) {
            Ok(settings) => match settings.choice {
                Some(FolderChoice::Path(path)) => self.start(Some(&path)),
                // No folder: the day's backup still runs, in the library's own folder.
                _ => self.start(None),
            },
            Err(e) => {
                eprintln!("kata: sync settings couldn't be read: {e}");
                self.start(None);
            }
        }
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
        match SyncSettings::load(&data_dir).ok().and_then(|s| s.choice) {
            Some(FolderChoice::Path(folder)) => Some(folder.join(ROOT)),
            _ => Some(data_dir),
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
        if let Some(s) = self.service() {
            if front { s.focus() } else { s.blur() }
        }
    }

    /// "Sync now".
    pub fn now(&self) {
        if let Some(s) = self.service() {
            s.now();
        }
    }

    /// "Use this folder", though it looks new.
    pub fn use_folder(&self) {
        if let Some(s) = self.service() {
            s.use_this_folder();
        }
    }

    /// How sync stands.
    #[must_use]
    pub fn status(&self) -> SyncStatus {
        match self.service() {
            Some(s) => s.status(),
            None => SyncStatus::off(),
        }
    }

    /// Start syncing through `folder` (the one chosen; its `Kata` folder
    /// inside is the sync folder), or with none only backing up each day
    /// into the data folder, stopping any earlier service first.
    fn start(&self, folder: Option<&Path>) {
        self.stop();
        let (Some(data_dir), Some(writer)) = (lock(&self.data_dir).clone(), *lock(&self.study_writer)) else {
            return;
        };
        let root = folder.map(|folder| folder.join(ROOT));
        if let Some(root) = &root
            && let Err(e) = std::fs::create_dir_all(root)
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
        let service = Arc::new(SyncService::start(Parts {
            library,
            folder: root.as_ref().zip(folder).map(|(root, folder)| Picked {
                folder: Box::new(LocalFolder::new(root.clone())),
                name: display_name(folder),
            }),
            data_dir,
            study_writer: Some(writer),
            timing: Timing::WATCHING,
            clock: SharedClock(Arc::new(SystemClock)),
        }));
        let watch = root.as_ref().and_then(|root| watch(root, &service));
        *lock(&self.running) = Some(Running { service, _watch: watch });
    }

    /// Stops the service: the round in hand finishes first. Never holds the
    /// lock while waiting, so a write telling sync never waits on a round.
    pub fn stop(&self) {
        let running = lock(&self.running).take();
        if let Some(running) = running {
            running.service.stop();
        }
    }

    /// Sync through `folder` from now on.
    pub fn choose(&self, folder: &Path) {
        // Stopped first: its thread saves `sync.json` too, and must not
        // write the old folder back over the new choice.
        self.stop();
        let Some(data_dir) = lock(&self.data_dir).clone() else { return };
        if let Err(e) = save_choice(&data_dir, FolderChoice::Path(folder.to_path_buf())) {
            eprintln!("kata: the sync folder couldn't be kept: {e}");
        }
        self.start(Some(folder));
    }

    /// Keep the library on this device only.
    pub fn device_only(&self) {
        self.stop();
        let Some(data_dir) = lock(&self.data_dir).clone() else { return };
        if let Err(e) = save_choice(&data_dir, FolderChoice::DeviceOnly) {
            eprintln!("kata: the choice couldn't be kept: {e}");
        }
        self.start(None);
    }
}

fn save_choice(data_dir: &Path, choice: FolderChoice) -> std::io::Result<()> {
    let mut settings = SyncSettings::load(data_dir)?;
    settings.choose(choice);
    settings.save(data_dir)
}

#[cfg(desktop)]
type Watch = notify::RecommendedWatcher;
/// The iPhone's folder watch is the plugin's (or a check every 5 s while
/// in front), not this one.
#[cfg(mobile)]
type Watch = ();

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
            "Choose a folder your devices share, such as one in iCloud Drive. Kata keeps its sync files in a folder called Kata inside it.",
        )));
        panel.setPrompt(Some(&NSString::from_str("Sync here")));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URLs().firstObject()?;
        url.path().map(|p| PathBuf::from(p.to_string()))
    }
}
