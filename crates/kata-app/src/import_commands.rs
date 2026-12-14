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
use crate::import_session::{ImportId, Imports};
use crate::import_view::{PlanOptions, PlanView, RunView};
use crate::state::Shared;

/// The header a chunk names its import by.
pub const IMPORT_HEADER: &str = "kata-import";

/// The library as an import reaches it: one step at a time, each once the
/// writes queued before it are written.
pub struct AppLibrary(pub Arc<Shared>);

impl LibraryAccess for AppLibrary {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        self.0
            .write_after_writes(|lib| Ok(f(lib)))
            .map_err(|e| kata_core::CoreError::Io(std::io::Error::other(crate::writes::message(&e))))?
    }
}

/// The imports, kept in the app's cache folder.
pub fn manage<R: Runtime>(app: &tauri::App<R>) {
    let scratch = app.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir()).join("import");
    app.manage(Arc::new(Imports::new(scratch, Limits::DEFAULT)));
}

/// A file dropped on the window waits as an import for the screen to ask.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    if let WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event
        && let Some(imports) = window.try_state::<Arc<Imports>>()
        && let Some(path) = paths.first()
    {
        imports.drop_path(path);
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?
}

#[tauri::command]
pub async fn import_begin(
    imports: tauri::State<'_, Arc<Imports>>,
    name: String,
    size: u64,
) -> Result<ImportId, CommandError> {
    imports.begin(&name, size)
}

/// A chunk comes as the request's raw body, with its import in a header.
#[tauri::command]
pub async fn import_chunk(
    imports: tauri::State<'_, Arc<Imports>>,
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
    blocking(move || imports.chunk(id, &bytes)).await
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
    text: String,
) -> Result<ImportId, CommandError> {
    imports.text(text)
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
    blocking(move || imports.plan(id, &options, &library)).await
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
    id: ImportId,
) -> Result<(), CommandError> {
    let imports = Arc::clone(&imports);
    blocking(move || {
        imports.forget(id);
        Ok(())
    })
    .await
}

/// A long field's text, kept as a file when it was imported ("Show all").
/// Only `media/<sha-256>.txt` names are read.
#[tauri::command]
pub async fn media_text(shared: tauri::State<'_, Arc<Shared>>, name: String) -> Result<String, CommandError> {
    let shared = Arc::clone(&shared);
    blocking(move || media_text_of(&shared, &name)).await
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
