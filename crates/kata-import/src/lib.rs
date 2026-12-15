// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reads other apps' flashcard files into a [`Package`]: what the file
//! holds, read defensively, never trusting a size it states. Nothing here
//! writes to the library; a later step turns a package into a plan.

pub mod anki;
pub mod apply;
pub mod convert;
mod edn;
mod error;
pub mod file;
mod files;
mod limits;
pub mod mochi;
pub mod notes;
mod package;
pub mod plan;
mod proto;
pub mod text;
mod transit;
mod unpack;
pub mod xlsx;

pub use error::ImportError;
pub use limits::Limits;
pub use package::{
    MediaEntry, Note, NoteType, Package, PackageFiles, SkippedNote, SourceCard, SourceKind, SourceReview,
    SourceState, Template,
};
