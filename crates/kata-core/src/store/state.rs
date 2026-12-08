// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where each card stands: never reviewed, learning, mastered, or due now.

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::Library;
use crate::Result;
use crate::ids::CardId;

/// A prompt is strong once its stability (in days) reaches this: it would
/// still be recalled 9 times in 10 three weeks on. A card is mastered when
/// every prompt it asks is strong (decision 40).
///
/// The progress triggers hold this number in their SQL, written when a
/// library's schema is upgraded: changing it needs a new schema version
/// that writes the triggers again, or existing libraries keep the old one.
pub const MASTERED_DAYS: f64 = 21.0;

/// Where a card stands, as a list shows it. Due wins over the others: a
/// mastered card that is due shows as due.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    /// No prompt of it reviewed yet.
    New,
    /// Reviewed, not mastered.
    Learning,
    Mastered,
    /// A prompt of it can be asked now.
    Due,
}

impl CardState {
    pub(super) fn from_text(text: &str) -> Option<Self> {
        match text {
            "new" => Some(Self::New),
            "learning" => Some(Self::Learning),
            "mastered" => Some(Self::Mastered),
            "due" => Some(Self::Due),
            _ => None,
        }
    }
}

/// SQL for a card's progress from the counts kept on it: `mastered` when
/// it asks at least one prompt and every one it asks is strong, `learning`
/// when one was reviewed, else `new`. Due or not plays no part, so it
/// changes only when a prompt does (schema version 4).
pub(super) const PROGRESS: &str = "CASE
    WHEN asked > 0 AND strong = asked THEN 'mastered'
    WHEN reviewed > 0 THEN 'learning'
    ELSE 'new'
  END";

/// SQL for what the prompt row `row` (`NEW`, `OLD` or a table alias) adds
/// to its card's counts: whether it is asked, asked and reviewed, and
/// asked, reviewed and strong. Each is 0 or 1, never null.
pub(super) fn counts_of(row: &str) -> [String; 3] {
    let asked = format!("({row}.active = 1)");
    let reviewed = format!("({asked} AND {row}.last_review IS NOT NULL)");
    let strong = format!("IFNULL({reviewed} AND {row}.stability >= {MASTERED_DAYS}, 0)");
    [asked, reviewed, strong]
}

/// SQL for the cards due at `?1` (the time now): those with a prompt that
/// is asked, can be studied, and is due. Built once per statement when used
/// with `IN`.
pub(super) const DUE_CARDS: &str =
    "SELECT p.card FROM prompts p WHERE p.active = 1 AND p.studyable = 1 AND p.due <= ?1";

/// SQL for the card `k`'s state: `due` when a prompt of it can be asked at
/// `?1` (the time now), else its stored progress. For a few rows: it looks
/// up each card's prompts.
pub(super) const STATE_OF_K: &str = "CASE WHEN EXISTS (
    SELECT 1 FROM prompts p WHERE p.card = k.id AND p.active = 1 AND p.studyable = 1 AND p.due <= ?1
  ) THEN 'due' ELSE k.progress END";

impl Library {
    /// Where the card `id` stands, or `None` when it is missing or deleted.
    ///
    /// # Errors
    /// Database errors.
    pub fn card_state(&self, id: CardId) -> Result<Option<CardState>> {
        let sql = format!("SELECT {STATE_OF_K} FROM cards k WHERE k.id = ?2 AND k.live = 1");
        let state: Option<String> = self
            .conn
            .prepare_cached(&sql)?
            .query_row(params![self.wall.now_ms(), id.as_uuid()], |r| r.get(0))
            .optional()?;
        Ok(state.as_deref().and_then(CardState::from_text))
    }
}
