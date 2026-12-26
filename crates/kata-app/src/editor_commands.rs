// SPDX-License-Identifier: AGPL-3.0-or-later
//! The editor's commands as the webview calls them; each runs the plain
//! function of the same name in `commands`.

use std::sync::Arc;

use kata_core::model::StudyMode;
use kata_core::store::StudyPrompt;
use tauri::ipc::{InvokeBody, Request};

use crate::commands::{
    self, CardEdit, CardInput, CardPreviewView, CommandError, EditOutcomeView, EditableCardView,
};
use crate::state::Shared;
use crate::writes::SettledEdit;
use crate::{Timing, after_writes, on_library, reading_to_edit, write_after_writes};

#[tauri::command]
pub async fn add_cards(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    deck: String,
    cards: Vec<CardInput>,
) -> Result<Vec<String>, CommandError> {
    write_after_writes(shared, timing, move |lib| commands::add_cards(lib, &deck, cards)).await
}

#[tauri::command]
pub async fn card_for_edit(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
) -> Result<Option<EditableCardView>, CommandError> {
    reading_to_edit(shared, timing, id.clone(), move |lib| commands::card_for_edit(lib, &id)).await
}

#[tauri::command]
pub async fn edit_card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    seen: String,
    edit: CardEdit,
) -> Result<EditOutcomeView, CommandError> {
    write_after_writes(shared, timing, move |lib| commands::edit_card(lib, &id, &seen, edit)).await
}

#[tauri::command]
pub async fn suspend_card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    on: bool,
) -> Result<(), CommandError> {
    write_after_writes(shared, timing, move |lib| commands::suspend_card(lib, &id, on)).await
}

/// Queue an editor's edit, written half a second after the last change;
/// its number.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its arguments by value")]
pub fn edit_card_later(
    shared: tauri::State<'_, Arc<Shared>>,
    id: String,
    editor: String,
    seen: String,
    edit: CardEdit,
) -> Result<u64, CommandError> {
    shared.edit_card_later(&id, &editor, &seen, edit)
}

/// Drop the editor's own queued edits of the card: left without saving.
#[tauri::command]
#[expect(clippy::needless_pass_by_value, reason = "Tauri hands a command its arguments by value")]
pub fn discard_edit(
    shared: tauri::State<'_, Arc<Shared>>,
    id: String,
    editor: String,
) -> Result<(), CommandError> {
    shared.discard_edit(&id, &editor)
}

/// Once the editor's edits of the card are written: what came of the last.
#[tauri::command]
pub async fn settle_edit(
    shared: tauri::State<'_, Arc<Shared>>,
    id: String,
    editor: String,
) -> Result<Option<SettledEdit>, CommandError> {
    let shared = Arc::clone(&shared);
    tauri::async_runtime::spawn_blocking(move || shared.settle_edit(&id, &editor))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?
}

/// Write the editor's waiting edit of the card now; what came of it.
#[tauri::command]
pub async fn flush_edit(
    shared: tauri::State<'_, Arc<Shared>>,
    id: String,
    editor: String,
) -> Result<Option<SettledEdit>, CommandError> {
    let shared = Arc::clone(&shared);
    tauri::async_runtime::spawn_blocking(move || shared.flush_edit(&id, &editor))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?
}

/// The image comes as the request's raw body, not as JSON: a 20 MB image
/// as a list of numbers would be several times its size.
#[tauri::command]
pub async fn add_media(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    request: Request<'_>,
) -> Result<String, CommandError> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(CommandError::BadInput { message: "an image comes as raw bytes".into() });
    };
    let bytes = bytes.clone();
    on_library(shared, timing, move |lib| commands::add_media(lib, &bytes)).await
}

#[tauri::command]
pub async fn set_deck_language(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    deck: String,
    language: String,
) -> Result<(), CommandError> {
    on_library(shared, timing, move |lib| commands::set_deck_language(lib, &deck, &language)).await
}

#[tauri::command]
pub async fn preview_card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    card: CardInput,
) -> Result<CardPreviewView, CommandError> {
    on_library(shared, timing, move |lib| commands::preview_card(lib, &card)).await
}

#[tauri::command]
pub async fn study_card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    mode: StudyMode,
) -> Result<Vec<StudyPrompt>, CommandError> {
    after_writes(shared, timing, move |lib| commands::study_card(lib, &id, mode)).await
}

/// Where downloaded formatters are kept: the app's data folder.
fn formatters<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<std::path::PathBuf, CommandError> {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("formatters"))
        .map_err(|e| CommandError::Failed { message: e.to_string() })
}

