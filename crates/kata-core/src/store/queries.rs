// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read models.

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use uuid::Uuid;

use super::Library;
use super::apply::DECK_IS_LIVE;
use super::codec::{kind_from_text, list_from_json};
use crate::error::{CoreError, Result};
use crate::ids::{CardId, CollectionId, DeckId, PromptKey, PromptRef};
use crate::model::CardKind;
use crate::scheduler::{Memory, PromptSchedule};

/// Everything about one card, with the schedule of each prompt it asks now.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct CardDetail {
    pub id: CardId,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub tags: Vec<String>,
    pub suspended: bool,
    pub choices: Vec<String>,
    /// Active prompts in card order: front, back, then clozes by number.
    pub prompts: Vec<(PromptKey, PromptSchedule)>,
}

/// A live deck with its counts. Counts leave out suspended cards.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DeckSummary {
    pub id: DeckId,
    pub name: String,
    /// `None` when the deck has no collection, or its collection is deleted.
    pub collection: Option<CollectionId>,
    /// Active prompts due now.
    pub due: u32,
    /// Active prompts never reviewed.
    pub new: u32,
    /// Cards in the deck, suspended ones included.
    pub total: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CollectionSummary {
    pub id: CollectionId,
    pub name: String,
}

/// Where to look for the next prompt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    All,
    Deck(DeckId),
}

/// What the review screen needs to ask one prompt.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PromptView {
    pub prompt: PromptRef,
    pub deck: DeckId,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
}

/// One line of a deck's card list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CardRow {
    pub id: CardId,
    pub kind: CardKind,
    pub front: String,
    pub suspended: bool,
}

/// SQL for "card `k` can be studied": live, complete and not suspended.
const STUDYABLE: &str = "k.live = 1 AND k.kind IS NOT NULL AND k.deck IS NOT NULL AND k.suspended = 0";

