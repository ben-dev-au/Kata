// SPDX-License-Identifier: AGPL-3.0-or-later
//! How core values are stored in SQLite columns.

use rusqlite::types::Value;

use crate::clock::Hlc;
use crate::error::{CoreError, Result};
use crate::event::{CardField, CollectionField, DeckField};
use crate::ids::PromptKey;
use crate::model::{CardKind, Grade, StudyMode};

/// Length of an encoded [`Hlc`].
pub(crate) const HLC_KEY_LEN: usize = 28;

/// Encodes an [`Hlc`] so that byte order equals clock order. SQLite compares
/// blobs byte by byte, so `>` and `max()` in SQL follow the clock.
pub(crate) fn hlc_key(hlc: &Hlc) -> Vec<u8> {
    let mut key = Vec::with_capacity(HLC_KEY_LEN);
    // Flipping the sign bit makes negative times sort before positive ones.
    key.extend_from_slice(&(hlc.wall_ms.cast_unsigned() ^ (1 << 63)).to_be_bytes());
    key.extend_from_slice(&hlc.counter.to_be_bytes());
    key.extend_from_slice(hlc.device.as_uuid().as_bytes());
    key
}

pub(crate) fn kind_text(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Basic => "basic",
        CardKind::Reversed => "reversed",
        CardKind::Cloze => "cloze",
        CardKind::Typed => "typed",
        CardKind::MultipleChoice => "multiple_choice",
    }
}

pub(crate) fn kind_from_text(text: &str) -> Result<CardKind> {
    Ok(match text {
        "basic" => CardKind::Basic,
        "reversed" => CardKind::Reversed,
        "cloze" => CardKind::Cloze,
        "typed" => CardKind::Typed,
        "multiple_choice" => CardKind::MultipleChoice,
        other => {
            return Err(CoreError::InvalidInput(format!("unknown card kind {other:?}")));
        }
    })
}

pub(crate) fn mode_text(mode: StudyMode) -> &'static str {
    match mode {
        StudyMode::Flip => "flip",
        StudyMode::Typed => "typed",
        StudyMode::MultipleChoice => "multiple_choice",
        StudyMode::Match => "match",
        StudyMode::Cram => "cram",
    }
}

pub(crate) fn grade_from_rating(rating: i64) -> Result<Grade> {
    Ok(match rating {
        1 => Grade::Again,
        2 => Grade::Hard,
        3 => Grade::Good,
        4 => Grade::Easy,
        other => return Err(CoreError::InvalidInput(format!("stored grade {other} is not 1 to 4"))),
    })
}

/// Where a prompt sorts among its card's prompts: front, back, then clozes by number.
pub(crate) fn prompt_ord(key: PromptKey) -> i64 {
    match key {
        PromptKey::Front => 0,
        PromptKey::Back => 1,
        PromptKey::Cloze(n) => i64::from(n) + 1,
    }
}

pub(crate) fn json_list(items: &[String]) -> Result<Value> {
    Ok(Value::Text(serde_json::to_string(items)?))
}

pub(crate) fn list_from_json(text: &str) -> Result<Vec<String>> {
    Ok(serde_json::from_str(text)?)
}

/// The value a field writes to its column. Columns are named after fields.
pub(crate) fn card_field_value(field: &CardField) -> Result<Value> {
    Ok(match field {
        CardField::Deck(deck) => Value::Blob(deck.as_uuid().as_bytes().to_vec()),
        CardField::Kind(kind) => Value::Text(kind_text(*kind).into()),
        CardField::Front(text) | CardField::Back(text) | CardField::Extra(text) => Value::Text(text.clone()),
        CardField::Tags(items) | CardField::Choices(items) => json_list(items)?,
        CardField::Suspended(on) => Value::Integer(i64::from(*on)),
    })
}

pub(crate) fn deck_field_value(field: &DeckField) -> Value {
    match field {
        DeckField::Name(name) => Value::Text(name.clone()),
        DeckField::Collection(Some(c)) => Value::Blob(c.as_uuid().as_bytes().to_vec()),
        DeckField::Collection(None) => Value::Null,
    }
}

pub(crate) fn collection_field_value(field: &CollectionField) -> Value {
    match field {
        CollectionField::Name(name) => Value::Text(name.clone()),
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::ids::DeviceId;

    fn hlc(wall_ms: i64, counter: u32, device: u128) -> Hlc {
        Hlc { wall_ms, counter, device: DeviceId::from_uuid(Uuid::from_u128(device)) }
    }

    #[test]
    fn key_order_matches_clock_order() {
        let mut clocks = vec![
            hlc(i64::MIN, 0, 0),
            hlc(-1, u32::MAX, 5),
            hlc(0, 0, 0),
            hlc(0, 0, 1),
            hlc(0, 1, 0),
            hlc(1, 0, 0),
            hlc(1_764_800_000_000, 3, u128::MAX),
            hlc(i64::MAX, u32::MAX, u128::MAX),
        ];
        clocks.reverse();
        let mut by_key = clocks.clone();
        by_key.sort_by_key(hlc_key);
        clocks.sort();
        assert_eq!(by_key, clocks);
    }

    #[test]
    fn modes_and_grades_match_serde() {
        for mode in
            [StudyMode::Flip, StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match, StudyMode::Cram]
        {
            assert_eq!(serde_json::to_value(mode).unwrap(), mode_text(mode));
        }
        for grade in [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy] {
            assert_eq!(grade_from_rating(i64::from(grade.rating())).unwrap(), grade);
        }
        assert!(grade_from_rating(0).is_err());
        assert!(grade_from_rating(5).is_err());
    }

    #[test]
    fn kinds_round_trip_and_match_serde() {
        for kind in
            [CardKind::Basic, CardKind::Reversed, CardKind::Cloze, CardKind::Typed, CardKind::MultipleChoice]
        {
            assert_eq!(kind_from_text(kind_text(kind)).unwrap(), kind);
            assert_eq!(serde_json::to_value(kind).unwrap(), kind_text(kind));
        }
    }
}
