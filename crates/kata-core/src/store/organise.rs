// SPDX-License-Identifier: AGPL-3.0-or-later
//! Organising decks: archiving, and Recently deleted (decisions 115 to 118
//! and 122). Moving and deleting them is in `several.rs`.
//!
//! Recently deleted needs no events of its own. Every row keeps the clock of
//! its latest delete, and the id that delete's events share. So what one
//! delete took is every row last deleted with the same id as the thing
//! deleted, and inside it. Deletes from before they carried an id are told
//! apart by their device and wall time instead.
//! Every device works that out the same way from the same rows.

use kata_render::{blank_clozes, without_boxes};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

use super::Library;
use super::apply::Table;
use super::codec::{hlc_from_key, kind_from_text};
use crate::error::{CoreError, Result};
use crate::event::{CardField, CollectionField, DeckField, EntityRef, Op};
use crate::ids::{CardId, CollectionId, DeckId};
use crate::model::CardKind;
use crate::scheduler::DAY_MS;

/// How long Recently deleted keeps a delete (decision 122).
pub const KEPT_DAYS: i64 = 30;

/// What a delete takes: decks with every deck inside them, and their cards.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
pub struct DeleteCounts {
    pub decks: u32,
    pub cards: u32,
}

/// One delete in Recently deleted.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Deleted {
    /// The delete's wall time.
    pub at: i64,
    /// What was deleted: restoring it brings back all the delete took.
    pub what: EntityRef,
    /// Its name, or a card's front's first line.
    pub name: String,
    /// For a card, the name of the deck it was in, once both are known: two
    /// cloze cards can be listed by the same blank. `None` when cards deleted
    /// together came from several decks.
    pub deck: Option<String>,
    /// The decks it took, itself included for a deck.
    pub decks: u32,
    /// The cards it took.
    pub cards: u32,
}

/// One deck or collection archived itself, for the Archived view.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Archived {
    pub what: EntityRef,
    pub name: String,
    /// The live decks it holds, itself included for a deck.
    pub decks: u32,
    /// The live cards in those decks.
    pub cards: u32,
}

/// Each shared batch's loose cards, worked out once while listing.
type Loose = std::collections::HashMap<String, Vec<Uuid>>;

/// One delete, from a deleted row: the id its events share, or for a delete
/// written before deletes carried one, its device and wall time.
#[derive(Clone, PartialEq, Eq)]
enum Batch {
    Shared(String),
    Clock { wall_ms: i64, device: Uuid },
}

impl Batch {
    /// The delete a row was last part of, from its `deleted` and
    /// `delete_batch` columns.
    fn of(key: &[u8], shared: Option<String>) -> Result<Self> {
        if let Some(id) = shared {
            return Ok(Self::Shared(id));
        }
        let hlc = hlc_from_key(key)?;
        Ok(Self::Clock { wall_ms: hlc.wall_ms, device: hlc.device.as_uuid() })
    }
}

impl Library {
    /// Archives or restores a deck or a collection. Each keeps its own flag:
    /// restoring one never restores what was archived inside it.
    ///
    /// # Errors
    /// `NotFound` if it isn't live; `InvalidInput` for a card.
    pub fn set_archived(&mut self, target: EntityRef, archived: bool) -> Result<()> {
        match target {
            EntityRef::Deck(deck) => self.set_deck(deck, vec![DeckField::Archived(archived)]),
            EntityRef::Collection(c) => self.set_collection(c, vec![CollectionField::Archived(archived)]),
            EntityRef::Card(_) => Err(CoreError::InvalidInput("a card can't be archived".into())),
        }
    }

