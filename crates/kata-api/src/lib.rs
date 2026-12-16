// SPDX-License-Identifier: AGPL-3.0-or-later
//! What other apps can ask Kata to do. Each operation is written once
//! ([`run`]), every input checked with the app's own limits; the doors (the
//! local server, the `kata` command, the assistants' MCP server) translate
//! onto it, and reach a library through a [`Backend`].

pub mod anki;
mod backend;
pub mod base64;
pub mod checks;
pub mod client;
pub mod config;
mod import;
pub mod listening;
pub mod lock;
pub mod names;
mod ops;
pub mod prove;
mod request;
mod search;
pub mod server;
mod tree;

pub use backend::{Backend, Caller, Direct};

/// The library's file in Kata's folder.
pub const LIBRARY_FILE: &str = "library.kata";
pub use checks::{CardEdit, CardInput, FieldName, MAX_CARDS, MAX_IDS, TooLarge};
pub use import::import_with;
pub use ops::{for_the_person, run};
pub use request::{
    ApiError, CardLine, CardView, DeckLine, DraftFrom, ImportHow, ImportedView, Request, Response,
};
