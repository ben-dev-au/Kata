// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata app: a Tauri window over the core. It holds no product logic;
//! each command calls `kata-core`.

pub mod api_backend;
pub mod app_quit;
pub use kata_commands as commands;
pub mod connections;
pub mod data_folder;
pub use kata_commands::drafts;
mod editor_commands;
pub mod formatter_store;
mod handlers;
pub mod import_check;
mod import_commands;
pub mod import_session;
pub mod import_table;
pub mod import_view;
pub mod launch;
pub mod libraries;
mod library_commands;
pub mod logging;
pub mod media_scheme;
pub use kata_api::names;
pub mod navigation;
#[cfg(debug_assertions)]
mod queue_test;
pub mod quitting;
pub mod rustfmt;
pub mod state;
pub mod sync;
mod sync_commands;
pub mod unsaved;
pub mod writes;

use std::sync::Arc;

use kata_core::answer::Accents;
use kata_core::model::{Grade, StudyMode};
use kata_core::store::{Archived, BrowsePage, CollectionSummary, DeleteCounts, Deleted, StudyPage};
use tauri::Manager;

use crate::commands::{
    AppInfo, BrowseInput, CardView, CommandError, PromptInput, ScopeInput, StudyInput, TypedVerdict,
};
use crate::launch::{Launch, Mark};
use crate::logging::{FailureLog, SteadyClock};
use crate::quitting::QuitStep;
use crate::state::Shared;
use crate::unsaved::Notice;
use crate::writes::{Queued, Unsaved, WriteState};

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
    run_on_library(shared, timing, Order::Now, f).await
}

/// As [`on_library`], once the writes queued before it are written, and
/// the writes kept from last time: for the reads that offer cards to
/// answer.
async fn after_writes<T: Send + 'static>(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    f: impl FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    run_on_library(shared, timing, Order::AfterWrites, f).await
}

/// As [`after_writes`], for opening card `id` to edit: the answers an open
/// without the data folder to itself couldn't write don't hold it up.
async fn reading_to_edit<T: Send + 'static>(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    f: impl FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    run_on_library(shared, timing, Order::ReadingToEdit(id), f).await
}

/// As [`on_library`], once the writes queued before it are written, but
/// not those kept from last time: for the reads that only show the
/// library, which the page reads again once those are written.
async fn after_own_writes<T: Send + 'static>(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    f: impl FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    run_on_library(shared, timing, Order::AfterOwnWrites, f).await
}

/// As [`after_writes`], for the editor's direct writes, which must follow
/// its queued ones: refused if they still can't be written.
async fn write_after_writes<T: Send + 'static>(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    f: impl FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    run_on_library(shared, timing, Order::WriteAfterWrites, f).await
}

/// When a command runs against the write queue.
enum Order {
    Now,
    AfterOwnWrites,
    AfterWrites,
    /// Opening the card it names to edit.
    ReadingToEdit(String),
    WriteAfterWrites,
}

async fn run_on_library<T, F>(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    order: Order,
    f: F,
) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce(&mut kata_core::store::Library) -> Result<T, CommandError> + Send + 'static,
{
    let command = logging::command_of::<F>();
    let failures = Arc::clone(&shared);
    let shared = Arc::clone(&shared);
    // The library open as it is asked for, and only that one. Noted as the
    // command starts here, a moment after the page sends it: a switch takes
    // far longer than that gap.
    let era = shared.era();
    let checking = Arc::clone(&shared);
    let f = move |lib: &mut kata_core::store::Library| {
        checking.same_era(era)?;
        f(lib)
    };
    let answer = tauri::async_runtime::spawn_blocking(move || match order {
        Order::Now => shared.with(f),
        Order::AfterOwnWrites => shared.after_own_writes(f),
        Order::AfterWrites => shared.after_writes(f),
        Order::ReadingToEdit(id) => shared.reading_to_edit(&id, f),
        Order::WriteAfterWrites => shared.write_after_writes(f),
    })
    .await
    .map_err(|e| CommandError::Failed { message: e.to_string() })?;
    timing.mark(Mark::FirstAnswer);
    if let (Err(error), Some(log)) = (&answer, failures.failures.get()) {
        log.note(command, error);
    }
    answer
}