    /// The deletes of the last 30 days before `now_ms`, newest first.
    ///
    /// # Errors
    /// Database errors.
    pub fn recently_deleted(&self, now_ms: i64) -> Result<Vec<Deleted>> {
        let since = now_ms - KEPT_DAYS * DAY_MS;
        let mut found = Vec::new();
        let mut loose = Loose::default();
        for (table, what) in
            [(Table::Collections, "collection"), (Table::Decks, "deck"), (Table::Cards, "card")]
        {
            let sql = format!(
                "SELECT id, deleted, delete_batch FROM {} WHERE live = 0 AND deleted IS NOT NULL",
                table.name()
            );
            let rows: Vec<(Uuid, Vec<u8>, Option<String>)> = self
                .conn
                .prepare_cached(&sql)?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (id, key, shared) in rows {
                let at = hlc_from_key(&key)?.wall_ms;
                if at <= since {
                    continue;
                }
                let batch = Batch::of(&key, shared)?;
                let target = match what {
                    "collection" => EntityRef::Collection(CollectionId::from_uuid(id)),
                    "deck" => EntityRef::Deck(DeckId::from_uuid(id)),
                    _ => EntityRef::Card(CardId::from_uuid(id)),
                };
                // Part of a bigger delete: listed under that one.
                if self.taken_with_another(target, &batch, &mut loose)? {
                    continue;
                }
                let (decks, cards) = self.taken(target, &batch, &mut loose)?;
                // A deck a card kept on Home, with nothing else of its delete left to bring back.
                if self.live(table, id)? && decks.len() <= 1 && cards.is_empty() {
                    continue;
                }
                found.push(Deleted {
                    at,
                    what: target,
                    name: self.name_of(target)?,
                    deck: if matches!(target, EntityRef::Card(_)) { self.deck_shared(&cards)? } else { None },
                    decks: count(decks.len()),
                    cards: count(cards.len()),
                });
            }
        }
        // Decks deleted together, A to Z.
        found.sort_by_cached_key(|d| (std::cmp::Reverse(d.at), super::fold::sort_key(&d.name), d.what));
        Ok(found)
    }

    /// The decks and collections archived themselves, by name (marks and
    /// case folded), each with the live decks and cards it holds. A deck
    /// hidden only by an archived parent isn't listed on its own.
    ///
    /// # Errors
    /// Storage errors.
    pub fn archived(&self) -> Result<Vec<Archived>> {
        let mut found = Vec::new();
        let decks_sql = format!(
            "SELECT d.id, d.name FROM decks d WHERE d.archived = 1 AND {}",
            super::apply::DECK_IS_LIVE
        );
        let decks: Vec<(Uuid, String)> = self
            .conn
            .prepare_cached(&decks_sql)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (deck, name) in decks {
            let held = self.live_subtree(deck)?;
            found.push(Archived {
                what: EntityRef::Deck(DeckId::from_uuid(deck)),
                name,
                decks: count(held.len()),
                cards: self.live_cards_in(&held)?,
            });
        }
        let collections: Vec<(Uuid, String)> = self
            .conn
            .prepare_cached("SELECT id, name FROM collections WHERE archived = 1 AND live = 1")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (collection, name) in collections {
            let held = self.decks_in(CollectionId::from_uuid(collection))?;
            found.push(Archived {
                what: EntityRef::Collection(CollectionId::from_uuid(collection)),
                name,
                decks: count(held.len()),
                cards: self.live_cards_in(&held)?,
            });
        }
        found.sort_by_cached_key(|a| (super::fold::sort_key(&a.name), a.what));
        Ok(found)
    }