impl Library {
    /// A live, complete card. A card whose creating event hasn't arrived yet
    /// (only a later edit has) is not complete.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn card(&self, id: CardId) -> Result<Option<CardDetail>> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT deck, kind, front, back, extra, tags, suspended, choices FROM cards
                 WHERE id = ?1 AND live = 1 AND deck IS NOT NULL AND kind IS NOT NULL",
            )?
            .query_row(params![id.as_uuid()], |r| {
                Ok((
                    r.get::<_, Uuid>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, bool>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .optional()?;
        let Some((deck, kind, front, back, extra, tags, suspended, choices)) = row else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT key, {SCHEDULE_COLUMNS} FROM prompts WHERE card = ?1 AND active = 1 ORDER BY ord"
        ))?;
        let mut prompts = Vec::new();
        for row in
            stmt.query_map(params![id.as_uuid()], |r| Ok((r.get::<_, String>(0)?, schedule_from_row(r, 1)?)))?
        {
            let (key, schedule) = row?;
            prompts.push((parse_key(&key)?, schedule));
        }
        Ok(Some(CardDetail {
            id,
            deck: DeckId::from_uuid(deck),
            kind: kind_from_text(&kind)?,
            front,
            back,
            extra,
            tags: list_from_json(&tags)?,
            suspended,
            choices: list_from_json(&choices)?,
            prompts,
        }))
    }

    /// Live decks by name, with due, new and total counts.
    ///
    /// # Errors
    /// Database errors.
    pub fn decks(&self) -> Result<Vec<DeckSummary>> {
        let now = self.wall.now_ms();
        let sql = format!(
            "SELECT d.id, d.name, c.id,
               (SELECT COUNT(*) FROM prompts p JOIN cards k ON k.id = p.card
                WHERE k.deck = d.id AND {STUDYABLE} AND p.active = 1 AND p.due <= ?1),
               (SELECT COUNT(*) FROM prompts p JOIN cards k ON k.id = p.card
                WHERE k.deck = d.id AND {STUDYABLE} AND p.active = 1 AND p.due IS NULL),
               (SELECT COUNT(*) FROM cards k WHERE k.deck = d.id AND k.live = 1 AND k.kind IS NOT NULL)
             FROM decks d LEFT JOIN collections c ON c.id = d.collection AND c.live = 1
             WHERE {DECK_IS_LIVE}
             ORDER BY d.name, d.id"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params![now], |r| {
            Ok(DeckSummary {
                id: DeckId::from_uuid(r.get(0)?),
                name: r.get(1)?,
                collection: r.get::<_, Option<Uuid>>(2)?.map(CollectionId::from_uuid),
                due: r.get(3)?,
                new: r.get(4)?,
                total: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Live collections by name.
    ///
    /// # Errors
    /// Database errors.
    pub fn collections(&self) -> Result<Vec<CollectionSummary>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT id, name FROM collections WHERE live = 1 ORDER BY name, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(CollectionSummary { id: CollectionId::from_uuid(r.get(0)?), name: r.get(1)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The prompt to ask next: the most overdue prompt that is due now, or
    /// else the first new prompt (by card, then card order).
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn next_prompt(&self, scope: Scope) -> Result<Option<PromptView>> {
        let deck = match scope {
            Scope::All => None,
            Scope::Deck(d) => Some(d.as_uuid()),
        };
        let pick = |filter: &str, order: &str| -> Result<Option<(Uuid, String)>> {
            let sql = format!(
                "SELECT p.card, p.key FROM prompts p JOIN cards k ON k.id = p.card
                 WHERE p.active = 1 AND {filter} AND {STUDYABLE} AND (?2 IS NULL OR k.deck = ?2)
                 ORDER BY {order} LIMIT 1"
            );
            Ok(self
                .conn
                .prepare_cached(&sql)?
                .query_row(params![self.wall.now_ms(), deck], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?)
        };
        let found = match pick("p.due <= ?1", "p.due, p.card, p.ord")? {
            Some(found) => Some(found),
            None => pick("p.due IS NULL", "p.card, p.ord")?,
        };
        let Some((card, key)) = found else { return Ok(None) };
        let row = self
            .conn
            .prepare_cached("SELECT deck, kind, front, back, extra, choices FROM cards WHERE id = ?1")?
            .query_row(params![card], |r| {
                Ok((
                    r.get::<_, Uuid>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?;
        let (deck, kind, front, back, extra, choices) = row;
        Ok(Some(PromptView {
            prompt: PromptRef { card: CardId::from_uuid(card), key: parse_key(&key)? },
            deck: DeckId::from_uuid(deck),
            kind: kind_from_text(&kind)?,
            front,
            back,
            extra,
            choices: list_from_json(&choices)?,
        }))
    }

    /// Up to `limit` of a deck's live cards, by id, starting after `after`.
    /// Pass the last id of one page as `after` to get the next.
    ///
    /// # Errors
    /// Database or decoding errors.
    pub fn cards_page(&self, deck: DeckId, after: Option<CardId>, limit: u32) -> Result<Vec<CardRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, kind, front, suspended FROM cards
             WHERE deck = ?1 AND live = 1 AND kind IS NOT NULL AND (?2 IS NULL OR id > ?2)
             ORDER BY id LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![deck.as_uuid(), after.map(|a| a.as_uuid()), limit], |r| {
            Ok((r.get::<_, Uuid>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?))
        })?;
        let mut page = Vec::new();
        for row in rows {
            let (id, kind, front, suspended) = row?;
            page.push(CardRow { id: CardId::from_uuid(id), kind: kind_from_text(&kind)?, front, suspended });
        }
        Ok(page)
    }

    /// Whether the card asks this prompt now.
    pub(super) fn prompt_active(&self, prompt: PromptRef) -> Result<bool> {
        let active: Option<bool> = self
            .conn
            .prepare_cached("SELECT active FROM prompts WHERE card = ?1 AND key = ?2")?
            .query_row(params![prompt.card.as_uuid(), prompt.key.to_string()], |r| r.get(0))
            .optional()?;
        Ok(active == Some(true))
    }

    /// A prompt's stored schedule.
    pub(super) fn schedule(&self, prompt: PromptRef) -> Result<Option<PromptSchedule>> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT {SCHEDULE_COLUMNS} FROM prompts WHERE card = ?1 AND key = ?2"))?
            .query_row(params![prompt.card.as_uuid(), prompt.key.to_string()], |r| schedule_from_row(r, 0))
            .optional()?)
    }
}

const SCHEDULE_COLUMNS: &str = "due, last_review, reps, lapses, stability, difficulty, stability_fast";

/// Reads [`SCHEDULE_COLUMNS`] starting at column `at`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "memory values were stored from f32, so they round-trip exactly"
)]
fn schedule_from_row(r: &Row<'_>, at: usize) -> rusqlite::Result<PromptSchedule> {
    let stability: Option<f64> = r.get(at + 4)?;
    let difficulty: Option<f64> = r.get(at + 5)?;
    let stability_fast: Option<f64> = r.get(at + 6)?;
    let memory = match (stability, difficulty, stability_fast) {
        (Some(s), Some(d), Some(f)) => {
            Some(Memory { stability: s as f32, difficulty: d as f32, stability_fast: f as f32 })
        }
        _ => None,
    };
    Ok(PromptSchedule {
        memory,
        due_ms: r.get(at)?,
        last_review_ms: r.get(at + 1)?,
        reps: r.get(at + 2)?,
        lapses: r.get(at + 3)?,
    })
}

fn parse_key(text: &str) -> Result<PromptKey> {
    text.parse().map_err(|_| CoreError::InvalidInput(format!("stored prompt key {text:?} is malformed")))
}
