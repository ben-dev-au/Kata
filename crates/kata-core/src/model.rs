// SPDX-License-Identifier: AGPL-3.0-or-later
//! Card kinds, grades and study modes.

use serde::{Deserialize, Serialize};

/// The built-in kinds of card. Each kind decides which prompts a card produces.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Basic,
    Reversed,
    Cloze,
    Typed,
    MultipleChoice,
}

/// How well a prompt was remembered.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grade {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl Grade {
    /// The FSRS rating, 1 to 4.
    #[must_use]
    pub const fn rating(self) -> u32 {
        self as u32
    }
}

/// The way a prompt was studied. Every mode is recorded as a review.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudyMode {
    Flip,
    Typed,
    MultipleChoice,
    Match,
    Cram,
}

/// A card to add.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct NewCard {
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub tags: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades_map_to_fsrs_ratings() {
        assert_eq!(
            [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy].map(Grade::rating),
            [1, 2, 3, 4]
        );
    }

    #[test]
    fn enums_serialise_in_snake_case() {
        assert_eq!(
            serde_json::to_string(&CardKind::MultipleChoice).unwrap(),
            "\"multiple_choice\""
        );
        assert_eq!(serde_json::to_string(&StudyMode::Cram).unwrap(), "\"cram\"");
        assert_eq!(serde_json::to_string(&Grade::Again).unwrap(), "\"again\"");
    }
}
