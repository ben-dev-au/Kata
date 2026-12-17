// SPDX-License-Identifier: AGPL-3.0-or-later
//! What another app may ask, what it hears back, and the refusals, each
//! saying what to do next.

use std::fmt;
use std::path::PathBuf;

use kata_core::event::{DraftNote, Suggestion};
use kata_core::model::CardKind;
use kata_core::store::{CardState, KeepCounts};
use serde::{Deserialize, Serialize};

use crate::checks::{CardEdit, CardInput, FieldName};

/// One thing another app asks of the library, as JSON:
/// `{"op": "addCards", "params": {...}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "op",
    content = "params",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// Every deck, with its path and counts.
    Decks,
    /// Makes the deck at `path` (`A::B::C`), and any deck above it that is
    /// missing; a first part naming a collection puts the decks in it.
    CreateDeck {
        path: String,
    },
    /// A page of the cards matching `query`; `after` from the page before.
    Find {
        query: String,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        limit: Option<u32>,
    },
    Card {
        id: String,
    },
    /// Cards for the deck at `deck` (a path or an id). `draft` says where
    /// they came from, when they arrive as drafts.
    AddCards {
        deck: String,
        cards: Vec<CardInput>,
        #[serde(default)]
        draft: Option<DraftFrom>,
    },
    /// An edit; from an assistant, a suggested change, and `suggest` says
    /// where it came from.
    EditCard {
        id: String,
        edit: CardEdit,
        #[serde(default)]
        suggest: Option<DraftFrom>,
    },
    /// An image, its bytes in base64; `name` is what the app calls it.
    AddMedia {
        name: String,
        #[serde(with = "crate::base64::serde")]
        bytes: Vec<u8>,
    },
    /// Imports the file at `path`, as the Import screen does.
    Import {
        path: PathBuf,
        #[serde(default)]
        how: Option<ImportHow>,
    },
    /// Keeps drafts and suggested changes.
    Keep {
        ids: Vec<String>,
    },
    /// Discards drafts and suggested changes.
    Discard {
        ids: Vec<String>,
    },
    /// Deletes cards, to Recently deleted.
    DeleteCards {
        ids: Vec<String>,
    },
    SetTags {
        ids: Vec<String>,
        #[serde(default)]
        add: Vec<String>,
        #[serde(default)]
        remove: Vec<String>,
    },
    MoveCards {
        ids: Vec<String>,
        deck: String,
    },
    /// Every tag in use.
    Tags,
    /// For each front, whether a card in `deck` (with the decks inside it
    /// when `children`), or in the library when `None`, has it already.
    Duplicates {
        fronts: Vec<String>,
        #[serde(default)]
        deck: Option<String>,
        #[serde(default)]
        children: bool,
    },
    /// Opens Browse in Kata's window with `query`.
    Browse {
        query: String,
    },
    /// The cards `query` finds (Kata's search, as AnkiConnect tools write
    /// it), as the numbers those tools know them by, in the order added.
    FindIds {
        query: String,
    },
    /// The cards with these numbers; a number nothing has finds nothing.
    CardsByApiId {
        ids: Vec<i64>,
    },
}

impl Request {
    /// Whether it changes the library.
    #[must_use]
    pub const fn writes(&self) -> bool {
        matches!(
            self,
            Self::CreateDeck { .. }
                | Self::AddCards { .. }
                | Self::EditCard { .. }
                | Self::AddMedia { .. }
                | Self::Import { .. }
                | Self::Keep { .. }
                | Self::Discard { .. }
                | Self::DeleteCards { .. }
                | Self::SetTags { .. }
                | Self::MoveCards { .. }
        )
    }
}

/// Where a draft or suggested change came from; who wrote it is the caller.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftFrom {
    /// A document's title or path, at most 300 characters.
    #[serde(default)]
    pub source: Option<String>,
    /// The passage it came from, at most 4,000 characters.
    #[serde(default)]
    pub passage: Option<String>,
}

/// How a file matching cards already here comes in (decision 85).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportHow {
    /// Cards the file changed take its changes, unless edited here since.
    #[default]
    Update,
    /// Every matched card takes the file's version, edits here included.
    Replace,
    /// Only new cards come in.
    AddNewOnly,
}