#[tauri::command]
fn app_info() -> AppInfo {
    commands::app_info()
}

#[tauri::command]
async fn hidden_decks(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    day: commands::DayInput,
) -> Result<Vec<kata_core::store::DeckSummary>, CommandError> {
    after_own_writes(shared, timing, move |lib| commands::hidden_decks(lib, &day)).await
}

#[tauri::command]
async fn decks(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    day: commands::DayInput,
) -> Result<commands::DeckList, CommandError> {
    after_own_writes(shared, timing, move |lib| commands::decks(lib, &day)).await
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
    after_own_writes(shared, timing, move |lib| commands::browse(lib, query, after.as_deref(), limit)).await
}

#[tauri::command]
async fn browse_at(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    query: BrowseInput,
    index: u32,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    after_own_writes(shared, timing, move |lib| commands::browse_at(lib, query, index, limit)).await
}

#[tauri::command]
async fn tags_used(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    deck: Option<String>,
) -> Result<Vec<String>, CommandError> {
    after_own_writes(shared, timing, move |lib| commands::tags_used(lib, deck.as_deref())).await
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
async fn rename_collection(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    name: String,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::rename_collection(lib, &id, &name)).await
}

#[tauri::command]
async fn move_decks(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
    parent: Option<String>,
    collection: Option<String>,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| {
        commands::move_decks(lib, &ids, parent.as_deref(), collection.as_deref())
    })
    .await
}

#[tauri::command]
async fn move_decks_to_new(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
    name: String,
) -> Result<String, CommandError> {
    on_library(shared, timing, move |lib| commands::move_decks_to_new(lib, &ids, &name)).await
}

#[tauri::command]
async fn archive_decks(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::archive_decks(lib, &ids)).await
}

#[tauri::command]
async fn set_archived(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    kind: String,
    id: String,
    archived: bool,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::set_archived(lib, &kind, &id, archived)).await
}

#[tauri::command]
async fn delete_counts(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
) -> Result<DeleteCounts, CommandError> {
    on_library(shared, timing, move |lib| commands::delete_counts(lib, &ids)).await
}

#[tauri::command]
async fn delete_decks(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
) -> Result<DeleteCounts, CommandError> {
    on_library(shared, timing, move |lib| commands::delete_decks(lib, &ids)).await
}

#[tauri::command]
async fn collection_counts(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
) -> Result<DeleteCounts, CommandError> {
    on_library(shared, timing, move |lib| commands::collection_counts(lib, &id)).await
}

#[tauri::command]
async fn delete_collection(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    keep_decks: bool,
) -> Result<DeleteCounts, CommandError> {
    on_library(shared, timing, move |lib| commands::delete_collection(lib, &id, keep_decks)).await
}

