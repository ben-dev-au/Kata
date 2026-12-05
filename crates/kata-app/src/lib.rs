// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata app: a Tauri window over the core. It holds no product logic;
//! each command calls `kata-core`.

pub mod commands;
pub mod logging;
pub mod navigation;
pub mod state;

use std::sync::Arc;

use kata_core::store::{CollectionSummary, DeckSummary};
use tauri::Manager;

use crate::commands::{AppInfo, CommandError};
use crate::state::{OpenFailed, OpenFailure, Shared};

include!("commands_list.rs");

/// The library's file name in the app's data folder.
const LIBRARY_FILE: &str = "library.kata";

/// Run `f` on the library on a worker thread, so the webview never waits
/// on the main thread.
async fn on_library<T: Send + 'static>(
    shared: tauri::State<'_, Arc<Shared>>,
    f: impl FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    let shared = Arc::clone(&shared);
    tauri::async_runtime::spawn_blocking(move || shared.with(f))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?
}

#[tauri::command]
fn app_info() -> AppInfo {
    commands::app_info()
}

#[tauri::command]
async fn decks(shared: tauri::State<'_, Arc<Shared>>) -> Result<Vec<DeckSummary>, CommandError> {
    on_library(shared, |lib| commands::decks(lib)).await
}

#[tauri::command]
async fn collections(shared: tauri::State<'_, Arc<Shared>>) -> Result<Vec<CollectionSummary>, CommandError> {
    on_library(shared, |lib| commands::collections(lib)).await
}

/// Open the library on a background thread, so the window shows at once,
/// and give it a steady clock and the render log.
fn open_in_background(app: &tauri::App, shared: Arc<Shared>) {
    let folder = app.path().app_data_dir();
    let logs = app.path().app_log_dir();
    std::thread::spawn(move || {
        let result = match folder {
            Ok(folder) => match std::fs::create_dir_all(&folder) {
                Ok(()) => state::open_library(&folder.join(LIBRARY_FILE)).map(|mut lib| {
                    if let Ok(logs) = &logs {
                        logging::attach(&mut lib, logs);
                    }
                    lib
                }),
                Err(_) => Err(OpenFailed { reason: OpenFailure::Disk, folder: folder.display().to_string() }),
            },
            Err(_) => Err(OpenFailed { reason: OpenFailure::Disk, folder: String::new() }),
        };
        shared.opened(result);
    });
}

/// Start the app and run until its window closes.
///
/// # Panics
///
/// If the window can't be made (no display, a broken bundle).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shared = Arc::new(Shared::default());
    tauri::Builder::default()
        .plugin(navigation::guard())
        .manage(Arc::clone(&shared))
        .setup(move |app| {
            open_in_background(app, shared);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info, decks, collections])
        .run(tauri::generate_context!())
        .expect("the app runs");
}