    /// Brings back all one delete took. A deck whose collection is gone
    /// comes back in no collection; one whose parent is gone, at the top.
    ///
    /// # Errors
    /// `NotFound` if nothing by that id is deleted.
    pub fn restore_deleted(&mut self, id: EntityRef) -> Result<()> {
        let (table, uuid) = Table::of(id);
        let Some(batch) = self.batch(table, uuid)? else {
            return Err(CoreError::NotFound(format!("deleted {uuid}")));
        };
        let (decks, cards) = self.taken(id, &batch, &mut Loose::default())?;
        let mut ops = Vec::new();
        if let EntityRef::Collection(c) = id {
            ops.push(Op::SetCollection { id: c, fields: vec![CollectionField::Name(self.name_of(id)?)] });
        }
        // Parents first, so each deck comes back under one that is back.
        for &deck in &decks {
            let deck = DeckId::from_uuid(deck);
            let mut fields = vec![DeckField::Name(self.name_of(EntityRef::Deck(deck))?)];
            if let Some(c) = self.raw_collection(deck)?
                && !self.live(Table::Collections, c)?
                && id != EntityRef::Collection(CollectionId::from_uuid(c))
            {
                fields.push(DeckField::Collection(None));
            }
            ops.push(Op::SetDeck { id: deck, fields });
        }
        for &card in &cards {
            ops.push(Op::SetCard {
                id: CardId::from_uuid(card),
                fields: vec![CardField::Suspended(self.suspended(card)?)],
            });
        }
        self.commit(ops).map(drop)
    }
}

