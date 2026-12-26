// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata core: collections, decks and cards in SQLite, a per-device change
//! log, a merge that makes every device converge, and FSRS scheduling.

pub mod answer;
pub mod clock;
pub mod date;
pub mod day;
mod error;
pub mod event;
pub mod ids;
pub mod model;
pub mod prompts;
pub mod scheduler;
pub mod settings;
pub mod store;
pub mod svg;
pub mod untrusted;
pub mod version_vector;

pub use error::{CoreError, Result};
#[cfg(feature = "fold-count")]
pub use scheduler::fold_count;

/// How many levels an imported deck path may have: a deck inside 15 others.
/// A reader puts a deeper deck at the last level, under its top ancestors.
pub const MAX_DECK_LEVELS: usize = 16;
