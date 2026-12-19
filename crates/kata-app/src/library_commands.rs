// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page's Sync and backups commands for the open library: rewind (its
//! points, a preview, the rewind itself with progress, and the rewinds
//! done), images no card uses, and export. The export's file is picked in
//! the system's own save panel, never by the page, and no path goes back.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::Serialize;
use tauri::Runtime;

use kata_core::clock::SystemClock;
use kata_sync::folder::LocalFolder;
use tauri::Manager;

use crate::commands::{self, CommandError};
use crate::libraries::{self, BackupInfo, Libraries, LibraryInfo, RestoredLibrary};
use crate::state::Shared;
use crate::sync::app::SyncHandle;
use crate::{Timing, after_own_writes, after_writes};

/// How far the rewind under way has got, for the page to ask.
#[derive(Default)]
pub struct RewindProgress {
    running: AtomicBool,
    done: AtomicU32,
    total: AtomicU32,
}

/// A rewind's progress, as the page is told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

impl RewindProgress {
    fn set(&self, done: u32, total: u32) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    /// The rewind under way's progress, or `None` with none running.
    #[must_use]
    pub fn now(&self) -> Option<Progress> {
        self.running.load(Ordering::Acquire).then(|| Progress {
            done: self.done.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
        })
    }
}

#[tauri::command]
pub async fn rewind_points(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<commands::RewindPointView>, CommandError> {
    after_own_writes(shared, timing, |lib| commands::rewind_points(lib)).await
}

#[tauri::command]
pub async fn rewind_preview(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    point: String,
) -> Result<commands::RewindPreviewView, CommandError> {
    after_own_writes(shared, timing, move |lib| commands::rewind_preview(lib, &point)).await
}

/// Rewinds to `point`, once the writes queued before it are written. Sync
/// holds still meanwhile: a round would wait on the rewind's long write.
#[tauri::command]
pub async fn rewind(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    progress: tauri::State<'_, Arc<RewindProgress>>,
    sync: tauri::State<'_, Arc<crate::sync::app::SyncHandle>>,
    point: String,
) -> Result<commands::RewindReportView, CommandError> {
    let progress = Arc::clone(&progress);
    if progress.running.swap(true, Ordering::AcqRel) {
        return Err(CommandError::Failed { message: "a rewind is already under way".into() });
    }
    progress.set(0, 0);
    let told = Arc::clone(&progress);
    let sync = Arc::clone(&sync);
    let report = after_writes(shared, timing, move |lib| {
        let _still = sync.pause();
        commands::rewind(lib, &point, &|done, total| told.set(done, total))
    })
    .await;
    progress.running.store(false, Ordering::Release);
    report
}

#[tauri::command]
pub async fn rewind_progress(
    progress: tauri::State<'_, Arc<RewindProgress>>,
) -> Result<Option<Progress>, CommandError> {
    Ok(progress.now())
}

/// The rewinds done, newest first, on any device.
#[tauri::command]
pub async fn rewinds(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<commands::RewindView>, CommandError> {
    after_own_writes(shared, timing, |lib| commands::rewinds(lib)).await
}

#[tauri::command]
pub async fn unused_media(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<commands::Unused, CommandError> {
    after_own_writes(shared, timing, |lib| commands::unused(lib)).await
}

/// Removes the images no card uses from this device; the folder lets them
/// go once no device has used them for 30 days. Returns the bytes freed.
#[tauri::command]
pub async fn remove_unused(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<u64, CommandError> {
    after_writes(shared, timing, commands::remove_unused).await
}

/// Exports the library to a file picked in the save panel (Save to Files
/// on the iPhone). Returns the file's name, or `None` if it was cancelled.
#[tauri::command]
pub async fn export_library<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Option<String>, CommandError> {
    #[cfg(target_os = "ios")]
    return save_to_files(app, shared, timing).await;
    #[cfg(not(target_os = "ios"))]
    export_to_picked(app, shared, timing).await
}

/// The iPhone has no save panel: the export is written to a folder of its
/// own, then Files' Save to Files puts a copy where the person chooses
/// (decision 155). The library is free again before Files opens, however
/// long it stays open; the written export goes once Files answers.
#[cfg(target_os = "ios")]
async fn save_to_files<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Option<String>, CommandError> {
    /// Set while an export runs: a page opened again could ask for a
    /// second while the first is still written or still in Files.
    static EXPORTING: AtomicBool = AtomicBool::new(false);
    struct Exporting;
    impl Drop for Exporting {
        fn drop(&mut self) {
            EXPORTING.store(false, Ordering::SeqCst);
        }
    }
    if EXPORTING.swap(true, Ordering::SeqCst) {
        return Err(CommandError::Failed { message: "an export is already under way".into() });
    }
    let exporting = Exporting;
    let staging = app.path().temp_dir().map_err(export_unwritten)?.join("Kata exports");
    // One left by a Kata closed while Files was open; this is the only
    // export running, so nothing here is in use.
    let _ = std::fs::remove_dir_all(&staging);
    let staged = after_own_writes(shared, timing, move |lib| commands::stage_export(lib, &staging)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let saved = app.state::<tauri_plugin_syncfolder::SyncFolder<R>>().export(staged.path());
        // The staged file goes before another export may start.
        drop(staged);
        drop(exporting);
        saved
    })
    .await
    .map_err(export_unwritten)?
    .map_err(|message| CommandError::Failed { message })
}

#[cfg(target_os = "ios")]
fn export_unwritten(error: impl std::fmt::Display) -> CommandError {
    CommandError::Failed { message: format!("the export couldn't be saved: {error}") }
}

#[cfg(not(target_os = "ios"))]
async fn export_to_picked<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Option<String>, CommandError> {
    let picked = tauri::async_runtime::spawn_blocking(move || pick_export(&app))
        .await
        .map_err(|e| CommandError::Failed { message: format!("the save panel closed part way: {e}") })?;
    let Some(path) = picked else { return Ok(None) };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    after_own_writes(shared, timing, move |lib| commands::export_to(lib, &path)).await?;
    Ok(name)
}

#[cfg(target_os = "macos")]
fn pick_export<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    let (send, receive) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(macos::save());
    })
    .ok()?;
    receive.recv().ok().flatten()
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn pick_export<R: Runtime>(_app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
    use objc2_foundation::NSString;

    pub fn save() -> Option<PathBuf> {
        let mtm = MainThreadMarker::new()?;
        let panel = NSSavePanel::savePanel(mtm);
        panel.setCanCreateDirectories(true);
        panel.setNameFieldStringValue(&NSString::from_str("Kata export.jsonl"));
        panel.setMessage(Some(&NSString::from_str(
            "Every card, deck and answer in one file. Kata, or any program, can read it back.",
        )));
        panel.setPrompt(Some(&NSString::from_str("Export")));
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        panel.URL()?.path().map(|p| PathBuf::from(p.to_string()))
    }
}

/// The app's data folder, which holds every library.
fn data_root<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<PathBuf, CommandError> {
    app.path().app_data_dir().map_err(|e| CommandError::Failed { message: format!("no data folder: {e}") })
}

fn backup_folder(sync: &SyncHandle) -> Result<LocalFolder, CommandError> {
    // One that is gone is missing, not empty: nothing here ever makes it.
    sync.backup_root()
        .map(LocalFolder::picked)
        .ok_or_else(|| CommandError::Failed { message: "the library isn't open yet".into() })
}

/// The backups, newest first: the sync folder's, or the open library's own.
#[tauri::command]
pub async fn backups(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<Vec<BackupInfo>, CommandError> {
    let sync = Arc::clone(&sync);
    tauri::async_runtime::spawn_blocking(move || libraries::backups(&backup_folder(&sync)?))
        .await
        .map_err(|e| CommandError::Failed { message: format!("listing the backups stopped part way: {e}") })?
}

/// Restore backup `id` into a library of its own, kept on this device only.
#[tauri::command]
pub async fn restore_backup<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    sync: tauri::State<'_, Arc<SyncHandle>>,
    id: String,
) -> Result<RestoredLibrary, CommandError> {
    let root = data_root(&app)?;
    // Not while a library opens, so the backups and the images it links
    // are read from the library open throughout.
    let one = shared.changing_libraries()?;
    let folder = backup_folder(&sync)?;
    after_own_writes(shared, timing, move |lib| {
        let _one = one;
        Libraries::new(&root).restore(&folder, &id, lib, Box::new(SystemClock))
    })
    .await
}

/// The libraries: the main one, then each restored one.
#[tauri::command]
pub async fn libraries<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<Vec<LibraryInfo>, CommandError> {
    Ok(Libraries::new(&data_root(&app)?).list(shared.open_folder().as_deref()))
}

/// Close the open library and open `id` in its place; the page then
/// reloads, so everything is read from it afresh.
#[tauri::command]
pub async fn open_library<R: Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
    sync: tauri::State<'_, Arc<SyncHandle>>,
    id: String,
) -> Result<(), CommandError> {
    let root = data_root(&app)?;
    let local = app.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir());
    let logs = app.path().app_log_dir().ok();
    let (shared, sync) = (Arc::clone(&shared), Arc::clone(&sync));
    let connections = app.try_state::<Arc<crate::connections::Connections>>().map(|c| Arc::clone(&c));
    let imports = app.try_state::<Arc<crate::import_session::Imports>>().map(|i| Arc::clone(&i));
    tauri::async_runtime::spawn_blocking(move || {
        let with = libraries::OpenWith {
            connections: connections.as_deref(),
            imports: imports.as_deref(),
            ..libraries::OpenWith::default()
        };
        libraries::switch(&shared, &sync, &Libraries::new(&root), &id, &local, logs.as_deref(), &with)
    })
    .await
    .map_err(|e| CommandError::Failed { message: format!("opening the library stopped part way: {e}") })?
}