/// The kept clang-format, as raw bytes; none (empty) until it is downloaded.
#[tauri::command]
pub async fn clang_format<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<tauri::ipc::Response, CommandError> {
    use crate::formatter_store::{CLANG_FORMAT, read};
    let dir = formatters(&app)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || read(&dir, &CLANG_FORMAT))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?;
    Ok(tauri::ipc::Response::new(bytes.unwrap_or_default()))
}

/// Keep a downloaded clang-format, sent as the request's raw body, if it is exactly the pinned one.
#[tauri::command]
pub async fn keep_clang_format<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    request: Request<'_>,
) -> Result<(), CommandError> {
    use crate::formatter_store::{CLANG_FORMAT, Refused, keep};
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(CommandError::BadInput { message: "a formatter comes as raw bytes".into() });
    };
    let bytes = bytes.clone();
    let dir = formatters(&app)?;
    tauri::async_runtime::spawn_blocking(move || keep(&dir, &CLANG_FORMAT, &bytes))
        .await
        .map_err(|e| CommandError::Failed { message: e.to_string() })?
        .map_err(|refused| match refused {
            Refused::NotPinned => CommandError::BadInput { message: "not the pinned clang-format".into() },
            Refused::Disk(message) => CommandError::Failed { message },
        })
}

/// Format Rust with the computer's rustfmt, at one of the editor's widths.
#[tauri::command]
pub async fn rustfmt(code: String, width: u16) -> Result<crate::rustfmt::Rustfmt, CommandError> {
    use crate::rustfmt::{LIMIT, Rustfmt, find, run};
    if ![60, 80, 100].contains(&width) {
        return Err(CommandError::BadInput { message: "a width is 60, 80 or 100".into() });
    }
    tauri::async_runtime::spawn_blocking(move || {
        find().map_or(Rustfmt::Missing, |program| run(&program, &code, width, LIMIT))
    })
    .await
    .map_err(|e| CommandError::Failed { message: e.to_string() })
}

#[cfg(test)]
mod tests {
    //! `add_media` through Tauri's own dispatch, as the webview sends it: the
    //! image as the request's raw body, never a JSON list of numbers.

    use std::sync::Arc;

    use tauri::http::HeaderMap;
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

    use crate::state::{Shared, open_library};
    use crate::{Timing, context};

    /// The smallest valid PNG.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
        0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
        0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    /// Where the app's pages are served from on this platform.
    const APP_ORIGIN: &str = if cfg!(any(windows, target_os = "android")) {
        "http://tauri.localhost/"
    } else {
        "tauri://localhost/"
    };

    /// A window on a library in `dir`, which keeps its images beside it.
    fn window(dir: &tempfile::TempDir) -> WebviewWindow<MockRuntime> {
        let shared = Arc::new(Shared::default());
        shared.opener().finish(open_library(&dir.path().join("library.kata")));
        let app = mock_builder()
            .manage(shared)
            .manage(Timing::default())
            .invoke_handler(tauri::generate_handler![super::add_media])
            // The app's own context, so its capabilities decide what may be called.
            .build(context())
            .expect("the app builds");
        let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("the window builds");
        // On the app's own origin, as the real window is; it is what the capability allows.
        window.navigate(APP_ORIGIN.parse().expect("a URL")).expect("the window navigates");
        window
    }

    fn send(window: &WebviewWindow<MockRuntime>, body: InvokeBody) -> Result<String, serde_json::Value> {
        let request = InvokeRequest {
            cmd: "add_media".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: APP_ORIGIN.parse().expect("a URL"),
            body,
            headers: HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(window, request).map(|b| b.deserialize::<String>().expect("a string"))
    }

    #[test]
    fn an_image_arrives_as_the_raw_body_and_is_kept() {
        let dir = tempfile::tempdir().expect("a folder");
        let window = window(&dir);
        let path = send(&window, InvokeBody::Raw(PNG.to_vec())).expect("the image is kept");
        let png = std::path::Path::new(&path).extension().is_some_and(|e| e == "png");
        assert!(path.starts_with("media/") && png, "{path}");
        // The same bytes are the same file.
        assert_eq!(send(&window, InvokeBody::Raw(PNG.to_vec())), Ok(path));
    }

    #[test]
    fn an_image_sent_as_json_is_refused() {
        let dir = tempfile::tempdir().expect("a folder");
        let window = window(&dir);
        let numbers = serde_json::json!(PNG);
        let refused = send(&window, InvokeBody::Json(numbers)).expect_err("JSON is refused");
        assert_eq!(refused["kind"], "badInput", "{refused}");
    }

    #[test]
    fn bytes_that_are_not_an_image_are_refused() {
        let dir = tempfile::tempdir().expect("a folder");
        let window = window(&dir);
        let refused = send(&window, InvokeBody::Raw(b"<svg onload=alert(1)>".to_vec())).expect_err("refused");
        assert_eq!(refused["kind"], "notAnImage", "{refused}");
    }
}