impl Library {
    /// The deck and every live deck inside it, each before what it holds.
    pub(super) fn live_subtree(&self, deck: Uuid) -> Result<Vec<Uuid>> {
        let sql = format!(
            "SELECT d.id FROM decks d WHERE d.id IN ({}) AND {} ORDER BY d.path_key, d.id",
            super::tree::subtree_sql("?1"),
            super::apply::DECK_IS_LIVE
        );
        Ok(self
            .conn
            .prepare_cached(&sql)?
            .query_map(params![deck], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The delete a deleted row was last part of, or `None` if it is live
    /// or was never deleted.
    fn batch(&self, table: Table, id: Uuid) -> Result<Option<Batch>> {
        let sql = format!(
            "SELECT deleted, delete_batch FROM {} WHERE id = ?1 AND live = 0 AND deleted IS NOT NULL",
            table.name()
        );
        let row: Option<(Vec<u8>, Option<String>)> = self
            .conn
            .prepare_cached(&sql)?
            .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        row.map(|(key, shared)| Batch::of(&key, shared)).transpose()
    }

    /// Whether the row was deleted in `batch`.
    fn deleted_in(&self, table: Table, id: Uuid, batch: &Batch) -> Result<bool> {
        Ok(self.batch(table, id)?.as_ref() == Some(batch))
    }

    /// Whether a bigger delete in the same batch took this one: a deck whose
    /// parent or collection went with it, or a card whose deck did. Decks are followed up
    /// by the parent as written, past any brought back since by an edit, so
    /// what one delete took stays one entry. Two devices can leave a loop as
    /// written: a deleted loop back to this deck is listed once, under its
    /// smallest id.
    fn taken_with_another(&self, target: EntityRef, batch: &Batch, loose: &mut Loose) -> Result<bool> {
        if self.taken_by_deck(target, batch)? || self.taken_by_collection(target, batch)?.is_some() {
            return Ok(true);
        }
        // Loose cards deleted together (drafts discarded at once) are one
        // entry, listed under the smallest id.
        Ok(match target {
            EntityRef::Card(card) => {
                self.loose_cards_in(batch, loose)?.first().is_some_and(|first| *first < card.as_uuid())
            }
            _ => false,
        })
    }

    /// The cards `batch` deleted that no deck it deleted took, by id:
    /// worked out once for each batch in `loose`, as every card of a large
    /// discard asks.
    fn loose_cards_in<'a>(&self, batch: &Batch, loose: &'a mut Loose) -> Result<&'a [Uuid]> {
        let Batch::Shared(shared) = batch else { return Ok(&[]) };
        if !loose.contains_key(shared) {
            let found = self.loose_cards_worked_out(shared, batch)?;
            loose.insert(shared.clone(), found);
        }
        Ok(loose.get(shared).map_or(&[], Vec::as_slice))
    }

    fn loose_cards_worked_out(&self, shared: &str, batch: &Batch) -> Result<Vec<Uuid>> {
        let mut loose = Vec::new();
        for id in self.in_batch(Table::Cards, shared)? {
            let card = EntityRef::Card(CardId::from_uuid(id));
            if self.deleted_in(Table::Cards, id, batch)?
                && !self.taken_by_deck(card, batch)?
                && self.taken_by_collection(card, batch)?.is_none()
            {
                loose.push(id);
            }
        }
        Ok(loose)
    }

    /// Whether a deck deleted in the same batch took this one.
    fn taken_by_deck(&self, target: EntityRef, batch: &Batch) -> Result<bool> {
        let mut holder: Option<Uuid> = match target {
            EntityRef::Deck(deck) => self
                .conn
                .prepare_cached("SELECT parent FROM decks WHERE id = ?1")?
                .query_row(params![deck.as_uuid()], |r| r.get(0))
                .optional()?
                .flatten(),
            EntityRef::Card(card) => self
                .conn
                .prepare_cached("SELECT deck FROM cards WHERE id = ?1")?
                .query_row(params![card.as_uuid()], |r| r.get(0))
                .optional()?
                .flatten(),
            EntityRef::Collection(_) => None,
        };
        let me = match target {
            EntityRef::Deck(deck) => Some(deck.as_uuid()),
            _ => None,
        };
        let mut parent = self.conn.prepare_cached("SELECT parent FROM decks WHERE id = ?1")?;
        let mut seen: std::collections::HashSet<Uuid> = me.into_iter().collect();
        let mut taken = false;
        let mut smaller_in_loop = false;
        while let Some(deck) = holder {
            if Some(deck) == me {
                return Ok(smaller_in_loop);
            }
            if !seen.insert(deck) {
                // A loop above, not through this deck.
                return Ok(taken);
            }
            if self.deleted_in(Table::Decks, deck, batch)? {
                taken = true;
                smaller_in_loop |= me.is_some_and(|me| deck < me);
            }
            holder = parent.query_row(params![deck], |r| r.get(0)).optional()?.flatten();
        }
        Ok(taken)
    }

    /// The decks (each before what it holds) and cards one delete took.
    fn taken(&self, target: EntityRef, batch: &Batch, loose: &mut Loose) -> Result<(Vec<Uuid>, Vec<Uuid>)> {
        let mut decks = Vec::new();
        match target {
            EntityRef::Deck(deck) => {
                // By the parent as written: a deck under a deleted one has no
                // worked-out parent any more.
                let mut kids =
                    self.conn.prepare_cached("SELECT id FROM decks WHERE parent = ?1 ORDER BY id")?;
                let mut seen = std::collections::HashSet::new();
                let mut queue = std::collections::VecDeque::from([deck.as_uuid()]);
                // A deck brought back since by an edit is passed through: its
                // cards and decks deleted with the tree are still this delete's.
                let mut through = Vec::new();
                while let Some(at) = queue.pop_front() {
                    if !seen.insert(at) {
                        continue;
                    }
                    if self.deleted_in(Table::Decks, at, batch)? {
                        decks.push(at);
                    } else if at == deck.as_uuid() {
                        continue;
                    } else {
                        through.push(at);
                    }
                    for kid in kids.query_map(params![at], |r| r.get(0))? {
                        queue.push_back(kid?);
                    }
                }
                let mut cards = self.cards_deleted_in(&decks, batch)?;
                cards.extend(self.cards_deleted_in(&through, batch)?);
                Ok((decks, cards))
            }
            EntityRef::Card(card) => {
                let together = self.loose_cards_in(batch, loose)?;
                Ok((decks, if together.is_empty() { vec![card.as_uuid()] } else { together.to_vec() }))
            }
            EntityRef::Collection(collection) => self.taken_with_collection(collection, batch),
        }
    }

    /// The collection deleted in the same batch that this deck or card went
    /// with: the one its top deck names.
    fn taken_by_collection(&self, target: EntityRef, batch: &Batch) -> Result<Option<CollectionId>> {
        let deck = match target {
            EntityRef::Deck(deck) => Some(deck.as_uuid()),
            EntityRef::Card(card) => self
                .conn
                .prepare_cached("SELECT deck FROM cards WHERE id = ?1")?
                .query_row(params![card.as_uuid()], |r| r.get(0))
                .optional()?
                .flatten(),
            EntityRef::Collection(_) => None,
        };
        let Some(deck) = deck else { return Ok(None) };
        let top = *self.above(deck, batch)?.last().unwrap_or(&deck);
        let Some(collection) = self.raw_collection(DeckId::from_uuid(top))? else { return Ok(None) };
        Ok(self
            .deleted_in(Table::Collections, collection, batch)?
            .then(|| CollectionId::from_uuid(collection)))
    }

    /// The deck and those it was in when `batch` was written, by the parent
    /// as written, top last. A parent deleted before then held nothing. In a
    /// loop, the top is the deck moved last, where the tree cuts it.
    fn above(&self, deck: Uuid, batch: &Batch) -> Result<Vec<Uuid>> {
        let mut parent = self.conn.prepare_cached("SELECT parent FROM decks WHERE id = ?1")?;
        let mut chain = vec![deck];
        let mut at = deck;
        while let Some(up) = parent.query_row(params![at], |r| r.get(0)).optional()?.flatten() {
            if let Some(from) = chain.iter().position(|d| *d == up) {
                let top = super::tree::moved_last(&self.conn, &chain[from..])?;
                chain.push(top);
                break;
            }
            if !self.live(Table::Decks, up)? && !self.deleted_in(Table::Decks, up, batch)? {
                break;
            }
            chain.push(up);
            at = up;
        }
        Ok(chain)
    }

    /// The decks (each before what it holds) and cards deleted with a collection.
    fn taken_with_collection(
        &self,
        collection: CollectionId,
        batch: &Batch,
    ) -> Result<(Vec<Uuid>, Vec<Uuid>)> {
        // A delete from before deletes shared an id never took a collection's decks.
        let Batch::Shared(shared) = batch else { return Ok((Vec::new(), Vec::new())) };
        let mut decks: Vec<(usize, Uuid)> = Vec::new();
        for deck in self.in_batch(Table::Decks, shared)? {
            if self.deleted_in(Table::Decks, deck, batch)?
                && self.taken_by_collection(EntityRef::Deck(DeckId::from_uuid(deck)), batch)?
                    == Some(collection)
            {
                decks.push((self.above(deck, batch)?.len(), deck));
            }
        }
        decks.sort_unstable();
        // Asked once for each deck: many cards share one.
        let mut held: std::collections::HashMap<Option<Uuid>, bool> = std::collections::HashMap::new();
        let mut cards = Vec::new();
        let mut deck_of = self.conn.prepare_cached("SELECT deck FROM cards WHERE id = ?1")?;
        for card in self.in_batch(Table::Cards, shared)? {
            let deck: Option<Uuid> = deck_of.query_row(params![card], |r| r.get(0))?;
            let taken = if let Some(&known) = held.get(&deck) {
                known
            } else {
                let from = self.taken_by_collection(EntityRef::Card(CardId::from_uuid(card)), batch)?;
                held.insert(deck, from == Some(collection));
                from == Some(collection)
            };
            if taken {
                cards.push(card);
            }
        }
        Ok((decks.into_iter().map(|(_, deck)| deck).collect(), cards))
    }

    /// The rows last deleted by the delete whose events share `shared`, by id.
    fn in_batch(&self, table: Table, shared: &str) -> Result<Vec<Uuid>> {
        let sql = format!("SELECT id FROM {} WHERE live = 0 AND delete_batch = ?1 ORDER BY id", table.name());
        Ok(self
            .conn
            .prepare_cached(&sql)?
            .query_map(params![shared], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// The cards in `decks` that `batch` deleted.
    fn cards_deleted_in(&self, decks: &[Uuid], batch: &Batch) -> Result<Vec<Uuid>> {
        let mut cards = Vec::new();
        let mut in_deck = self.conn.prepare_cached(
            "SELECT id, deleted, delete_batch FROM cards WHERE deck = ?1 AND live = 0 ORDER BY id",
        )?;
        for &deck in decks {
            let rows = in_deck.query_map(params![deck], |r| {
                Ok((r.get::<_, Uuid>(0)?, r.get::<_, Option<Vec<u8>>>(1)?, r.get::<_, Option<String>>(2)?))
            })?;
            for row in rows {
                let (card, key, shared) = row?;
                if let Some(key) = key
                    && Batch::of(&key, shared)? == *batch
                {
                    cards.push(card);
                }
            }
        }
        Ok(cards)
    }

    /// The name of the deck, deleted or not, that all these cards are in;
    /// `None` when they are in several, or it isn't known yet.
    fn deck_shared(&self, cards: &[Uuid]) -> Result<Option<String>> {
        let mut holder = self.conn.prepare_cached("SELECT deck FROM cards WHERE id = ?1")?;
        let mut shared: Option<Uuid> = None;
        for card in cards {
            let deck: Option<Uuid> = holder.query_row(params![card], |r| r.get(0))?;
            if deck.is_none() || shared.is_some_and(|s| Some(s) != deck) {
                return Ok(None);
            }
            shared = deck;
        }
        let Some(deck) = shared else { return Ok(None) };
        Ok(self
            .conn
            .prepare_cached("SELECT name FROM decks WHERE id = ?1")?
            .query_row(params![deck], |r| r.get(0))
            .optional()?
            .flatten())
    }

    /// A deck's or collection's name, or the first line of a card's front, a
    /// cloze card's answers blanked and a picture's boxes left out: it can be
    /// restored and asked again. A
    /// card whose kind hasn't synced yet may be one, so its are blanked too.
    pub(super) fn name_of(&self, target: EntityRef) -> Result<String> {
        let (table, id) = Table::of(target);
        let is_card = matches!(target, EntityRef::Card(_));
        let columns = if is_card { "front, kind" } else { "name, NULL" };
        let sql = format!("SELECT {columns} FROM {} WHERE id = ?1", table.name());
        let (text, kind): (Option<String>, Option<String>) = self
            .conn
            .prepare_cached(&sql)?
            .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or_default();
        let mut text = text.unwrap_or_default();
        let kind = kind.as_deref().map(kind_from_text).transpose()?;
        if is_card && kind.is_none_or(|k| k == CardKind::Picture) {
            text = without_boxes(&text, false).into_owned();
        }
        if is_card && kind.is_none_or(|k| k == CardKind::Cloze) {
            text = blank_clozes(&text, false).into_owned();
        }
        Ok(text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").to_owned())
    }

    /// The collection a deck's field names, as written.
    fn raw_collection(&self, deck: DeckId) -> Result<Option<Uuid>> {
        Ok(self
            .conn
            .prepare_cached("SELECT collection FROM decks WHERE id = ?1")?
            .query_row(params![deck.as_uuid()], |r| r.get(0))
            .optional()?
            .flatten())
    }

    /// The live cards in these decks.
    pub(super) fn live_cards_in(&self, decks: &[Uuid]) -> Result<u32> {
        let mut in_deck =
            self.conn.prepare_cached("SELECT COUNT(*) FROM cards WHERE deck = ?1 AND live = 1")?;
        let mut total = 0u32;
        for deck in decks {
            total = total.saturating_add(in_deck.query_row(params![deck], |r| r.get(0))?);
        }
        Ok(total)
    }

    fn suspended(&self, card: Uuid) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT suspended FROM cards WHERE id = ?1")?
            .query_row(params![card], |r| r.get(0))
            .optional()?
            .unwrap_or(false))
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
