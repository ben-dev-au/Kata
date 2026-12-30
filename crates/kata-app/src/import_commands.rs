// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Import screen's commands. A chosen file comes as raw chunks, a
//! dropped one is caught from the window's own drop event, and pasted text
//! as text; each becomes an import the page knows by number. Planning and
//! writing wait for the answers queued before them, as direct writes do.

use std::path::PathBuf;
use std::sync::Arc;

use kata_core::store::Library;
use kata_core::store::media::is_media_name;
use kata_import::Limits;
use kata_import::apply::LibraryAccess;
use tauri::ipc::{InvokeBody, Request};
use tauri::{Manager, Runtime, WindowEvent};

use crate::commands::CommandError;
use crate::import_check::{NotesOf, NotesView};
use crate::import_session::{ImportId, Imports};
use crate::import_table::{CardAsView, CardRowView, TagView};
use crate::import_view::{PlanOptions, PlanView, RunView};
use crate::logging;
use crate::state::Shared;

/// The header a chunk names its import by.
pub const IMPORT_HEADER: &str = "kata-import";

/// The library as an import reaches it: one step at a time, each once the
/// writes queued before it are written.
pub struct AppLibrary(pub Arc<Shared>);

impl LibraryAccess for AppLibrary {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        self.0.write_after_writes(|lib| Ok(f(lib))).map_err(|e| unreached(&e))?
    }
}

/// Why the library couldn't be reached, for an import. Busy only for a
/// queue still writing an earlier change (or Kata quitting), which trying
/// again in a moment can pass; a library that didn't open is lasting. A
/// queue whose head can't be written also reads as busy. The API checks
/// the library and the queue before an import starts, so a tool sees these
/// words only when the queue stops part way through one.
fn unreached(e: &CommandError) -> kata_core::CoreError {
    use std::io::{Error, ErrorKind};
    let error = match e {
        CommandError::Failed { message } => Error::new(ErrorKind::ResourceBusy, message.clone()),
        CommandError::OpenFailed(_) => Error::other(crate::api_backend::LIBRARY_UNOPENED),
        other => Error::other(crate::writes::message(other)),
    };
    kata_core::CoreError::Io(error)
}

/// The imports, kept in the app's cache folder.
pub fn manage<R: Runtime>(app: &tauri::App<R>) {
    let scratch = scratch_folder(app.path().app_cache_dir().ok());
    app.manage(Arc::new(Imports::new(scratch, Limits::DEFAULT)));
}

/// Where imports wait: the cache folder's `import`, else one in a folder of
/// Kata's own in the system's temporary folder, since a start clears it.
fn scratch_folder(cache: Option<PathBuf>) -> PathBuf {
    cache.unwrap_or_else(|| std::env::temp_dir().join("au.ben-dev.kata")).join("import")
}

/// A file dropped on the window waits as an import for the screen to ask.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    if let WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event
        && let Some(imports) = window.try_state::<Arc<Imports>>()
        && let Some(path) = paths.first()
    {
        // Off the window's thread: taking a file in may clear an older import.
        let (imports, path) = (Arc::clone(&imports), path.clone());
        tauri::async_runtime::spawn_blocking(move || imports.drop_path(&path));
    }
}

/// `f` on a thread that may wait. A failure is logged as the command's that
/// made `f`.
async fn blocking<T, F>(shared: &Arc<Shared>, f: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, CommandError> + Send + 'static,
{
    let command = logging::command_of::<F>();
    let answer = tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })
        .flatten();
    shared.logged(command, answer)
}

#[tauri::command]
pub async fn import_begin(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    name: String,
    size: u64,
) -> Result<ImportId, CommandError> {
    let imports = Arc::clone(&imports);
    blocking(&shared, move || imports.begin(&name, size)).await
}

/// A chunk comes as the request's raw body, with its import in a header.
#[tauri::command]
pub async fn import_chunk(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    request: Request<'_>,
) -> Result<(), CommandError> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(CommandError::BadInput { message: "a chunk comes as raw bytes".into() });
    };
    let id = request
        .headers()
        .get(IMPORT_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<ImportId>().ok())
        .ok_or_else(|| CommandError::BadInput { message: "a chunk names its import".into() })?;
    let bytes = bytes.clone();
    let imports = Arc::clone(&imports);
    blocking(&shared, move || imports.chunk(id, &bytes)).await
}

#[tauri::command]
pub async fn import_dropped(
    imports: tauri::State<'_, Arc<Imports>>,
) -> Result<Option<ImportId>, CommandError> {
    Ok(imports.take_dropped())
}

#[tauri::command]
pub async fn import_text(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    text: String,
) -> Result<ImportId, CommandError> {
    let imports = Arc::clone(&imports);
    blocking(&shared, move || imports.text(text)).await
}

#[tauri::command]
pub async fn import_plan(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
    options: PlanOptions,
) -> Result<PlanView, CommandError> {
    let imports = Arc::clone(&imports);
    let library = AppLibrary(Arc::clone(&shared));
    blocking(&shared, move || imports.plan(id, &options, &library)).await
}

/// A page of the cards in one of the table's decks.
#[tauri::command]
pub async fn import_cards(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
    path: Vec<String>,
    from: usize,
    count: usize,
) -> Result<Vec<CardRowView>, CommandError> {
    let imports = Arc::clone(&imports);
    let library = AppLibrary(Arc::clone(&shared));
    blocking(&shared, move || imports.cards(id, &path, from, count, &library)).await
}

