// SPDX-License-Identifier: AGPL-3.0-or-later
//! Decks by path, as other apps name them: a deck's collection first, then
//! each deck above it, joined with `::` (`Uni::Biology::Week 3`). Names match
//! ignoring case, as Anki's do.

use std::collections::HashMap;

use kata_core::day::Day;
use kata_core::event::EntityRef;
use kata_core::ids::{CollectionId, DeckId};
use kata_core::store::{DeckSummary, Library};

use crate::request::ApiError;

/// Every live deck (hidden ones after the rest, each list in tree order)
/// and the names of the collections they sit in.
pub(crate) struct Tree {
    pub(crate) decks: Vec<DeckSummary>,
    index: HashMap<DeckId, usize>,
    collections: HashMap<CollectionId, String>,
    /// The collections in `collections` that are archived.
    archived: std::collections::HashSet<CollectionId>,
}

/// The parts of a path, each trimmed.
pub(crate) fn parts(path: &str) -> Vec<&str> {
    path.split("::").map(str::trim).collect()
}

/// A name as it is matched: case folded.
fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

impl Tree {
    /// # Errors
    /// The library's own.
    pub(crate) fn read(lib: &Library) -> Result<Self, ApiError> {
        let day = Day::utc(lib.now_ms());
        let mut decks = lib.decks(&day)?;
        decks.extend(lib.hidden_decks(&day)?);
        let index = decks.iter().enumerate().map(|(i, d)| (d.id, i)).collect();
        let mut collections: HashMap<CollectionId, String> =
            lib.collections()?.into_iter().map(|c| (c.id, c.name)).collect();
        let mut hidden = std::collections::HashSet::new();
        for archived in lib.archived()? {
            if let EntityRef::Collection(id) = archived.what {
                collections.insert(id, archived.name);
                hidden.insert(id);
            }
        }
        Ok(Self { decks, index, collections, archived: hidden })
    }

    /// Every deck with its path.
    pub(crate) fn paths(&self) -> impl Iterator<Item = (DeckId, String)> + '_ {
        self.decks.iter().map(|d| (d.id, self.path(d.id)))
    }

    fn get(&self, id: DeckId) -> Option<&DeckSummary> {
        self.index.get(&id).map(|&i| &self.decks[i])
    }

    /// The deck's path, its collection first; empty for a deck not here.
    pub(crate) fn path(&self, id: DeckId) -> String {
        let mut names = Vec::new();
        let mut at = self.get(id);
        let mut collection = None;
        // A tree is never deeper than its decks; the bound guards a loop.
        while let Some(deck) = at
            && names.len() <= self.decks.len()
        {
            names.push(deck.name.as_str());
            collection = deck.collection;
            at = deck.parent.and_then(|p| self.get(p));
        }
        if let Some(name) = collection.and_then(|c| self.collections.get(&c)) {
            names.push(name);
        }
        names.reverse();
        names.join("::")
    }

    /// The deck at `path`, the first in tree order when two share it.
    pub(crate) fn find(&self, path: &str) -> Option<DeckId> {
        let wanted: Vec<String> = parts(path).into_iter().map(key).collect();
        self.decks.iter().map(|d| d.id).find(|&id| {
            let path = self.path(id);
            parts(&path).into_iter().map(key).eq(wanted.iter().cloned())
        })
    }

    /// The deck named `name` directly inside `parent`, or at the top of
    /// `collection` (or of none) when `parent` is `None`.
    pub(crate) fn child(
        &self,
        parent: Option<DeckId>,
        collection: Option<CollectionId>,
        name: &str,
    ) -> Option<DeckId> {
        let name = key(name);
        self.decks
            .iter()
            .find(|d| {
                d.parent == parent && (parent.is_some() || d.collection == collection) && key(&d.name) == name
            })
            .map(|d| d.id)
    }

    /// The collection named `name`, if one is: a live one before an
    /// archived namesake, then the oldest.
    pub(crate) fn collection(&self, name: &str) -> Option<CollectionId> {
        let name = key(name);
        self.collections
            .iter()
            .filter(|(_, n)| key(n) == name)
            .map(|(&id, _)| (self.archived.contains(&id), id))
            .min()
            .map(|(_, id)| id)
    }

    /// Whether `id` is a live deck.
    pub(crate) fn has(&self, id: DeckId) -> bool {
        self.index.contains_key(&id)
    }
}
