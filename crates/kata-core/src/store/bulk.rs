// SPDX-License-Identifier: AGPL-3.0-or-later
//! Changes to many cards at once, as other apps send them, each in one
//! commit: all of it written, or none. Also the reads they check against:
//! every tag in use, and the fronts a deck holds.

use std::collections::HashSet;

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

    /// The tags on the cards a list shows (drafts have a list of their own),
    /// in `deck` with the decks inside it, or in the whole library for
    /// `None`: each once, case aside, A to Z.
    ///
    /// # Errors
    /// Database errors.
    pub fn tags_used(&self, deck: Option<DeckId>) -> Result<Vec<String>> {
        let within = match deck {
            None => String::new(),
            Some(_) => format!(" AND k.deck IN ({})", super::tree::subtree_sql("?1")),
        };
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT DISTINCT t.value FROM cards k, json_each(k.tags) t
             WHERE k.live = 1 AND k.draft IS NULL AND k.tags != '[]'{within} ORDER BY t.value"
        ))?;
        let deck = deck.map(|d| d.as_uuid());
        let mut tags: Vec<(String, String)> = stmt
            .query_map(rusqlite::params_from_iter(deck.iter()), |r| r.get::<_, String>(0))?
            .map(|tag| tag.map(|tag| (super::fold::lower_text(&tag), tag)))
            .collect::<rusqlite::Result<_>>()?;
        // Read in byte order, so of `Cells` and `cells` the capital stays.
        tags.sort_by(|a, b| a.0.cmp(&b.0));
        tags.dedup_by(|a, b| a.0 == b.0);
        Ok(tags.into_iter().map(|(_, tag)| tag).collect())
    }

    /// Which of `among` are the front of a live card (drafts included) in
    /// `deck`, with the decks inside it when `children`, or in the whole
    /// library for `None`. Only the fronts asked about are looked for, so a
    /// check of one note doesn't read every front in the library.
    ///
    /// # Errors
    /// Database errors.
    pub fn fronts_taken(
        &self,
        deck: Option<DeckId>,
        children: bool,
        among: &[String],
    ) -> Result<HashSet<String>> {
        /// Fronts looked for in one query, well inside SQLite's limit on bound values.
        const AT_ONCE: usize = 500;
        let scope = match (deck, children) {
            (None, _) => String::new(),
            (Some(_), false) => " AND deck = ?1".to_owned(),
            (Some(_), true) => format!(" AND deck IN ({})", super::tree::subtree_sql("?1")),
        };
        let first = usize::from(deck.is_some()) + 1;
        let mut taken = HashSet::new();
        for chunk in among.chunks(AT_ONCE) {
            let marks: Vec<String> = (first..first + chunk.len()).map(|n| format!("?{n}")).collect();
            let sql =
                format!("SELECT front FROM cards WHERE live = 1{scope} AND front IN ({})", marks.join(","));
            let mut values: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk.len() + 1);
            let uuid = deck.map(|d| d.as_uuid());
            if let Some(uuid) = &uuid {
                values.push(uuid);
            }
            values.extend(chunk.iter().map(|f| f as &dyn rusqlite::ToSql));
            let mut stmt = self.conn.prepare_cached(&sql)?;
            let rows = stmt.query_map(values.as_slice(), |r| r.get::<_, String>(0))?;
            for front in rows {
                taken.insert(front?);
            }
        }
        Ok(taken)
    }
}
