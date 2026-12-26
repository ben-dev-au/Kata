// SPDX-License-Identifier: AGPL-3.0-or-later
//! How core values are stored in SQLite columns.

use rusqlite::types::Value;

use crate::clock::Hlc;
use crate::error::{CoreError, Result};
use crate::event::{CardField, CollectionField, DeckField};
use crate::ids::{DeviceId, PromptKey};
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

/// Reverses [`hlc_key`].
pub(crate) fn hlc_from_key(key: &[u8]) -> Result<Hlc> {
    let bad = || CoreError::InvalidInput("stored clock value is malformed".into());
    let key: &[u8; HLC_KEY_LEN] = key.try_into().map_err(|_| bad())?;
    let (wall, rest) = key.split_at(8);
    let (counter, device) = rest.split_at(4);
    let wall = u64::from_be_bytes(wall.try_into().map_err(|_| bad())?) ^ (1 << 63);
    Ok(Hlc {
        wall_ms: wall.cast_signed(),
        counter: u32::from_be_bytes(counter.try_into().map_err(|_| bad())?),
        device: DeviceId::from_uuid(uuid::Uuid::from_slice(device).map_err(|_| bad())?),
    })
}

pub(crate) fn kind_text(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Basic => "basic",
        CardKind::Reversed => "reversed",
        CardKind::Cloze => "cloze",
        CardKind::Typed => "typed",
        CardKind::MultipleChoice => "multiple_choice",
        CardKind::Picture => "picture",
    }
}

pub(crate) fn kind_from_text(text: &str) -> Result<CardKind> {
    Ok(match text {
        "basic" => CardKind::Basic,
        "reversed" => CardKind::Reversed,
        "cloze" => CardKind::Cloze,
        "typed" => CardKind::Typed,
        "multiple_choice" => CardKind::MultipleChoice,
        "picture" => CardKind::Picture,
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
        PromptKey::Cloze(n) => i64::from(n.get()) + 1,
    }
}

pub(crate) fn json_list(items: &[String]) -> Result<Value> {
    Ok(Value::Text(serde_json::to_string(items)?))
}

pub(crate) fn list_from_json(text: &str) -> Result<Vec<String>> {
    Ok(serde_json::from_str(text)?)
}

/// A value as JSON text, or `NULL` for none.
pub(crate) fn optional_json<T: serde::Serialize>(value: Option<&T>) -> Result<Value> {
    Ok(value.map(serde_json::to_string).transpose()?.map_or(Value::Null, Value::Text))
}

/// A value read back from [`optional_json`].
pub(crate) fn from_optional_json<T: serde::de::DeserializeOwned>(text: Option<&str>) -> Result<Option<T>> {
    Ok(text.map(serde_json::from_str).transpose()?)
}

/// The value a field writes to its column. Columns are named after fields.
pub(crate) fn card_field_value(field: &CardField) -> Result<Value> {
    Ok(match field {
        CardField::Deck(deck) => Value::Blob(deck.as_uuid().as_bytes().to_vec()),
        CardField::Kind(kind) => Value::Text(kind_text(*kind).into()),
        CardField::Front(text) | CardField::Back(text) | CardField::Extra(text) => Value::Text(text.clone()),
        CardField::Tags(items) | CardField::Choices(items) => json_list(items)?,
        CardField::Suspended(on) | CardField::Nice(on) => Value::Integer(i64::from(*on)),
        CardField::Source(mark) => Value::Text(mark.id.clone()),
        CardField::SourceAnswers(at) | CardField::Added(at) => Value::Integer(*at),
        CardField::Draft(note) => optional_json(note.as_ref())?,
        CardField::Suggestion(change) => optional_json(change.as_ref())?,
    })
}

/// Assessment dates are written sorted, each once, here where every change
/// passes, local or from elsewhere. A local list is checked before it gets
/// here (`Library::set_deck`); anything in a list from elsewhere that isn't
/// a date is dropped, so it never fails the batch it came in.
pub(crate) fn deck_field_value(field: &DeckField) -> Result<Value> {
    Ok(match field {
        DeckField::Name(name) | DeckField::CodeLanguage(name) => Value::Text(name.clone()),
        DeckField::Collection(Some(c)) => Value::Blob(c.as_uuid().as_bytes().to_vec()),
        DeckField::Assessments(dates) => json_list(&crate::date::sorted_valid_dates(dates))?,
        DeckField::Nice(on) | DeckField::Archived(on) => Value::Integer(i64::from(*on)),
        DeckField::Parent(Some(d)) => Value::Blob(d.as_uuid().as_bytes().to_vec()),
        DeckField::Collection(None) | DeckField::Parent(None) => Value::Null,
    })
}

/// Whether a deck field from elsewhere is ignored whole, as if it never
/// came: a date list that names dates but holds no real one. Kept, it would
/// read as an empty list and, winning last-write-wins, clear the deck's dates
/// everywhere. An empty list is a real change, and clears them.
pub(crate) fn ignored_deck_field(field: &DeckField) -> bool {
    matches!(field, DeckField::Assessments(dates)
        if !dates.is_empty() && crate::date::sorted_valid_dates(dates).is_empty())
}

pub(crate) fn collection_field_value(field: &CollectionField) -> Value {
    match field {
        CollectionField::Name(name) => Value::Text(name.clone()),
        CollectionField::Archived(on) => Value::Integer(i64::from(*on)),
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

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
    fn key_round_trips() {
        for c in [hlc(-42, 7, 3), hlc(1_764_800_000_000, 0, u128::MAX), hlc(i64::MIN, u32::MAX, 0)] {
            assert_eq!(hlc_from_key(&hlc_key(&c)).unwrap(), c);
        }
        assert!(hlc_from_key(&[0; 5]).is_err());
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
        for kind in [
            CardKind::Basic,
            CardKind::Reversed,
            CardKind::Cloze,
            CardKind::Typed,
            CardKind::MultipleChoice,
            CardKind::Picture,
        ] {
            assert_eq!(kind_from_text(kind_text(kind)).unwrap(), kind);
            assert_eq!(serde_json::to_value(kind).unwrap(), kind_text(kind));
        }
    }
}