#[tauri::command]
async fn archived(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<Archived>, CommandError> {
    on_library(shared, timing, move |lib| commands::archived(lib)).await
}

#[tauri::command]
async fn recently_deleted(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<Deleted>, CommandError> {
    on_library(shared, timing, move |lib| commands::recently_deleted(lib)).await
}

#[tauri::command]
async fn restore_deleted(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    kind: String,
    id: String,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::restore_deleted(lib, &kind, &id)).await
}

#[tauri::command]
async fn draft_counts(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<kata_core::store::DraftCounts, CommandError> {
    after_own_writes(shared, timing, |lib| drafts::draft_counts(lib)).await
}

#[tauri::command]
async fn draft_ids(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<Vec<String>, CommandError> {
    after_own_writes(shared, timing, |lib| drafts::draft_ids(lib)).await
}

#[tauri::command]
async fn draft_cards(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
) -> Result<Vec<drafts::DraftCard>, CommandError> {
    after_own_writes(shared, timing, move |lib| drafts::draft_cards(lib, &ids)).await
}

#[tauri::command]
async fn keep_cards(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
    shown: std::collections::HashMap<String, String>,
) -> Result<kata_core::store::KeepCounts, CommandError> {
    write_after_writes(shared, timing, move |lib| drafts::keep_cards(lib, &ids, &shown)).await
}

#[tauri::command]
async fn discard_cards(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    ids: Vec<String>,
    shown: std::collections::HashMap<String, String>,
) -> Result<kata_core::store::KeepCounts, CommandError> {
    write_after_writes(shared, timing, move |lib| drafts::discard_cards(lib, &ids, &shown)).await
}

#[tauri::command]
async fn study(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    query: StudyInput,
    after: Option<String>,
    limit: u32,
) -> Result<StudyPage, CommandError> {
    after_writes(shared, timing, move |lib| commands::study(lib, &query, after.as_deref(), limit)).await
}

/// What today offers, once queued writes have landed.
#[tauri::command]
async fn today(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    day: commands::DayInput,
) -> Result<kata_core::store::Today, CommandError> {
    after_writes(shared, timing, move |lib| commands::today(lib, &day)).await
}

/// Catching up on the user's day, once queued writes have landed.
#[tauri::command]
async fn catching_up(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    day: commands::DayInput,
) -> Result<Option<u32>, CommandError> {
    after_writes(shared, timing, move |lib| commands::catching_up(lib, &day)).await
}

/// What the Stats screen shows on the user's day, once this session's
/// queued writes have landed.
#[tauri::command]
async fn stats(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    day: commands::DayInput,
) -> Result<kata_core::store::StatsView, CommandError> {
    after_own_writes(shared, timing, move |lib| commands::stats(lib, &day)).await
}

/// The workload settings, once this session's queued writes have landed.
#[tauri::command]
async fn workload(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
) -> Result<commands::WorkloadView, CommandError> {
    after_own_writes(shared, timing, |lib| commands::workload(lib)).await
}

#[tauri::command]
async fn set_setting(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    name: String,
    value: String,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::set_setting(lib, &name, &value)).await
}

#[tauri::command]
async fn set_deck_course(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    deck: String,
    assessments: Option<Vec<String>>,
    nice: Option<bool>,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::set_deck_course(lib, &deck, assessments, nice)).await
}

/// Queue an answer; it is written behind the page.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its arguments by value")]
fn review(
    shared: tauri::State<'_, Arc<Shared>>,
    prompt: PromptInput,
    grade: Grade,
    mode: StudyMode,
    duration_ms: u32,
) -> Result<Queued, CommandError> {
    shared.review_later(&prompt, grade, mode, duration_ms).map(|ticket| Queued { ticket })
}

/// Queue undoing the answer `ticket` names.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its arguments by value")]
fn retract(shared: tauri::State<'_, Arc<Shared>>, ticket: String) -> Result<(), CommandError> {
    shared.retract_later(&ticket)
}

/// Run a wait on the queue on a worker thread, never the main one.
async fn waiting<T: Send + 'static>(
    shared: &Arc<Shared>,
    f: impl FnOnce(&Shared) -> T + Send + 'static,
) -> Result<T, CommandError> {
    let shared = Arc::clone(shared);
    tauri::async_runtime::spawn_blocking(move || f(&shared))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })
}

/// How long the page waits on the queue before it hears how it stands.
const SETTLE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

/// Once no answer is left to write, a write has failed, or 5 s have passed.
#[tauri::command]
async fn settle_writes(shared: tauri::State<'_, Arc<Shared>>) -> Result<WriteState, CommandError> {
    waiting(&shared, |shared| shared.settle_writes(SETTLE_PATIENCE)).await
}

/// Try the failed write again.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its state by value")]
fn retry_writes(shared: tauri::State<'_, Arc<Shared>>) {
    shared.retry_writes();
}

/// Once the library is open: what writing the writes kept from quitting
/// last time found, for the page to tell, each once.
#[tauri::command]
async fn opening_notices(shared: tauri::State<'_, Arc<Shared>>) -> Result<Vec<Notice>, CommandError> {
    waiting(&shared, Shared::opening_notices).await?
}

/// Once the writes kept from quitting last time that opening couldn't
/// write are written: what writing them found, for the page to tell, each
/// once.
#[tauri::command]
async fn kept_written(shared: tauri::State<'_, Arc<Shared>>) -> Result<Vec<Notice>, CommandError> {
    waiting(&shared, Shared::kept_written).await
}