/// A page of notes with their fields: a source type's in one deck, or those
/// that lack the same.
#[tauri::command]
pub async fn import_notes(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
    of: NotesOf,
    from: usize,
    count: usize,
) -> Result<NotesView, CommandError> {
    let imports = Arc::clone(&imports);
    blocking(&shared, move || imports.notes(id, &of, from, count)).await
}

/// One card as it will come in, or as it is here when the import leaves it.
#[tauri::command]
pub async fn import_card(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
    path: Vec<String>,
    key: String,
) -> Result<Option<CardAsView>, CommandError> {
    let imports = Arc::clone(&imports);
    let library = AppLibrary(Arc::clone(&shared));
    blocking(&shared, move || imports.card(id, &path, &key, &library)).await
}

/// Every tag on one of the table's rows, for its menu.
#[tauri::command]
pub async fn import_tags(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
    path: Vec<String>,
    card: Option<String>,
) -> Result<Vec<TagView>, CommandError> {
    let imports = Arc::clone(&imports);
    blocking(&shared, move || imports.tags(id, &path, card.as_deref())).await
}

#[tauri::command]
pub async fn import_start(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
    version: u32,
) -> Result<(), CommandError> {
    imports.start(id, version, Arc::new(AppLibrary(Arc::clone(&shared))))
}

#[tauri::command]
pub async fn import_progress(
    imports: tauri::State<'_, Arc<Imports>>,
    id: ImportId,
) -> Result<RunView, CommandError> {
    imports.progress(id)
}

#[tauri::command]
pub async fn import_stop(imports: tauri::State<'_, Arc<Imports>>, id: ImportId) -> Result<(), CommandError> {
    imports.stop(id)
}

#[tauri::command]
pub async fn import_forget(
    imports: tauri::State<'_, Arc<Imports>>,
    shared: tauri::State<'_, Arc<Shared>>,
    id: ImportId,
) -> Result<(), CommandError> {
    let imports = Arc::clone(&imports);
    blocking(&shared, move || {
        imports.forget(id);
        Ok(())
    })
    .await
}

/// A long field's text, kept as a file when it was imported ("Show all").
/// Only `media/<sha-256>.txt` names are read.
#[tauri::command]
pub async fn media_text(shared: tauri::State<'_, Arc<Shared>>, name: String) -> Result<String, CommandError> {
    let library = Arc::clone(&shared);
    blocking(&shared, move || media_text_of(&library, &name)).await
}

/// As [`media_text`].
///
/// # Errors
/// `BadInput` for any other name; `Gone` when the file isn't there.
pub fn media_text_of(shared: &Shared, name: &str) -> Result<String, CommandError> {
    let text = |f: &&str| {
        std::path::Path::new(f).extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) && is_media_name(f)
    };
    let file = name.strip_prefix("media/").filter(text);
    let Some(file) = file else {
        return Err(CommandError::BadInput { message: "only a stored text file can be read".into() });
    };
    let path: Option<PathBuf> = shared.with(|lib| Ok(lib.media_path(file)))?;
    let path = path.ok_or(CommandError::Gone)?;
    std::fs::read_to_string(path).map_err(|e| CommandError::Failed { message: e.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::{FAILURE_LOG, FailureLog};

    #[test]
    fn without_a_cache_folder_imports_go_in_a_folder_of_kata_s_own() {
        let cache = std::path::PathBuf::from("/cache/au.ben-dev.kata");
        assert_eq!(scratch_folder(Some(cache.clone())), cache.join("import"));
        let fallback = scratch_folder(None);
        assert_eq!(fallback, std::env::temp_dir().join("au.ben-dev.kata").join("import"));
    }

    #[test]
    fn an_import_command_that_fails_is_logged_and_a_file_it_cant_read_is_not() {
        let dir = tempfile::tempdir().expect("a folder");
        let shared = Arc::new(Shared::default());
        assert!(shared.failures.set(FailureLog::new(dir.path())).is_ok());
        // A file is where the scratch folder would go.
        std::fs::write(dir.path().join("taken"), "").expect("a file");
        let imports = Arc::new(Imports::new(dir.path().join("taken"), Limits::DEFAULT));
        let begin = |name: &'static str| {
            let imports = Arc::clone(&imports);
            tauri::async_runtime::block_on(blocking(&shared, move || imports.begin(name, 9)))
        };
        assert!(matches!(begin("words.csv"), Err(CommandError::Failed { .. })));
        assert!(matches!(begin("words.docx"), Err(CommandError::Unreadable { .. })));
        let log = std::fs::read_to_string(dir.path().join(FAILURE_LOG)).unwrap_or_default();
        assert_eq!(log.lines().count(), 1, "{log}");
        let named = "command=an_import_command_that_fails_is_logged_and_a_file_it_cant_read_is_not reason=";
        assert!(log.contains(named), "{log}");
    }

    #[test]
    fn only_a_queue_still_writing_reads_as_busy() {
        let stopped = CommandError::Failed { message: "an earlier change is waiting".into() };
        let kata_core::CoreError::Io(busy) = unreached(&stopped) else { panic!("an I/O error") };
        assert_eq!(busy.kind(), std::io::ErrorKind::ResourceBusy);
        // A library that couldn't be opened won't open by trying again.
        let unopened = CommandError::OpenFailed(crate::state::OpenFailed {
            reason: crate::state::OpenFailure::Damaged,
            folder: "/made/up".into(),
        });
        let kata_core::CoreError::Io(lasting) = unreached(&unopened) else { panic!("an I/O error") };
        assert_ne!(lasting.kind(), std::io::ErrorKind::ResourceBusy);
        // Said as every other request through the API says it.
        assert_eq!(lasting.to_string(), crate::api_backend::LIBRARY_UNOPENED);
    }
}
