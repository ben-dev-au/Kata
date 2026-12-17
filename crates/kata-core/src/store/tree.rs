// SPDX-License-Identifier: AGPL-3.0-or-later
//! Decks inside decks: where each deck really sits (decisions 115, 116
//! and 118).
//!
//! A deck's `parent` and `collection` fields keep what was written. From
//! them each deck stores its place, so reads never walk the tree:
//! `tree_parent` (none when the parent written is gone, or would close a
//! loop), `tree_collection` (its top deck's collection), `path_key` (its
//! place in tree order) and `hidden` (archived itself, under an archived
//! deck, or in an archived collection).
//!
//! Every device works these out the same way from the same fields, in
//! whatever order changes arrive: a loop is cut at the deck whose parent
//! was set last, by that field's clock.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::error::Result;

/// The most bytes of a deck's name its tree-order key takes.
const NAME_BYTES: usize = 64;

/// The most bytes a tree-order key holds: about 40 levels of short names.
/// A deeper deck's key is cut to [`CUT_BYTES`] and followed by how many
/// levels below the cut it sits, so it still comes after every deck above it.
const PATH_BYTES: usize = 1024;

/// The bytes of a cut key before its depth below the cut.
const CUT_BYTES: usize = PATH_BYTES - 4;

/// A deck's fields as written, and whether it is hidden now.
struct Written {
    parent: Option<Uuid>,
    collection: Option<Uuid>,
    archived: bool,
    name: String,
    /// The deck's own state or a live card still in it, as `DECK_IS_LIVE`.
    live: bool,
    hidden: bool,
}

/// Where a deck sits.
#[derive(Clone)]
struct Place {
    parent: Option<Uuid>,
    collection: Option<Uuid>,
    path: Vec<u8>,
    hidden: bool,
}

/// Works out again the place of each deck in `from` and of every deck
/// under them, and refreshes whether the prompts of any deck that became
/// hidden or shown can be studied. Iterative throughout, so a loop or a
/// chain thousands deep never overflows the stack.
pub(super) fn settle(conn: &Connection, from: &[Uuid]) -> Result<()> {
    let affected = with_everything_under(conn, from)?;
    let mut work = Work {
        conn,
        affected: affected.iter().copied().collect(),
        written: HashMap::new(),
        placed: HashMap::new(),
        cut: HashSet::new(),
    };
    for &deck in &affected {
        work.place(deck)?;
    }
    let mut write = conn.prepare_cached(
        "UPDATE decks SET tree_parent = ?2, tree_collection = ?3, path_key = ?4, hidden = ?5
         WHERE id = ?1 AND (tree_parent IS NOT ?2 OR tree_collection IS NOT ?3 OR path_key IS NOT ?4 OR hidden IS NOT ?5)",
    )?;
    for deck in &affected {
        let Some(place) = work.placed.get(deck) else { continue };
        write.execute(params![deck, place.parent, place.collection, place.path, place.hidden])?;
        if work.written.get(deck).and_then(Option::as_ref).is_some_and(|w| w.hidden != place.hidden) {
            refresh_studyable(conn, *deck)?;
        }
    }
    Ok(())
}

