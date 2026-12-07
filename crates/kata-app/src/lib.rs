// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata app: a Tauri window over the core. It holds no product logic;
//! each command calls `kata-core`.

pub mod commands;
pub mod launch;
pub mod logging;
pub mod names;
pub mod navigation;
pub mod state;

use std::sync::Arc;

use kata_core::store::{BrowsePage, CollectionSummary, DeckSummary};
use tauri::Manager;

use crate::commands::{AppInfo, BrowseInput, CardView, CommandError};
use crate::launch::{Launch, Mark};
use crate::logging::SteadyClock;
use crate::state::Shared;

include!("commands_list.rs");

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
    day_start: i64,
) -> Result<Vec<DeckSummary>, CommandError> {
    on_library(shared, timing, move |lib| commands::decks(lib, day_start)).await
}

#[tauri::command]
async fn collections(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<CollectionSummary>, CommandError> {
    on_library(shared, timing, |lib| commands::collections(lib)).await
}

#[tauri::command]
async fn browse(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    query: BrowseInput,
    after: Option<String>,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    on_library(shared, timing, move |lib| commands::browse(lib, query, after.as_deref(), limit)).await
}

#[tauri::command]
async fn browse_at(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    query: BrowseInput,
    index: u32,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    on_library(shared, timing, move |lib| commands::browse_at(lib, query, index, limit)).await
}

#[tauri::command]
async fn card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
) -> Result<Option<CardView>, CommandError> {
    on_library(shared, timing, move |lib| commands::card(lib, &id)).await
}

#[tauri::command]
async fn create_deck(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    name: String,
    collection: Option<String>,
) -> Result<String, CommandError> {
    on_library(shared, timing, move |lib| commands::create_deck(lib, &name, collection.as_deref())).await
}

#[tauri::command]
async fn create_collection(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    name: String,
) -> Result<String, CommandError> {
    on_library(shared, timing, move |lib| commands::create_collection(lib, &name)).await
}

#[tauri::command]
async fn rename_deck(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    name: String,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::rename_deck(lib, &id, &name)).await
}

#[tauri::command]
async fn move_deck(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    collection: Option<String>,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::move_deck(lib, &id, collection.as_deref())).await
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
fn open_in_background(app: &tauri::App, shared: &Arc<Shared>, timing: Timing) {
    let folder = app.path().app_data_dir().ok();
    let logs = app.path().app_log_dir().ok();
    // Taken before the thread starts, so even a thread that never runs
    // settles the library when it is dropped.
    let opener = shared.opener();
    std::thread::spawn(move || {
        opener.finish(state::open_in(folder.as_deref(), logs.as_deref()));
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
            open_in_background(app, &shared, timing);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            decks,
            collections,
            browse,
            browse_at,
            card,
            create_deck,
            create_collection,
            rename_deck,
            move_deck,
            launched
        ])
        .run(tauri::generate_context!())
        .expect("the app runs");
}
