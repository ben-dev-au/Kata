// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata app: a Tauri window over the core. It holds no product logic;
//! each command calls `kata-core`.

pub mod commands;
pub mod launch;
pub mod logging;
pub mod navigation;
pub mod state;

use std::sync::Arc;

use kata_core::store::{CollectionSummary, DeckSummary};
use tauri::Manager;

use crate::commands::{AppInfo, CommandError};
use crate::launch::{Launch, Mark};
use crate::logging::SteadyClock;
use crate::state::{OpenFailed, OpenFailure, Shared};

include!("commands_list.rs");

/// The library's file name in the app's data folder.
const LIBRARY_FILE: &str = "library.kata";

/// This launch's timing, where there is a log folder to write it to.
#[derive(Clone, Default)]
struct Timing(Option<Arc<Launch>>);

impl Timing {
    fn mark(&self, mark: Mark) {
        if let Some(launch) = &self.0 {
            launch.mark(mark);
        }
    }
}

/// Run `f` on the library on a worker thread, so the webview never waits
/// on the main thread.
async fn on_library<T: Send + 'static>(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    f: impl FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    let shared = Arc::clone(&shared);
    let answer = tauri::async_runtime::spawn_blocking(move || shared.with(f))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?;
    timing.mark(Mark::FirstAnswer);
    answer
}

#[tauri::command]
fn app_info() -> AppInfo {
    commands::app_info()
}

#[tauri::command]
async fn decks(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<DeckSummary>, CommandError> {
    on_library(shared, timing, |lib| commands::decks(lib)).await
}

#[tauri::command]
async fn collections(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<CollectionSummary>, CommandError> {
    on_library(shared, timing, |lib| commands::collections(lib)).await
}

/// The webview's report that its first screen has painted. Only the first
/// counts; it carries nothing from the webview.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its state by value")]
fn launched(timing: tauri::State<'_, Timing>) {
    timing.mark(Mark::FirstPaint);
}

/// Open the library on a background thread, so the window shows at once,
/// and give it a steady clock and the render log.
fn open_in_background(app: &tauri::App, shared: Arc<Shared>, timing: Timing) {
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
        timing.mark(Mark::LibraryOpen);
    });
}

/// Start the app and run until its window closes.
///
/// # Panics
///
/// If the window can't be made (no display, a broken bundle).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let started = SteadyClock::default();
    let shared = Arc::new(Shared::default());
    tauri::Builder::default()
        .plugin(navigation::guard())
        .manage(Arc::clone(&shared))
        .setup(move |app| {
            let timing = Timing(
                app.path()
                    .app_log_dir()
                    .ok()
                    .filter(|logs| std::fs::create_dir_all(logs).is_ok())
                    .map(|logs| Arc::new(Launch::new(Box::new(started), &logs))),
            );
            app.manage(timing.clone());
            open_in_background(app, shared, timing);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info, decks, collections, launched])
        .run(tauri::generate_context!())
        .expect("the app runs");
}