/// Works out again every deck in the collection or inside its decks: after
/// it is archived, restored, deleted or brought back.
pub(super) fn settle_collection(conn: &Connection, collection: Uuid) -> Result<()> {
    let decks: Vec<Uuid> = conn
        .prepare_cached("SELECT id FROM decks WHERE collection = ?1 OR tree_collection = ?1")?
        .query_map(params![collection], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    settle(conn, &decks)
}

/// After a card comes, goes or moves: its deck, and the deck it left, if
/// either isn't live on its own. A card can bring such a deck back or let it
/// go, which moves what is inside it.
pub(super) fn settle_card_deck(conn: &Connection, card: Uuid, left: Option<Uuid>) -> Result<()> {
    let mut decks: Vec<Uuid> = conn
        .prepare_cached(
            "SELECT d.id FROM cards k JOIN decks d ON d.id = k.deck WHERE k.id = ?1 AND d.live = 0",
        )?
        .query_row(params![card], |r| r.get(0))
        .optional()?
        .into_iter()
        .collect();
    if let Some(left) = left {
        let gone: bool = conn
            .prepare_cached("SELECT live = 0 FROM decks WHERE id = ?1")?
            .query_row(params![left], |r| r.get(0))
            .optional()?
            .unwrap_or(false);
        if gone {
            decks.push(left);
        }
    }
    if decks.is_empty() { Ok(()) } else { settle(conn, &decks) }
}

/// Works out every deck: for a file from before version 8.
pub(super) fn settle_all(conn: &Connection) -> Result<()> {
    let decks: Vec<Uuid> = conn
        .prepare("SELECT id FROM decks")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    settle(conn, &decks)
}

/// `from` and every deck whose parent, as written, is one of them, to any
/// depth. Each deck once, so a loop ends.
fn with_everything_under(conn: &Connection, from: &[Uuid]) -> Result<Vec<Uuid>> {
    let mut kids = conn.prepare_cached("SELECT id FROM decks WHERE parent = ?1")?;
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    let mut queue = from.to_vec();
    while let Some(deck) = queue.pop() {
        if !seen.insert(deck) {
            continue;
        }
        order.push(deck);
        for kid in kids.query_map(params![deck], |r| r.get(0))? {
            queue.push(kid?);
        }
    }
    Ok(order)
}

/// The tree-order key of a deck under `above`: its name folded as lists
/// fold names (marks dropped, case ignored), then
/// its id for decks of the same name. A byte 0 ends each name, and a name's
/// own bytes are raised by one, so a deck comes before what is inside it and
/// what is inside it before the next name.
fn tree_key(above: &[u8], name: &str, id: Uuid) -> Vec<u8> {
    if let Some(depth) = above.get(CUT_BYTES..).and_then(|d| <[u8; 4]>::try_from(d).ok()) {
        // Under a cut key: the same cut, one level deeper.
        let mut key = above[..CUT_BYTES].to_vec();
        key.extend_from_slice(&u32::from_be_bytes(depth).saturating_add(1).to_be_bytes());
        return key;
    }
    let lower = super::fold::sort_key(name);
    let mut key = Vec::with_capacity(above.len() + NAME_BYTES + 17);
    key.extend_from_slice(above);
    // UTF-8 never holds 0xFF, so no byte overflows.
    key.extend(lower.as_bytes().iter().take(NAME_BYTES).map(|b| b + 1));
    key.push(0);
    key.extend_from_slice(id.as_bytes());
    if key.len() > CUT_BYTES {
        key.truncate(CUT_BYTES);
        key.extend_from_slice(&0u32.to_be_bytes());
    }
    key
}

/// Whether `key` could be a tree-order key: it ends with a 0 then a deck's
/// 16 id bytes, or it was cut at [`PATH_BYTES`].
pub(super) fn looks_like_key(key: &[u8]) -> bool {
    key.len() == PATH_BYTES || (key.len() > 16 && key[key.len() - 17] == 0)
}

/// Refreshes whether the deck's prompts can be studied, after it became
/// hidden or shown, as `copy_card_to_prompts` works it out.
fn refresh_studyable(conn: &Connection, deck: Uuid) -> Result<()> {
    conn.prepare_cached(
        "UPDATE prompts SET studyable = c.ok
         FROM (SELECT k.id AS card, k.live = 1 AND k.suspended = 0 AND k.draft IS NULL AND d.hidden = 0 AS ok
               FROM cards k JOIN decks d ON d.id = k.deck WHERE k.deck = ?1) AS c
         WHERE prompts.card = c.card AND prompts.studyable IS NOT c.ok",
    )?
    .execute(params![deck])?;
    Ok(())
}

struct Work<'c> {
    conn: &'c Connection,
    /// The decks being worked out; every other deck keeps its stored place.
    affected: HashSet<Uuid>,
    /// Each deck read so far, or `None` for one with no row.
    written: HashMap<Uuid, Option<Written>>,
    placed: HashMap<Uuid, Place>,
    /// Decks that sit at the top because their parent would close a loop.
    cut: HashSet<Uuid>,
}