/// Once a quit is held with writes still to save: what is left.
#[tauri::command]
async fn quit_held(shared: tauri::State<'_, Arc<Shared>>) -> Result<Unsaved, CommandError> {
    waiting(&shared, Shared::quit_held).await
}

/// The quit is held: try what is left again. `None` once it is all
/// written, and the app goes.
#[tauri::command]
async fn retry_quit<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<Option<Unsaved>, CommandError> {
    Ok(match waiting(&shared, Shared::retry_quit).await? {
        QuitStep::Go => {
            app.exit(0);
            None
        }
        QuitStep::Held(left) => Some(left),
        QuitStep::Busy => Some(shared.unsaved()),
    })
}

/// The quit is held: keep what is left for the next open, and go.
#[tauri::command]
async fn quit_anyway<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    shared: tauri::State<'_, Arc<Shared>>,
) -> Result<(), CommandError> {
    waiting(&shared, Shared::quit_anyway).await??;
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn check_typed(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    prompt: PromptInput,
    given: String,
    accents: Accents,
) -> Result<TypedVerdict, CommandError> {
    on_library(shared, timing, move |lib| commands::check_typed(lib, &prompt, &given, accents)).await
}

#[tauri::command]
async fn next_due(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    scope: ScopeInput,
    day: commands::DayInput,
) -> Result<Option<commands::NextDue>, CommandError> {
    on_library(shared, timing, move |lib| commands::next_due(lib, &scope, &day)).await
}

/// The webview's report that its first screen has painted. Only the first
/// counts; it carries nothing from the webview.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its state by value")]
fn launched(timing: tauri::State<'_, Timing>) {
    timing.mark(Mark::FirstPaint);
}

/// Open the library on a background thread, so the window shows at once,
/// and give it a steady clock and the render log. A debug build started
/// with `--queue-test <folder>` opens a library there instead.
fn open_in_background(app: &tauri::App, shared: &Arc<Shared>, timing: Timing) {
    #[cfg(debug_assertions)]
    let test_folder = queue_test::folder();
    #[cfg(not(debug_assertions))]
    let test_folder: Option<std::path::PathBuf> = None;
    let testing = test_folder.is_some();
    // The library open last: the main one, or a backup restored into a
    // library of its own.
    let root = test_folder.or_else(|| app.path().app_data_dir().ok());
    let folder = root
        .as_deref()
        .map(|root| if testing { root.to_path_buf() } else { libraries::Libraries::new(root).open_folder() });
    let logs = app.path().app_log_dir().ok();
    // Taken before the thread starts, so even a thread that never runs
    // settles the library when it is dropped.
    let opener = shared.opener();
    // Held before anything is queued, so a quit while opening keeps what
    // is left; another Kata holding it has the library open already.
    // Locked on this machine's own disk too, so a disk that takes no
    // locks still keeps a second Kata here out.
    let local = app.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir());
    let held = folder.as_deref().map(|folder| shared.hold_folder(folder, &local)).transpose();
    // Only the Kata holding the library clears what an import cut short
    // left; a second one would clear the first's files mid-import.
    let holds = matches!(held, Ok(Some(())));
    if holds && let Some(imports) = app.try_state::<Arc<import_session::Imports>>() {
        imports.clear_left();
    }
    // Only the Kata holding the main library listens for other apps.
    connections::manage(app, shared, root.as_deref(), holds && folder == root);
    let replaying = Arc::clone(shared);
    let sync = (!testing).then(|| Arc::clone(app.state::<Arc<sync::app::SyncHandle>>().inner()));
    if let Some(sync) = &sync {
        let window = Arc::clone(app.state::<Arc<api_backend::Window>>().inner());
        sync.tell_changes_with(Arc::new(move || window.changed()));
    }
    let data_dir = folder.clone();
    if let (Some(sync), Some(data_dir)) = (&sync, &data_dir) {
        sync.will_open(data_dir);
    }
    // Opening at launch is a change to the libraries like a switch: none
    // begins until it is open and syncing. A fresh Shared has none under way.
    let opening = shared.changing_libraries().ok();
    std::thread::spawn(move || {
        let _opening = opening;
        // A `kata` command begun with Kata closed finishes first.
        if holds && let Some(folder) = folder.as_deref() {
            replaying.wait_for_commands(folder);
        }
        let library = held.and_then(|_| state::open_in(folder.as_deref(), logs.as_deref())).map(|mut lib| {
            // Writes kept from quitting anyway go first, before anything
            // else reads or writes the library.
            replaying.replay_kept(&mut lib);
            lib
        });
        opener.finish(library);
        timing.mark(Mark::LibraryOpen);
        if let (Some(sync), Some(data_dir)) = (sync, data_dir) {
            start_sync(&replaying, &sync, &data_dir);
        }
    });
    #[cfg(debug_assertions)]
    if testing {
        queue_test::start(shared);
    }
    #[cfg(not(debug_assertions))]
    let _ = testing;
}

