// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Kata core: collections, decks and cards in SQLite, a per-device change
//! log, a merge that makes every device converge, and FSRS scheduling.

pub mod clock;
mod error;
pub mod ids;

pub use error::{CoreError, Result};