impl Work<'_> {
    /// Places `start` and the decks above it, walking up its parents.
    fn place(&mut self, start: Uuid) -> Result<()> {
        loop {
            let mut chain: Vec<Uuid> = Vec::new();
            let mut at: HashMap<Uuid, usize> = HashMap::new();
            let mut deck = start;
            let looped = loop {
                if self.placed.contains_key(&deck) {
                    break None;
                }
                if !self.affected.contains(&deck) {
                    let place = self.stored(deck)?;
                    self.placed.insert(deck, place);
                    break None;
                }
                if let Some(&i) = at.get(&deck) {
                    break Some(i);
                }
                at.insert(deck, chain.len());
                chain.push(deck);
                match self.parent(deck)? {
                    Some(parent) => deck = parent,
                    None => break None,
                }
            };
            if let Some(i) = looped {
                // Cut the loop and walk again.
                let last = self.moved_last(&chain[i..])?;
                self.cut.insert(last);
                continue;
            }
            for &deck in chain.iter().rev() {
                let place = self.work_out(deck)?;
                self.placed.insert(deck, place);
            }
            return Ok(());
        }
    }

    /// The deck's parent as it counts: the one written, if that is a live
    /// deck and not a loop's cut.
    fn parent(&mut self, deck: Uuid) -> Result<Option<Uuid>> {
        if self.cut.contains(&deck) {
            return Ok(None);
        }
        let Some(parent) = self.written(deck)?.and_then(|w| w.parent) else { return Ok(None) };
        if parent == deck {
            return Ok(None);
        }
        Ok(self.written(parent)?.filter(|w| w.live).map(|_| parent))
    }

    /// A deck's place, from its parent's (already placed).
    fn work_out(&mut self, deck: Uuid) -> Result<Place> {
        let parent = self.parent(deck)?;
        let (name, collection, archived) = match self.written(deck)? {
            Some(w) => (w.name.clone(), w.collection, w.archived),
            None => (String::new(), None, false),
        };
        Ok(match parent.and_then(|p| self.placed.get(&p)) {
            Some(above) => Place {
                parent,
                collection: above.collection,
                path: tree_key(&above.path, &name, deck),
                hidden: archived || above.hidden,
            },
            None => Place {
                parent: None,
                collection,
                path: tree_key(&[], &name, deck),
                hidden: archived || self.collection_archived(collection)?,
            },
        })
    }

    /// Of the decks in a loop, the one whose parent was set last.
    fn moved_last(&self, looped: &[Uuid]) -> Result<Uuid> {
        let mut clock = self
            .conn
            .prepare_cached("SELECT hlc FROM field_clocks WHERE entity = ?1 AND field = 'parent'")?;
        let mut last: Option<(Option<Vec<u8>>, Uuid)> = None;
        for &deck in looped {
            let at: Option<Vec<u8>> =
                clock.query_row(params![deck.as_bytes().as_slice()], |r| r.get(0)).optional()?;
            // Clock keys sort as their clocks do; the id breaks a tie.
            if last.as_ref().is_none_or(|l| (&at, deck) > (&l.0, l.1)) {
                last = Some((at, deck));
            }
        }
        Ok(last.map_or(looped[0], |(_, deck)| deck))
    }

    fn written(&mut self, deck: Uuid) -> Result<Option<&Written>> {
        if !self.written.contains_key(&deck) {
            let row = self
                .conn
                .prepare_cached(&format!(
                    "SELECT d.parent, d.collection, d.archived, d.name, {}, d.hidden FROM decks d WHERE d.id = ?1",
                    super::apply::DECK_IS_LIVE
                ))?
                .query_row(params![deck], |r| {
                    Ok(Written {
                        parent: r.get(0)?,
                        collection: r.get(1)?,
                        archived: r.get(2)?,
                        name: r.get(3)?,
                        live: r.get(4)?,
                        hidden: r.get(5)?,
                    })
                })
                .optional()?;
            self.written.insert(deck, row);
        }
        Ok(self.written.get(&deck).and_then(Option::as_ref))
    }

    /// The stored place of a deck not being worked out.
    fn stored(&self, deck: Uuid) -> Result<Place> {
        let place = self
            .conn
            .prepare_cached("SELECT tree_parent, tree_collection, path_key, hidden FROM decks WHERE id = ?1")?
            .query_row(params![deck], |r| {
                Ok(Place { parent: r.get(0)?, collection: r.get(1)?, path: r.get(2)?, hidden: r.get(3)? })
            })
            .optional()?;
        Ok(place.unwrap_or(Place { parent: None, collection: None, path: Vec::new(), hidden: false }))
    }

    fn collection_archived(&self, collection: Option<Uuid>) -> Result<bool> {
        let Some(collection) = collection else { return Ok(false) };
        let archived: Option<bool> = self
            .conn
            .prepare_cached("SELECT archived = 1 AND live = 1 FROM collections WHERE id = ?1")?
            .query_row(params![collection], |r| r.get(0))
            .optional()?;
        Ok(archived.unwrap_or(false))
    }
}

/// SQL for the ids of the deck `deck` (a placeholder or literal) and every
/// deck under it, for `IN (...)`. Each step reads `decks_by_tree_parent`.
pub(super) fn subtree_sql(deck: &str) -> String {
    subtree_of_sql(&format!("({deck})"))
}

/// The decks of a `VALUES` list (`(?1),(?2)`) and every deck under them.
pub(super) fn subtree_of_sql(values: &str) -> String {
    format!(
        "WITH RECURSIVE seed(id) AS (VALUES {values}), sub(id) AS (SELECT id FROM seed UNION SELECT d.id FROM decks d INDEXED BY decks_by_tree_parent JOIN sub ON d.tree_parent = sub.id) SELECT id FROM sub"
    )
}

/// The deck and every deck under it.
pub(super) fn subtree(conn: &Connection, deck: Uuid) -> Result<HashSet<Uuid>> {
    Ok(conn
        .prepare_cached(&subtree_sql("?1"))?
        .query_map(params![deck], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_the_name_raised_by_one_a_zero_then_the_id() {
        // The stand-in's `treeKey` writes the same bytes (fake-tree.test.ts).
        let id = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
        assert_eq!(
            tree_key(&[], "Ab", id),
            [0x62, 0x63, 0, 0, 0, 0, 0, 0, 0, 0x40, 0, 0x80, 0, 0, 0, 0, 0, 0, 1]
        );
    }

    #[test]
    fn a_long_name_and_a_deep_path_are_cut_short() {
        let id = Uuid::nil();
        assert_eq!(tree_key(&[], &"x".repeat(500), id).len(), NAME_BYTES + 17);
        assert_eq!(tree_key(&[7; PATH_BYTES], "a", id).len(), PATH_BYTES);
    }
}