/// What a request answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Response {
    Decks(Vec<DeckLine>),
    Ids(Vec<String>),
    Page {
        cards: Vec<CardLine>,
        /// Pass back for the next page; `None` on the last.
        after: Option<String>,
        /// Matches after this page.
        left: u32,
    },
    Card(Box<CardView>),
    Media {
        /// The image as a card links it: `media/<name>`.
        link: String,
    },
    Imported(ImportedView),
    Counts(KeepCounts),
    Tags(Vec<String>),
    Flags(Vec<bool>),
    ApiIds(Vec<i64>),
    Cards(Vec<CardView>),
    Done,
}

/// A deck, by its path: its collection first, then each deck above it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckLine {
    pub id: String,
    pub path: String,
    /// Its own cards, suspended ones included, drafts not.
    pub cards: u32,
    /// Its own prompts due now.
    pub due: u32,
    /// The number AnkiConnect tools know it by.
    pub api_id: i64,
}

/// A card in a page of matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardLine {
    pub id: String,
    pub deck_path: String,
    pub kind: CardKind,
    /// The front's first line, as typed, at most 200 characters.
    pub front: String,
    pub state: CardState,
    pub draft: bool,
}

/// A card in full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub id: String,
    pub api_id: i64,
    pub deck: String,
    pub deck_path: String,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub tags: Vec<String>,
    pub suspended: bool,
    pub choices: Vec<String>,
    /// The fields as safe HTML.
    pub front_html: String,
    pub back_html: String,
    pub extra_html: String,
    pub draft: Option<DraftNote>,
    pub suggestion: Option<Suggestion>,
}

/// What an import did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedView {
    pub added: u32,
    pub updated: u32,
    pub answers: u32,
    /// Cards left out while writing (a field too long).
    pub skipped: u32,
    /// Images and sounds the file named that weren't kept.
    pub media_not_kept: u32,
}

/// Why a request was refused, in words for whoever sent it: what was wrong,
/// and what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    BadInput(String),
    NotFound(String),
    TooLarge {
        field: FieldName,
    },
    Unsupported(String),
    /// Another write held the library past the wait.
    Busy(String),
    Failed(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadInput(m)
            | Self::NotFound(m)
            | Self::Unsupported(m)
            | Self::Busy(m)
            | Self::Failed(m) => f.write_str(m),
            Self::TooLarge { field: FieldName::Image } => {
                f.write_str("The image is over 20 MB; send a smaller one.")
            }
            Self::TooLarge { field } => write!(
                f,
                "The card's {} is over 256 KB; shorten it, or split it across cards.",
                field.words()
            ),
        }
    }
}

impl std::error::Error for ApiError {}

impl ApiError {
    /// What kind of refusal, by name.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::BadInput(_) => "badInput",
            Self::NotFound(_) => "notFound",
            Self::TooLarge { .. } => "tooLarge",
            Self::Unsupported(_) => "unsupported",
            Self::Busy(_) => "busy",
            Self::Failed(_) => "failed",
        }
    }

    /// As sent: `{"kind", "message"}`, and `"field"` for one too large.
    #[must_use]
    pub fn wire(&self) -> serde_json::Value {
        let mut wire = serde_json::json!({ "kind": self.kind(), "message": self.to_string() });
        if let Self::TooLarge { field } = self {
            wire["field"] = serde_json::json!(field);
        }
        wire
    }
}

impl From<crate::checks::TooLarge> for ApiError {
    fn from(e: crate::checks::TooLarge) -> Self {
        Self::TooLarge { field: e.field }
    }
}

impl From<kata_core::CoreError> for ApiError {
    fn from(e: kata_core::CoreError) -> Self {
        use kata_core::CoreError;
        match e {
            CoreError::Sqlite(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) => {
                Self::Busy("Kata is busy writing something else; try again in a moment.".into())
            }
            CoreError::InvalidInput(m) => Self::BadInput(m),
            CoreError::NotFound(m) => Self::NotFound(format!("Not found: {m}.")),
            CoreError::FieldTooLarge { .. }
            | CoreError::ChangeTooLarge { .. }
            | CoreError::TooManyValues { .. } => Self::BadInput(format!("{e}; send less in one request.")),
            e => Self::Failed(e.to_string()),
        }
    }
}
