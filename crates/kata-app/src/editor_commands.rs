// SPDX-License-Identifier: AGPL-3.0-or-later
//! The editor's commands as the webview calls them; each runs the plain
//! function of the same name in `commands`.

use std::sync::Arc;

use kata_core::model::StudyMode;
use kata_core::store::StudyPrompt;
use tauri::ipc::{InvokeBody, Request};

use crate::commands::{self, CardEdit, CardInput, CommandError, EditOutcomeView, EditableCardView};
use crate::state::Shared;
use crate::{Timing, on_library};

#[tauri::command]
pub async fn add_cards(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    deck: String,
    cards: Vec<CardInput>,
) -> Result<Vec<String>, CommandError> {
    on_library(shared, timing, move |lib| commands::add_cards(lib, &deck, cards)).await
}

#[tauri::command]
pub async fn card_for_edit(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
) -> Result<Option<EditableCardView>, CommandError> {
    on_library(shared, timing, move |lib| commands::card_for_edit(lib, &id)).await
}

#[tauri::command]
pub async fn edit_card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    seen: String,
    edit: CardEdit,
) -> Result<EditOutcomeView, CommandError> {
    on_library(shared, timing, move |lib| commands::edit_card(lib, &id, &seen, edit)).await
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
pub async fn study_card(
    shared: tauri::State<'_, Arc<Shared>>,
    timing: tauri::State<'_, Timing>,
    id: String,
    mode: StudyMode,
) -> Result<Vec<StudyPrompt>, CommandError> {
    on_library(shared, timing, move |lib| commands::study_card(lib, &id, mode)).await
}
