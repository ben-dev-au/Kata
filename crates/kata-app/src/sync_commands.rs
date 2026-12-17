// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page's sync commands. The folder is picked here, in the system's own
//! picker, never by the page, and no path goes back to it.

use std::sync::Arc;

use tauri::{Manager, Runtime, WindowEvent};

use crate::commands::CommandError;
use crate::sync::app::{SyncHandle, pick_folder};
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
    blocking(move || {
        if let Some(folder) = pick_folder(&app) {
            sync.choose(&folder);
        }
        sync.status()
    })
    .await
}

#[tauri::command]
pub async fn sync_device_only(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<SyncStatus, CommandError> {
    let sync = Arc::clone(&sync);
    blocking(move || {
        sync.device_only();
        sync.status()
    })
    .await
}

#[tauri::command]
pub async fn sync_now(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<(), CommandError> {
    sync.now();
    Ok(())
}

#[tauri::command]
pub async fn sync_use_folder(sync: tauri::State<'_, Arc<SyncHandle>>) -> Result<(), CommandError> {
    sync.use_folder();
    Ok(())
}

/// The window coming to the front runs a round; going to the back slows
/// the folder watch.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    if let WindowEvent::Focused(front) = event
        && let Some(sync) = window.try_state::<Arc<SyncHandle>>()
    {
        sync.focus(*front);
    }
}
