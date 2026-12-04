// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read models.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::Library;
use super::apply::DECK_IS_LIVE;
use super::codec::{kind_from_text, list_from_json};
use crate::error::Result;
use crate::ids::{CardId, CollectionId, DeckId};
use crate::model::CardKind;

/// Everything about one card.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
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
}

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
                    r.get::<_, uuid::Uuid>(0)?,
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
        }))
    }

    /// A live deck's name. Temporary: replaced by `decks()`.
    ///
    /// # Errors
    /// Database errors.
    pub fn deck_name(&self, id: DeckId) -> Result<Option<String>> {
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT d.name FROM decks d WHERE d.id = ?1 AND {DECK_IS_LIVE}"))?
            .query_row(params![id.as_uuid()], |r| r.get(0))
            .optional()?)
    }

    /// A live deck's collection. Temporary: replaced by `decks()`.
    ///
    /// # Errors
    /// Database errors.
    pub fn deck_collection(&self, id: DeckId) -> Result<Option<CollectionId>> {
        let found: Option<Option<uuid::Uuid>> = self
            .conn
            .prepare_cached(&format!(
                "SELECT c.id FROM decks d LEFT JOIN collections c ON c.id = d.collection AND c.live = 1
                 WHERE d.id = ?1 AND {DECK_IS_LIVE}"
            ))?
            .query_row(params![id.as_uuid()], |r| r.get(0))
            .optional()?;
        Ok(found.flatten().map(CollectionId::from_uuid))
    }
}
