// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands the webview may call, as plain functions over a `Library`
//! so they are tested without Tauri. Ids arrive as text and are parsed
//! here, with the core's own parsers; a bad one is an error, never a panic.

use kata_core::ids::DeckId;
use kata_core::store::{CollectionSummary, DeckSummary, Library};
use serde::Serialize;

use crate::state::OpenFailed;

/// What the webview hears when a command can't answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommandError {
    /// The library couldn't be opened; every command says so.
    OpenFailed(OpenFailed),
    /// An id that isn't one, as the webview sent it (cut short).
    BadId { id: String },
    /// Anything else, in words for the log; the screen shows its own.
    Failed { message: String },
}

impl From<kata_core::CoreError> for CommandError {
    fn from(e: kata_core::CoreError) -> Self {
        Self::Failed { message: e.to_string() }
    }
}

/// The versions the app is built from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub render_version: u32,
    pub schema_version: u32,
}

#[must_use]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        render_version: kata_render::RENDER_VERSION,
        schema_version: kata_core::store::SCHEMA_VERSION,
    }
}

/// Every live deck with its counts.
///
/// # Errors
/// The library's own errors.
pub fn decks(lib: &Library) -> Result<Vec<DeckSummary>, CommandError> {
    Ok(lib.decks(0)?)
}

/// Every live collection.
///
/// # Errors
/// The library's own errors.
pub fn collections(lib: &Library) -> Result<Vec<CollectionSummary>, CommandError> {
    Ok(lib.collections()?)
}

/// A deck id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn deck_id(text: &str) -> Result<DeckId, CommandError> {
    text.parse().map_err(|_| CommandError::BadId { id: text.chars().take(64).collect() })
}
