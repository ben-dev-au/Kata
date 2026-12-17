// SPDX-License-Identifier: AGPL-3.0-or-later
//! Events: every change to a library, as stored in the change log and synced.
//!
//! The JSON form is the documented sync format (`docs/data-model.md`). Readers
//! refuse fields they don't know rather than dropping them, so an older Kata
//! never silently loses data written by a newer one.

use serde::{Deserialize, Serialize};

use crate::clock::Hlc;
use crate::ids::{CardId, CollectionId, DeckId, EventId, PromptRef};
use crate::model::{CardKind, Grade, StudyMode};

/// The version of the event format. Files that carry events record it.
pub const FORMAT_VERSION: u32 = 1;

/// One change, from one device, at one point on the hybrid logical clock.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: EventId,
    pub hlc: Hlc,
    pub op: Op,
}

/// The most bytes a field may hold when made on this device (a list counts
/// whole), so every event fits a sync file with room to spare. Events from
/// other devices are taken as they are.
pub const MAX_FIELD_BYTES: usize = 256 * 1024;

/// The most bytes one change made on this device may take as an event,
/// fields repeated and escaped, well within the largest sync file (64 MB).
pub const MAX_CHANGE_BYTES: usize = 16 * 1024 * 1024;

/// What changed. Creating an entity is a `Set*` op carrying all its fields.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    SetCollection {
        id: CollectionId,
        fields: Vec<CollectionField>,
    },
    SetDeck {
        id: DeckId,
        fields: Vec<DeckField>,
    },
    SetCard {
        id: CardId,
        fields: Vec<CardField>,
    },
    Delete {
        target: EntityRef,
        /// The delete it is part of: the id of the first event that delete
        /// wrote, carried by every event it wrote, so Recently deleted lists
        /// and restores what one delete took, whole. Missing from deletes
        /// written before it was added, which are told apart by device and
        /// time instead.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        batch: Option<EventId>,
    },
    Review(Review),
    /// Undoes one review: it stays stored, and no schedule counts it. Every
    /// device applies it, in whatever order it and its review arrive. A
    /// retraction is never undone.
    Retract {
        review: EventId,
    },
    /// Sets a setting that syncs: `value` is JSON text. The later change
    /// wins, name by name; a name an older Kata doesn't know is kept.
    Setting {
        name: String,
        value: String,
    },
}

/// A field of a collection. Each field is its own last-write-wins value.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "field", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum CollectionField {
    Name(String),
    /// Archived: its decks leave Home, Review and today's offer, their
    /// schedules carrying on (decision 118).
    Archived(bool),
}

/// A field of a deck. Each field is its own last-write-wins value.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "field", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeckField {
    Name(String),
    Collection(Option<CollectionId>),
    /// The language new code blocks in the deck's cards start in (`rust`,
    /// `python`), or empty for none.
    CodeLanguage(String),
    /// The deck's assessment dates, `YYYY-MM-DD`, sorted and each once: one
    /// value, so the later list wins whole.
    Assessments(Vec<String>),
    /// Every card in the deck is nice to learn, not must-learn.
    Nice(bool),
    /// The deck it sits inside, or none for the top of its collection. Kept
    /// as written; where the deck really sits is worked out from it
    /// (decisions 115 and 116).
    Parent(Option<DeckId>),
    /// Archived: it and everything inside it leave Home, Review and today's
    /// offer, their schedules carrying on (decision 118).
    Archived(bool),
}

/// A field of a card. Each field is its own last-write-wins value.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "field", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum CardField {
    Deck(DeckId),
    Kind(CardKind),
    Front(String),
    Back(String),
    Extra(String),
    Tags(Vec<String>),
    Suspended(bool),
    /// Multiple-choice options written by the user (or generated), stored on the card.
    Choices(Vec<String>),
    /// The card is nice to learn, not must-learn (as is every card in a
    /// deck marked so).
    Nice(bool),
    /// Where an imported card came from, and the version of it the card
    /// last took, so the same file can come in again.
    Source(SourceMark),
    /// The latest of the source's own answer times the card has taken in.
    SourceAnswers(i64),
    /// When the card was first made, as its source says: set by a first
    /// import only, and then the card's added time.
    Added(i64),
    /// Written by an assistant and waiting to be kept: never studied or
    /// counted until it is. `None` once kept.
    Draft(Option<DraftNote>),
    /// An assistant's change to the card, waiting beside it: the card is
    /// studied as it is until the change is kept. `None` for none.
    Suggestion(Option<Suggestion>),
}

/// Who wrote a draft or a suggested change, and what from.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftNote {
    /// The tool's name, at most [`DRAFT_BY_CHARS`] characters.
    pub by: String,
    /// A document's title or path, at most [`DRAFT_SOURCE_CHARS`].
    pub source: Option<String>,
    /// The passage the card came from, at most [`DRAFT_PASSAGE_CHARS`].
    pub passage: Option<String>,
}

