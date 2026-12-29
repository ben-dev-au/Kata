// SPDX-License-Identifier: AGPL-3.0-or-later
//! One change to several decks at once (decisions 194 and 195): moving,
//! archiving and deleting them, and deleting a collection with its decks.
//! Each is written whole or not at all. A deck takes everything inside it,
//! so one chosen along with a deck above it goes with that one.

use std::collections::HashSet;

use rusqlite::params;
use uuid::Uuid;

use super::apply::{DECK_IS_LIVE, Table};
use super::organise::DeleteCounts;
use super::tree::subtree;
use super::{Library, position};
use crate::error::{CoreError, Result};
use crate::event::{DeckField, EntityRef, Op};
use crate::ids::{CardId, CollectionId, DeckId, EventId};

impl Library {
    /// Moves a deck inside `parent`, or to the top of `collection` when
    /// `parent` is `None`. Inside a deck it takes that deck's collection.
    ///
    /// # Errors
    /// `NotFound` if a deck or the collection isn't live; `InvalidInput` for
    /// a move into the deck itself or a deck inside it.
    pub fn move_deck(
        &mut self,
        id: DeckId,
        parent: Option<DeckId>,
        collection: Option<CollectionId>,
    ) -> Result<()> {
        self.move_decks(&[id], parent, collection)
    }

    /// Moves several decks as [`Library::move_deck`] moves one, all or none.
    ///
    /// # Errors
    /// As [`Library::move_deck`], for any of them.
    pub fn move_decks(
        &mut self,
        ids: &[DeckId],
        parent: Option<DeckId>,
        collection: Option<CollectionId>,
    ) -> Result<()> {
        self.in_write(|lib| {
            if let Some(parent) = parent {
                lib.require_live(Table::Decks, parent.as_uuid(), "deck")?;
            }
            for id in lib.outermost(ids)? {
                let fields = match parent {
                    Some(parent) => {
                        if subtree(&lib.conn, id.as_uuid())?.contains(&parent.as_uuid()) {
                            return Err(CoreError::InvalidInput("A deck can't go inside itself.".into()));
                        }
                        vec![DeckField::Parent(Some(parent))]
                    }
                    None => vec![DeckField::Parent(None), DeckField::Collection(collection)],
                };
                lib.set_deck(id, fields)?;
            }
            Ok(())
        })
    }

    /// Moves several decks to the top of a new collection called `name`.
    ///
    /// # Errors
    /// As [`Library::move_decks`], and `InvalidInput` for no decks; then no
    /// collection is made.
    pub fn move_decks_to_new(&mut self, ids: &[DeckId], name: &str) -> Result<CollectionId> {
        if ids.is_empty() {
            return Err(CoreError::InvalidInput("no decks to move".into()));
        }
        self.in_write(|lib| {
            let made = lib.create_collection(name)?;
            lib.move_decks(ids, None, Some(made))?;
            Ok(made)
        })
    }

    /// Archives several decks, all or none.
    ///
    /// # Errors
    /// `NotFound` if one isn't live.
    pub fn archive_decks(&mut self, ids: &[DeckId]) -> Result<()> {
        self.in_write(|lib| {
            for id in lib.outermost(ids)? {
                lib.set_archived(EntityRef::Deck(id), true)?;
            }
            Ok(())
        })
    }

    /// What [`Library::delete_tree`] would take. Changes nothing.
    ///
    /// # Errors
    /// `NotFound` if the deck isn't live.
    pub fn delete_counts(&self, id: DeckId) -> Result<DeleteCounts> {
        self.deck_counts(&[id])
    }

    /// What [`Library::delete_decks`] would take: the decks, every deck
    /// inside them (archived ones too) and their live cards.
    ///
    /// # Errors
    /// `NotFound` if one isn't live.
    pub fn deck_counts(&self, ids: &[DeckId]) -> Result<DeleteCounts> {
        self.counts_of(&self.with_inside(&self.outermost(ids)?)?)
    }

    /// What [`Library::delete_collection`] would take.
    ///
    /// # Errors
    /// `NotFound` if the collection isn't live.
    pub fn collection_counts(&self, id: CollectionId) -> Result<DeleteCounts> {
        self.require_live(Table::Collections, id.as_uuid(), "collection")?;
        self.counts_of(&self.decks_in(id)?)
    }

    /// Deletes a deck with every deck inside it and all their cards, in one
    /// go, and says how many of each it took (counted first).
    ///
    /// # Errors
    /// `NotFound` if the deck isn't live.
    pub fn delete_tree(&mut self, id: DeckId) -> Result<DeleteCounts> {
        self.delete_decks(&[id])
    }

    /// Deletes several decks as [`Library::delete_tree`] deletes one, all or
    /// none. Each is a delete of its own, so Recently deleted lists each
    /// apart, even one that was in another before.
    ///
    /// # Errors
    /// `NotFound` if one isn't live.
    pub fn delete_decks(&mut self, ids: &[DeckId]) -> Result<DeleteCounts> {
        // Under the write lock, so what is chosen is still the tree when written.
        self.in_write(|lib| {
            let trees: Vec<_> = lib
                .outermost(ids)?
                .into_iter()
                .map(|deck| lib.live_subtree(deck.as_uuid()))
                .collect::<Result<_>>()?;
            lib.delete_all(&trees, None)
        })
    }