/// Once the library is open: tell sync of each write, and start it on the
/// folder chosen before, on its own handle.
pub(crate) fn start_sync(
    shared: &Arc<Shared>,
    sync: &Arc<sync::app::SyncHandle>,
    data_dir: &std::path::Path,
) {
    let told = Arc::downgrade(sync);
    let writer = shared.with(|lib| {
        lib.on_write(Box::new(move || {
            if let Some(sync) = told.upgrade() {
                sync.poke();
            }
        }));
        Ok(lib.device())
    });
    if let Ok(writer) = writer {
        sync.opened(data_dir, writer);
    }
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
    let shared_at_exit = Arc::clone(&shared);
    let shared_at_close = Arc::clone(&shared);
    #[cfg(desktop)]
    let shared_at_menu = Arc::clone(&shared);
    let sync = Arc::new(sync::app::SyncHandle::default());
    let sync_at_exit = Arc::clone(&sync);
    #[cfg(target_os = "ios")]
    let sync_at_setup = Arc::clone(&sync);
    let builder = media_scheme::register(tauri::Builder::default(), &shared);
    #[cfg(target_os = "ios")]
    let builder = builder.plugin(tauri_plugin_syncfolder::init());
    #[cfg(target_os = "macos")]
    let builder = builder.menu(app_quit::menu);
    #[cfg(desktop)]
    let builder =
        builder.on_menu_event(move |app, event| app_quit::on_menu_event(&shared_at_menu, app, &event));
    builder
        .plugin(navigation::guard())
        .manage(Arc::clone(&shared))
        .manage(sync)
        .manage(Arc::new(library_commands::RewindProgress::default()))
        .on_window_event(move |window, event| {
            import_commands::on_window_event(window, event);
            sync_commands::on_window_event(window, event);
            app_quit::on_window_event(&shared_at_close, window, event);
        })
        .setup(move |app| {
            let timing = Timing(
                app.path()
                    .app_log_dir()
                    .ok()
                    .filter(|logs| std::fs::create_dir_all(logs).is_ok())
                    .map(|logs| Arc::new(Launch::new(Box::new(started), &logs))),
            );
            app.manage(timing.clone());
            if let Some(logs) = app.path().app_log_dir().ok().filter(|logs| logs.is_dir()) {
                let _ = shared.failures.set(FailureLog::new(&logs));
            }
            // Before the library opens, so a kept folder can be reached.
            #[cfg(target_os = "ios")]
            sync_at_setup.bookmarks(Arc::new(sync::ios::IosBookmarks(app.handle().clone())));
            import_commands::manage(app);
            open_in_background(app, &shared, timing);
            Ok(())
        })
        .invoke_handler(handlers::handlers())
        .build(context())
        .expect("the app builds")
        .run(move |app, event| {
            if let tauri::RunEvent::Exit = event {
                leave(app, &shared_at_exit);
                // After the writes are settled, so the last round carries them.
                sync_at_exit.finish();
            }
        });
}

/// Going without the close (the system quitting the app): other apps'
/// requests under way are answered first, and no more are taken; then
/// what is still queued is written, or kept for the next open.
fn leave<R: tauri::Runtime>(app: &tauri::AppHandle<R>, shared: &Shared) {
    if let Some(connections) = app.try_state::<Arc<connections::Connections>>() {
        connections.stop();
    }
    shared.leave();
}

/// The app's config, icons and capabilities, built in. Made in one place:
/// on macOS it embeds the bundle's Info.plist, which a crate may do once.
fn context<R: tauri::Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}