pub const DRAFT_BY_CHARS: usize = 120;
pub const DRAFT_SOURCE_CHARS: usize = 300;
pub const DRAFT_PASSAGE_CHARS: usize = 4_000;

impl DraftNote {
    /// The bytes of text it holds.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.by.len()
            + self.source.as_ref().map_or(0, String::len)
            + self.passage.as_ref().map_or(0, String::len)
    }

    /// Whether each part is within its length, in characters.
    #[must_use]
    pub fn fits(&self) -> bool {
        let within = |text: Option<&String>, most: usize| text.is_none_or(|t| t.chars().count() <= most);
        within(Some(&self.by), DRAFT_BY_CHARS)
            && within(self.source.as_ref(), DRAFT_SOURCE_CHARS)
            && within(self.passage.as_ref(), DRAFT_PASSAGE_CHARS)
    }
}

/// A suggested change: the fields it names replace the card's own when kept.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub front: Option<String>,
    pub back: Option<String>,
    pub extra: Option<String>,
    pub tags: Option<Vec<String>>,
    pub note: DraftNote,
}

impl Suggestion {
    /// The bytes of text it holds, counted whole: a suggestion is one field,
    /// so all of it together is at most `MAX_FIELD_BYTES`.
    #[must_use]
    pub fn bytes(&self) -> usize {
        [&self.front, &self.back, &self.extra]
            .iter()
            .map(|f| f.as_ref().map_or(0, String::len))
            .sum::<usize>()
            + self.tags.as_deref().map_or(0, list_bytes)
            + self.note.bytes()
    }
}

/// A card's source: `anki:<guid>`, `mochi:<id>` or, for a row of text,
/// `row:<file name hashed>:<row hashed>` (at most 200 bytes), and the
/// source's own modified time for it (0 for a row).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceMark {
    pub id: String,
    pub version: i64,
}

impl Op {
    /// The bytes of its largest field.
    #[must_use]
    pub fn largest_field(&self) -> usize {
        match self {
            Self::SetCollection { fields, .. } => fields.iter().map(CollectionField::bytes).max(),
            Self::SetDeck { fields, .. } => fields.iter().map(DeckField::bytes).max(),
            Self::SetCard { fields, .. } => fields.iter().map(CardField::bytes).max(),
            Self::Setting { value, .. } => Some(value.len()),
            Self::Delete { .. } | Self::Review(_) | Self::Retract { .. } => None,
        }
        .unwrap_or(0)
    }
}

/// The bytes of a list's text, counted whole.
fn list_bytes(items: &[String]) -> usize {
    items.iter().map(String::len).sum()
}

impl CollectionField {
    /// The bytes of text it holds.
    #[must_use]
    pub fn bytes(&self) -> usize {
        match self {
            Self::Name(s) => s.len(),
            Self::Archived(_) => 0,
        }
    }

    /// The last-write-wins key.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Name(_) => "name",
            Self::Archived(_) => "archived",
        }
    }
}

impl DeckField {
    /// The bytes of text it holds.
    #[must_use]
    pub fn bytes(&self) -> usize {
        match self {
            Self::Name(s) | Self::CodeLanguage(s) => s.len(),
            Self::Assessments(items) => list_bytes(items),
            Self::Collection(_) | Self::Nice(_) | Self::Parent(_) | Self::Archived(_) => 0,
        }
    }

    /// The last-write-wins key.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Name(_) => "name",
            Self::Collection(_) => "collection",
            Self::Parent(_) => "parent",
            Self::Archived(_) => "archived",
            Self::CodeLanguage(_) => "code_language",
            Self::Assessments(_) => "assessments",
            Self::Nice(_) => "nice",
        }
    }
}

impl CardField {
    /// The bytes of text it holds.
    #[must_use]
    pub fn bytes(&self) -> usize {
        match self {
            Self::Front(s) | Self::Back(s) | Self::Extra(s) => s.len(),
            Self::Tags(items) | Self::Choices(items) => list_bytes(items),
            Self::Source(mark) => mark.id.len(),
            Self::Draft(note) => note.as_ref().map_or(0, DraftNote::bytes),
            Self::Suggestion(change) => change.as_ref().map_or(0, Suggestion::bytes),
            Self::Deck(_)
            | Self::Kind(_)
            | Self::Suspended(_)
            | Self::Nice(_)
            | Self::SourceAnswers(_)
            | Self::Added(_) => 0,
        }
    }

