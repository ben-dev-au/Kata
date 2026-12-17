// SPDX-License-Identifier: AGPL-3.0-or-later
//! Changes to many cards at once, as other apps send them, each in one
//! commit: all of it written, or none. Also the reads they check against:
//! every tag in use, and the fronts a deck holds.

use std::collections::HashSet;

use rusqlite::params;

use super::codec::card_field_value;
use super::{Library, Table};
use crate::error::Result;
use crate::event::{CardField, EntityRef, Op};
use crate::ids::{CardId, DeckId};

impl Library {
    /// Sets each card's fields, in one commit; fields a card already holds
    /// are left out, and a card left nothing to change writes nothing.
    ///
    /// # Errors
    /// `NotFound` naming the first card that isn't live, or a deck one is
    /// moved to; nothing is written then.
    pub fn edit_cards(&mut self, edits: Vec<(CardId, Vec<CardField>)>) -> Result<()> {
        self.in_write(|lib| {
            let mut ops = Vec::with_capacity(edits.len());
            for (id, fields) in edits {
                lib.require_live(Table::Cards, id.as_uuid(), "card")?;
                let fields = lib
                    .changed(Table::Cards, id.as_uuid(), fields, |f| Ok((f.name(), card_field_value(f)?)))?;
                for field in &fields {
                    if let CardField::Deck(deck) = field {
                        lib.require_live(Table::Decks, deck.as_uuid(), "deck")?;
                    }
                }
                if !fields.is_empty() {
                    ops.push(Op::SetCard { id, fields });
                }
            }
            if !ops.is_empty() {
                lib.commit(ops)?;
            }
            Ok(())
        })
    }

    /// Deletes the cards in one commit, so Recently deleted lists them as
    /// one entry and one restore brings them all back.
    ///
    /// # Errors
    /// `NotFound` naming the first card that isn't live; nothing is
    /// deleted then.
    pub fn delete_cards(&mut self, ids: &[CardId]) -> Result<()> {
        self.in_write(|lib| {
            let mut ops = Vec::with_capacity(ids.len());
            for &id in ids {
                lib.require_live(Table::Cards, id.as_uuid(), "card")?;
                ops.push(Op::Delete { target: EntityRef::Card(id), batch: None });
            }
            if !ops.is_empty() {
                lib.commit(ops)?;
            }
            Ok(())
        })
    }

    /// Every tag on a live card, each once, sorted.
    ///
    /// # Errors
    /// Database errors.
    pub fn tags(&self) -> Result<Vec<String>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT DISTINCT t.value FROM cards k, json_each(k.tags) t
                 WHERE k.live = 1 AND k.tags != '[]' ORDER BY t.value",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The fronts of the live cards (drafts included) in `deck`, with the
    /// decks inside it when `children`, or in the whole library for `None`:
    /// read once, so checking many cards against them is a lookup each.
    ///
    /// # Errors
    /// Database errors.
    pub fn fronts(&self, deck: Option<DeckId>, children: bool) -> Result<HashSet<String>> {
        let sql = match (deck, children) {
            (None, _) => "SELECT front FROM cards WHERE live = 1".to_owned(),
            (Some(_), false) => "SELECT front FROM cards WHERE live = 1 AND deck = ?1".to_owned(),
            (Some(_), true) => {
                format!(
                    "SELECT front FROM cards WHERE live = 1 AND deck IN ({})",
                    super::tree::subtree_sql("?1")
                )
            }
        };
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = match deck {
            None => stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?,
            Some(deck) => {
                stmt.query_map(params![deck.as_uuid()], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            }
        };
        Ok(rows)
    }
}
