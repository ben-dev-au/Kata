// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page's sync commands. The folder is picked here, in the system's own
//! picker, never by the page, and no path goes back to it.

use std::sync::Arc;

use tauri::{Manager, Runtime, WindowEvent};

use crate::commands::CommandError;
use crate::state::Shared;
use crate::sync::app::SyncHandle;
#[cfg(not(target_os = "ios"))]
use crate::sync::app::pick_folder;
#[cfg(not(target_os = "ios"))]
use crate::sync::folder_choice::icloud_drive;
use crate::sync::folder_choice::{SyncSettings, first_launch as is_first_launch};
use crate::sync::status::SyncStatus;

/// Run blocking work (stopping a round, the picker) off the command thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::Failed { message: format!("sync stopped part way: {e}") })
}

#[tauri::command]
pub async fn sync_status(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<SyncStatus, CommandError> {
    Ok(sync.status())
}

#[tauri::command]
pub async fn sync_choose<R: Runtime>(
    app: tauri::AppHandle<R>,
    sync: tauri::State<'_, Arc<SyncHandle>>,
) -> Result<SyncStatus, CommandError> {
    let sync = Arc::clone(&sync);
    // The library asked about: a folder picked once another has opened
    // in its place is kept for neither.
    let asked = sync.data_dir();
    blocking(move || choose_picked(&app, &sync, asked.as_deref()).map(|()| sync.status()))
        .await?
        .map_err(|e| not_kept(&e))
}

/// A choice that couldn't be kept: sync goes on as it was.
fn not_kept(e: &std::io::Error) -> CommandError {
    CommandError::Failed { message: format!("the sync choice couldn't be kept: {e}") }
}

/// The folder the person picks, kept: on the Mac by its path.
#[cfg(not(target_os = "ios"))]
fn choose_picked<R: Runtime>(
    app: &tauri::AppHandle<R>,
    sync: &SyncHandle,
    asked: Option<&std::path::Path>,
) -> std::io::Result<()> {
    match pick_folder(app) {
        Some(folder) => sync.choose_for(asked, &folder),
        None => Ok(()),
    }
}

/// The folder the person picks in Files, kept as its bookmark.
#[cfg(target_os = "ios")]
fn choose_picked<R: Runtime>(
    app: &tauri::AppHandle<R>,
    sync: &SyncHandle,
    asked: Option<&std::path::Path>,
) -> std::io::Result<()> {
    match crate::sync::ios::pick(app)? {
        Some(picked) => sync.choose_bookmark_for(asked, picked.bookmark, &picked.path),
        None => Ok(()),
    }
}

/// Decision 70: whether to ask where the cards live (no choice kept and
/// nothing in the library yet).
#[tauri::command]
pub async fn first_launch(
    shared: tauri::State<'_, Arc<Shared>>,
    sync: tauri::State<'_, Arc<SyncHandle>>,
) -> Result<bool, CommandError> {
    // No data folder: a test library, which never asks.
    let Some(data_dir) = sync.data_dir() else { return Ok(false) };
    // Read, never made here: sync starting makes the file.
    let choice = SyncSettings::kept_choice(&data_dir)
        .map_err(|e| CommandError::Failed { message: format!("the sync settings couldn't be read: {e}") })?;
    shared.with(|lib| is_first_launch(choice.as_ref(), lib).map_err(CommandError::from))
}

/// Sync through iCloud Drive, in a folder called Kata inside it. `None`
/// when iCloud Drive is off on this Mac. The iPhone can't reach iCloud
/// Drive without the paid membership's entitlement, so the person picks it
/// in Files; closing the picker gives the status with no folder.
#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn sync_icloud<R: Runtime>(
    app: tauri::AppHandle<R>,
    sync: tauri::State<'_, Arc<SyncHandle>>,
) -> Result<Option<SyncStatus>, CommandError> {
    sync_choose(app, sync).await.map(Some)
}

/// Sync through iCloud Drive, in a folder called Kata inside it. `None`
/// when iCloud Drive is off on this Mac.
#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn sync_icloud<R: Runtime>(
    app: tauri::AppHandle<R>,
    sync: tauri::State<'_, Arc<SyncHandle>>,
) -> Result<Option<SyncStatus>, CommandError> {
    let home = app.path().home_dir().ok();
    let sync = Arc::clone(&sync);
    let asked = sync.data_dir();
    blocking(move || {
        let Some(drive) = home.as_deref().and_then(icloud_drive) else { return Ok(None) };
        sync.choose_for(asked.as_deref(), &drive)?;
        Ok(Some(sync.status()))
    })
    .await?
    .map_err(|e| not_kept(&e))
}

#[tauri::command]
pub async fn sync_device_only(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<SyncStatus, CommandError> {
    let sync = Arc::clone(&sync);
    let asked = sync.data_dir();
    blocking(move || sync.device_only_for(asked.as_deref()).map(|()| sync.status()))
        .await?
        .map_err(|e| not_kept(&e))
}

#[tauri::command]
pub async fn sync_now(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<(), CommandError> {
    sync.now();
    Ok(())
}

#[tauri::command]
pub async fn sync_use_folder(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<(), CommandError> {
    let sync = Arc::clone(&sync);
    let asked = sync.data_dir();
    blocking(move || sync.use_folder_for(asked.as_deref())).await
}

/// The window coming to the front runs a round; going to the back slows
/// the folder watch.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    if let WindowEvent::Focused(front) = event
        && let Some(sync) = window.try_state::<Arc<SyncHandle>>()
    {
        sync.focus(*front);
        if *front {
            let sync = Arc::clone(&sync);
            tauri::async_runtime::spawn_blocking(move || sync.look_again());
        }
    }
}