    /// The last-write-wins key.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Deck(_) => "deck",
            Self::Kind(_) => "kind",
            Self::Front(_) => "front",
            Self::Back(_) => "back",
            Self::Extra(_) => "extra",
            Self::Tags(_) => "tags",
            Self::Suspended(_) => "suspended",
            Self::Choices(_) => "choices",
            Self::Nice(_) => "nice",
            Self::Source(_) => "source",
            Self::SourceAnswers(_) => "source_answers",
            Self::Added(_) => "added",
            Self::Draft(_) => "draft",
            Self::Suggestion(_) => "suggestion",
        }
    }
}

/// An entity that can be deleted.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntityRef {
    Collection(CollectionId),
    Deck(DeckId),
    Card(CardId),
}

/// One answer to one prompt. Reviews are only ever added, never changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub prompt: PromptRef,
    pub grade: Grade,
    pub mode: StudyMode,
    /// When the answer was given, by the reviewing device's wall clock.
    pub reviewed_at_ms: i64,
    pub duration_ms: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Hlc;
    use crate::ids::{CardId, CollectionId, DeckId, DeviceId, EventId, PromptKey, PromptRef};
    use crate::model::{CardKind, Grade, StudyMode};
    use uuid::Uuid;

    const DEVICE: &str = "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b";
    const CARD: &str = "01938a6e-1f2a-7b3c-8d4e-5f6a7b8c9d0e";
    const DECK: &str = "01938a6d-0000-7000-8000-000000000001";

    fn device() -> DeviceId {
        DeviceId::from_uuid(Uuid::parse_str(DEVICE).unwrap())
    }
    fn card() -> CardId {
        CardId::from_uuid(Uuid::parse_str(CARD).unwrap())
    }
    fn deck() -> DeckId {
        DeckId::from_uuid(Uuid::parse_str(DECK).unwrap())
    }
    fn event(seq: u64, op: Op) -> Event {
        Event {
            id: EventId { device: device(), seq },
            hlc: Hlc { wall_ms: 1_764_800_000_000, counter: 0, device: device() },
            op,
        }
    }

    #[test]
    fn set_card_json_is_stable() {
        let e = event(
            7,
            Op::SetCard {
                id: card(),
                fields: vec![
                    CardField::Deck(deck()),
                    CardField::Kind(CardKind::Cloze),
                    CardField::Front("fn {{c1::main}}()".into()),
                    CardField::Tags(vec!["rust".into()]),
                ],
            },
        );
        let expected = r#"{"id":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":7},"hlc":{"wall_ms":1764800000000,"counter":0,"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b"},"op":{"type":"set_card","id":"01938a6e-1f2a-7b3c-8d4e-5f6a7b8c9d0e","fields":[{"field":"deck","value":"01938a6d-0000-7000-8000-000000000001"},{"field":"kind","value":"cloze"},{"field":"front","value":"fn {{c1::main}}()"},{"field":"tags","value":["rust"]}]}}"#;
        assert_eq!(serde_json::to_string(&e).unwrap(), expected);
    }

    #[test]
    fn review_json_is_stable() {
        let e = event(
            8,
            Op::Review(Review {
                prompt: PromptRef { card: card(), key: PromptKey::cloze(1).unwrap() },
                grade: Grade::Good,
                mode: StudyMode::Flip,
                reviewed_at_ms: 1_764_800_060_000,
                duration_ms: 4_200,
            }),
        );
        let expected = r#"{"id":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":8},"hlc":{"wall_ms":1764800000000,"counter":0,"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b"},"op":{"type":"review","prompt":{"card":"01938a6e-1f2a-7b3c-8d4e-5f6a7b8c9d0e","key":"c1"},"grade":"good","mode":"flip","reviewed_at_ms":1764800060000,"duration_ms":4200}}"#;
        assert_eq!(serde_json::to_string(&e).unwrap(), expected);
    }

    #[test]
    fn delete_json_is_stable() {
        let e = event(9, Op::Delete { target: EntityRef::Deck(deck()), batch: None });
        let expected = r#"{"id":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":9},"hlc":{"wall_ms":1764800000000,"counter":0,"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b"},"op":{"type":"delete","target":{"kind":"deck","id":"01938a6d-0000-7000-8000-000000000001"}}}"#;
        assert_eq!(serde_json::to_string(&e).unwrap(), expected);
    }

    #[test]
    fn a_deletes_batch_is_written_and_read() {
        let batch = Some(EventId { device: device(), seq: 7 });
        let e = event(9, Op::Delete { target: EntityRef::Deck(deck()), batch });
        let expected = r#"{"id":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":9},"hlc":{"wall_ms":1764800000000,"counter":0,"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b"},"op":{"type":"delete","target":{"kind":"deck","id":"01938a6d-0000-7000-8000-000000000001"},"batch":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":7}}}"#;
        assert_eq!(serde_json::to_string(&e).unwrap(), expected);
        assert_eq!(serde_json::from_str::<Event>(expected).unwrap(), e);
    }

    #[test]
    fn retract_json_is_stable() {
        let review = EventId { device: device(), seq: 8 };
        let e = event(10, Op::Retract { review });
        let expected = r#"{"id":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":10},"hlc":{"wall_ms":1764800000000,"counter":0,"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b"},"op":{"type":"retract","review":{"device":"6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b","seq":8}}}"#;
        assert_eq!(serde_json::to_string(&e).unwrap(), expected);
    }

    fn every_op() -> Vec<Op> {
        let collection = CollectionId::new();
        vec![
            Op::SetCollection { id: collection, fields: vec![CollectionField::Name("Uni".into())] },
            Op::SetDeck {
                id: deck(),
                fields: vec![DeckField::Name("Rust".into()), DeckField::Collection(Some(collection))],
            },
            Op::SetDeck { id: deck(), fields: vec![DeckField::Collection(None)] },
            Op::SetCard {
                id: card(),
                fields: vec![
                    CardField::Deck(deck()),
                    CardField::Kind(CardKind::MultipleChoice),
                    CardField::Front("Q".into()),
                    CardField::Back("A".into()),
                    CardField::Extra("more".into()),
                    CardField::Tags(vec![]),
                    CardField::Suspended(true),
                    CardField::Choices(vec!["B".into(), "C".into()]),
                ],
            },
            Op::Delete { target: EntityRef::Collection(collection), batch: None },
            Op::Delete { target: EntityRef::Card(card()), batch: None },
            Op::Delete { target: EntityRef::Deck(deck()), batch: Some(EventId { device: device(), seq: 3 }) },
            Op::Review(Review {
                prompt: PromptRef { card: card(), key: PromptKey::Back },
                grade: Grade::Again,
                mode: StudyMode::Match,
                reviewed_at_ms: -5,
                duration_ms: 0,
            }),
            Op::Retract { review: EventId { device: device(), seq: 3 } },
        ]
    }

    #[test]
    fn every_op_round_trips() {
        for (seq, op) in (1..).zip(every_op()) {
            let e = event(seq, op);
            let json = serde_json::to_string(&e).unwrap();
            assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), e, "{json}");
        }
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let good =
            serde_json::to_value(event(1, Op::Delete { target: EntityRef::Card(card()), batch: None }))
                .unwrap();
        for path in [&["future"][..], &["op", "future"][..], &["hlc", "future"][..]] {
            let mut bad = good.clone();
            let mut at = &mut bad;
            for key in &path[..path.len() - 1] {
                at = at.get_mut(*key).unwrap();
            }
            at.as_object_mut().unwrap().insert(path[path.len() - 1].into(), 1.into());
            assert!(serde_json::from_value::<Event>(bad).is_err(), "accepted extra field at {path:?}");
        }
        let mut bad_review = serde_json::to_value(event(
            2,
            Op::Review(Review {
                prompt: PromptRef { card: card(), key: PromptKey::Front },
                grade: Grade::Easy,
                mode: StudyMode::Typed,
                reviewed_at_ms: 1,
                duration_ms: 1,
            }),
        ))
        .unwrap();
        bad_review["op"].as_object_mut().unwrap().insert("future".into(), 1.into());
        assert!(serde_json::from_value::<Event>(bad_review).is_err());
        let unknown_field = r#"{"field":"colour","value":"red"}"#;
        assert!(serde_json::from_str::<CardField>(unknown_field).is_err());
    }

    #[test]
    fn field_names_are_unique_per_entity() {
        let card_fields = [
            CardField::Deck(deck()),
            CardField::Kind(CardKind::Basic),
            CardField::Front(String::new()),
            CardField::Back(String::new()),
            CardField::Extra(String::new()),
            CardField::Tags(vec![]),
            CardField::Suspended(false),
            CardField::Choices(vec![]),
            CardField::Nice(false),
            CardField::Source(SourceMark { id: String::new(), version: 0 }),
            CardField::SourceAnswers(0),
            CardField::Added(0),
            CardField::Draft(None),
            CardField::Suggestion(None),
        ];
        let names: std::collections::BTreeSet<_> = card_fields.iter().map(CardField::name).collect();
        assert_eq!(names.len(), card_fields.len());
        let deck_names: std::collections::BTreeSet<_> =
            [DeckField::Name(String::new()), DeckField::Collection(None)]
                .iter()
                .map(DeckField::name)
                .collect();
        assert_eq!(deck_names.len(), 2);
        assert_eq!(CollectionField::Name(String::new()).name(), "name");
        assert_eq!(CardField::Front(String::new()).name(), "front");
    }
}
