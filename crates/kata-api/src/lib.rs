// SPDX-License-Identifier: AGPL-3.0-or-later
//! What other apps can ask Kata to do. Each operation is written once
//! ([`run`]), every input checked with the app's own limits; the doors (the
//! local server, the `kata` command, the assistants' MCP server) translate
//! onto it, and reach a library through a [`Backend`].

mod backend;
pub mod base64;
pub mod checks;
mod import;
pub mod names;
mod ops;
mod request;
mod tree;

pub use backend::{Backend, Caller, Direct};
pub use checks::{CardEdit, CardInput, FieldName, MAX_CARDS, MAX_IDS, TooLarge};
pub use ops::run;
pub use request::{
    ApiError, CardLine, CardView, DeckLine, DraftFrom, ImportHow, ImportedView, Request, Response,
};