    /// Deletes a collection with every deck in it, archived ones too, and
    /// all their cards. Recently deleted lists it once, and brings it all
    /// back. [`Library::delete`] deletes one alone and keeps its decks.
    ///
    /// # Errors
    /// `NotFound` if the collection isn't live.
    pub fn delete_collection(&mut self, id: CollectionId) -> Result<DeleteCounts> {
        self.in_write(|lib| {
            lib.require_live(Table::Collections, id.as_uuid(), "collection")?;
            let decks = lib.decks_in(id)?;
            lib.delete_all(&[decks], Some(id))
        })
    }

    /// Deletes each of `trees` (decks, each before what it holds) with their
    /// cards, then the collection holding them, in one write at one time.
    /// Each tree is a delete of its own; the collection goes with the first.
    /// Runs inside `in_write`.
    fn delete_all(&mut self, trees: &[Vec<Uuid>], collection: Option<CollectionId>) -> Result<DeleteCounts> {
        debug_assert!(!self.conn.is_autocommit(), "delete_all runs inside in_write");
        let (_, first) = position(&self.conn, self.device)?;
        let mut ops = Vec::new();
        let (mut decks, mut cards) = (0u32, 0u32);
        let mut stmt = self.conn.prepare_cached(
            // Every card with activity since its last delete, as `delete` takes.
            "SELECT id, live FROM cards WHERE deck = ?1 AND touch IS NOT NULL
             AND (deleted IS NULL OR touch > deleted) ORDER BY id",
        )?;
        for tree in trees {
            // Named after its first event, as any delete is.
            let batch = Some(EventId { device: self.device, seq: first + ops.len() as u64 });
            for deck in tree {
                for row in
                    stmt.query_map(params![deck], |r| Ok((r.get::<_, Uuid>(0)?, r.get::<_, bool>(1)?)))?
                {
                    let (card, live) = row?;
                    cards += u32::from(live);
                    ops.push(Op::Delete { target: EntityRef::Card(CardId::from_uuid(card)), batch });
                }
            }
            // Inner decks first, so the parent goes last.
            ops.extend(
                tree.iter()
                    .rev()
                    .map(|deck| Op::Delete { target: EntityRef::Deck(DeckId::from_uuid(*deck)), batch }),
            );
            decks = decks.saturating_add(u32::try_from(tree.len()).unwrap_or(u32::MAX));
        }
        drop(stmt);
        ops.extend(collection.map(|id| Op::Delete { target: EntityRef::Collection(id), batch: None }));
        self.commit(ops)?;
        Ok(DeleteCounts { decks, cards })
    }

    fn counts_of(&self, decks: &[Uuid]) -> Result<DeleteCounts> {
        Ok(DeleteCounts {
            decks: u32::try_from(decks.len()).unwrap_or(u32::MAX),
            cards: self.live_cards_in(decks)?,
        })
    }

    /// Those of `ids` not inside another of them, each once, as given.
    fn outermost(&self, ids: &[DeckId]) -> Result<Vec<DeckId>> {
        let mut inside = HashSet::new();
        for id in ids {
            self.require_live(Table::Decks, id.as_uuid(), "deck")?;
            inside.extend(subtree(&self.conn, id.as_uuid())?.into_iter().filter(|d| *d != id.as_uuid()));
        }
        let mut seen = HashSet::new();
        Ok(ids.iter().copied().filter(|id| !inside.contains(&id.as_uuid()) && seen.insert(*id)).collect())
    }

    /// The decks with every live deck inside them, each before what it holds.
    fn with_inside(&self, decks: &[DeckId]) -> Result<Vec<Uuid>> {
        let mut all = Vec::new();
        for deck in decks {
            all.extend(self.live_subtree(deck.as_uuid())?);
        }
        Ok(all)
    }

    /// The live decks in a collection, archived ones too, each before what it holds.
    pub(super) fn decks_in(&self, collection: CollectionId) -> Result<Vec<Uuid>> {
        let sql = format!(
            "SELECT d.id FROM decks d WHERE d.tree_collection = ?1 AND {DECK_IS_LIVE} ORDER BY d.path_key, d.id"
        );
        Ok(self
            .conn
            .prepare_cached(&sql)?
            .query_map(params![collection.as_uuid()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The names of the top decks in no collection that hold a live card,
    /// archived ones too: an import never mixes another file's into them.
    ///
    /// # Errors
    /// Database errors.
    pub fn loose_decks_in_use(&self) -> Result<HashSet<String>> {
        let sql = format!(
            "SELECT d.id, d.name FROM decks d
                  LEFT JOIN collections col ON col.id = d.tree_collection AND col.live = 1
             WHERE col.id IS NULL AND d.tree_parent IS NULL AND {DECK_IS_LIVE}"
        );
        let decks: Vec<(Uuid, String)> = self
            .conn
            .prepare_cached(&sql)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut used = HashSet::new();
        for (deck, name) in decks {
            if self.live_cards_in(&self.live_subtree(deck)?)? > 0 {
                used.insert(name);
            }
        }
        Ok(used)
    }
}
