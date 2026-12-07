// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands the webview may call, as plain functions over a `Library`
//! so they are tested without Tauri. Ids arrive as text and are parsed
//! here, with the core's own parsers; a bad one is an error, never a panic.

use std::str::FromStr;

use kata_core::CoreError;
use kata_core::event::DeckField;
use kata_core::ids::{CardId, CollectionId, DeckId};
use kata_core::model::CardKind;
use kata_core::store::{BrowsePage, BrowseQuery, CardState, CollectionSummary, DeckSummary, Library};
use serde::{Deserialize, Serialize};

pub use crate::names::NameProblem;
use crate::names::checked_name;
use crate::state::OpenFailed;

/// How far the start of the user's day may be from the library's clock:
/// a day and a half either way covers every time zone, and anything else
/// is a mistake.
pub const DAY_WINDOW_MS: i64 = 36 * 3_600_000;

/// What the webview hears when a command can't answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommandError {
    /// The library couldn't be opened; every command says so.
    OpenFailed(OpenFailed),
    /// An id that isn't one, as the webview sent it (cut short).
    BadId { id: String },
    /// A name the user typed that can't be used, and why.
    BadName { reason: NameProblem },
    /// Something else the webview sent that can't be used (a list position,
    /// a page size, a day), in words for the log.
    BadInput { message: String },
    /// Anything else, in words for the log; the screen shows its own.
    Failed { message: String },
}

impl From<CoreError> for CommandError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::BadCursor | CoreError::InvalidInput(_) => Self::BadInput { message: e.to_string() },
            _ => Self::Failed { message: e.to_string() },
        }
    }
}

impl From<NameProblem> for CommandError {
    fn from(reason: NameProblem) -> Self {
        Self::BadName { reason }
    }
}

/// What the webview asks a list for; the deck's id as text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowseInput {
    pub text: String,
    pub state: Option<CardState>,
    pub deck: Option<String>,
}

/// A card to show, its fields as safe HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    pub state: CardState,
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

/// Every live deck with its counts, reviews counted from `day_start`
/// (the start of the user's day, in ms).
///
/// # Errors
/// `BadInput` for a day start more than [`DAY_WINDOW_MS`] from the
/// library's clock; the library's own errors.
pub fn decks(lib: &Library, day_start: i64) -> Result<Vec<DeckSummary>, CommandError> {
    if day_start.abs_diff(lib.now_ms()) > DAY_WINDOW_MS.unsigned_abs() {
        return Err(CommandError::BadInput { message: format!("the day can't start at {day_start}") });
    }
    Ok(lib.decks(day_start)?)
}

/// Every live collection.
///
/// # Errors
/// The library's own errors.
pub fn collections(lib: &Library) -> Result<Vec<CollectionSummary>, CommandError> {
    Ok(lib.collections()?)
}

/// A page of the cards `query` matches, after `after`.
///
/// # Errors
/// `BadId` for a deck that isn't an id; `BadInput` for a list position no
/// page gave, or a limit outside 1 to 500; the library's own errors.
pub fn browse(
    lib: &Library,
    query: BrowseInput,
    after: Option<&str>,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    let deck = query.deck.as_deref().map(deck_id).transpose()?;
    let query = BrowseQuery { text: query.text, state: query.state, deck };
    Ok(lib.browse(&query, after, limit)?)
}

/// The page of the same list starting at row `index`, with the count: for a
/// jump, or reading a list again after the library changed.
///
/// # Errors
/// `BadId` for a deck that isn't an id; `BadInput` for a limit outside 1 to
/// 500; the library's own errors.
pub fn browse_at(
    lib: &Library,
    query: BrowseInput,
    index: u32,
    limit: u32,
) -> Result<BrowsePage, CommandError> {
    let deck = query.deck.as_deref().map(deck_id).transpose()?;
    let query = BrowseQuery { text: query.text, state: query.state, deck };
    Ok(lib.browse_at(&query, index, limit)?)
}

/// The card, to show; `None` when it is missing or deleted.
///
/// # Errors
/// `BadId`; the library's own errors.
pub fn card(lib: &Library, id: &str) -> Result<Option<CardView>, CommandError> {
    let id = card_id(id)?;
    let (Some(detail), Some(state)) = (lib.card(id)?, lib.card_state(id)?) else {
        return Ok(None);
    };
    Ok(Some(CardView {
        id: detail.id,
        deck: detail.deck,
        kind: detail.kind,
        front_html: detail.front_html,
        back_html: detail.back_html,
        extra_html: detail.extra_html,
        state,
    }))
}

/// Make a deck with a checked name, in `collection` or none; its id.
///
/// # Errors
/// `BadName`, `BadId`; the library's own errors (a deleted collection).
pub fn create_deck(lib: &mut Library, name: &str, collection: Option<&str>) -> Result<String, CommandError> {
    let name = checked_name(name)?;
    let collection = collection.map(collection_id).transpose()?;
    Ok(lib.create_deck(&name, collection)?.to_string())
}

/// Make a collection with a checked name; its id.
///
/// # Errors
/// `BadName`; the library's own errors.
pub fn create_collection(lib: &mut Library, name: &str) -> Result<String, CommandError> {
    let name = checked_name(name)?;
    Ok(lib.create_collection(&name)?.to_string())
}

/// Give the deck a checked name.
///
/// # Errors
/// `BadId`, `BadName`; the library's own errors (a deleted deck).
pub fn rename_deck(lib: &mut Library, id: &str, name: &str) -> Result<(), CommandError> {
    let id = deck_id(id)?;
    let name = checked_name(name)?;
    Ok(lib.set_deck(id, vec![DeckField::Name(name)])?)
}

/// Put the deck in `collection`, or in none.
///
/// # Errors
/// `BadId`; the library's own errors (a deleted deck or collection).
pub fn move_deck(lib: &mut Library, id: &str, collection: Option<&str>) -> Result<(), CommandError> {
    let id = deck_id(id)?;
    let collection = collection.map(collection_id).transpose()?;
    Ok(lib.set_deck(id, vec![DeckField::Collection(collection)])?)
}

/// An id sent by the webview, of any kind.
fn parse_id<T: FromStr>(text: &str) -> Result<T, CommandError> {
    text.parse().map_err(|_| CommandError::BadId { id: text.chars().take(64).collect() })
}

/// A deck id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn deck_id(text: &str) -> Result<DeckId, CommandError> {
    parse_id(text)
}

/// A card id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn card_id(text: &str) -> Result<CardId, CommandError> {
    parse_id(text)
}

/// A collection id sent by the webview.
///
/// # Errors
/// `BadId` for anything but an id as Kata writes one.
pub fn collection_id(text: &str) -> Result<CollectionId, CommandError> {
    parse_id(text)
}
