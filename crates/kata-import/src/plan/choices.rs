// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the person chose for an import: for everything, for a deck, or for
//! one card. A row says only what it was given; anything it leaves unsaid
//! follows the nearest row above that says it, then the file.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kata_core::model::CardKind;
use kata_core::store::ImportCollection;

use super::check::{Alone, Settle, Together};
use super::{Again, Side, SkipWhy};

/// How a card's fields are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextAs {
    /// As the Markdown typed in them.
    Markdown,
    /// As the words and marks they show, any Markdown sign kept as typed.
    Plain,
}

/// What a row says of one tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagChoice {
    /// Every card in the row gets it.
    Add,
    /// As the file has it, and as a row above added it: undoes `Out` above.
    Keep,
    /// No card in the row gets it.
    Out,
}

/// What one row says.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RowChoice {
    /// Whether its cards come in.
    pub include: Option<bool>,
    /// Where they go. A card's row has none: it goes where its deck does.
    pub collection: Option<ImportCollection>,
    pub kind: Option<CardKind>,
    pub text: Option<TextAs>,
    pub tags: BTreeMap<String, TagChoice>,
}

/// What a source type's cards come in as. A deck's or a card's row that says
/// otherwise is followed instead.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TypeChoice {
    pub kind: Option<CardKind>,
    /// Its cards stay out, but for those a row ticks.
    pub out: bool,
}

/// Every choice an import is planned with.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Choices {
    pub again: Again,
    /// Cards deleted here come back, as new cards.
    pub restore: bool,
    /// By the deck's path in the file, top first; the empty path is everything.
    pub decks: BTreeMap<Vec<String>, RowChoice>,
    /// By the card's key in the file (`TableCard::key`).
    pub cards: HashMap<String, RowChoice>,
    /// Where each source type's fields go, by the type's id (`PlannedType::id`).
    pub fields: HashMap<String, Vec<Side>>,
    /// What each source type's cards come in as, by the type's id.
    pub types: HashMap<String, TypeChoice>,
    /// Whether someone is there to settle a card that lacks its back: with
    /// no one, it comes in without.
    pub asks: bool,
    /// How each card that lacks something is settled, by its key.
    pub settled: HashMap<String, Alone>,
    /// The same for every card of a type that lacks the same, by the type's
    /// id (empty for text), in the order chosen: each settles
    /// those the ones before it left. A card settled alone keeps to that.
    pub groups: HashMap<(String, SkipWhy), Vec<Together>>,
    /// The names top decks here in no collection have
    /// (`Library::loose_decks_in_use`): one of the file's goes beside such
    /// a deck, never into it, unless the file's cards are in it already.
    pub taken: HashSet<String>,
}

impl From<Again> for Choices {
    fn from(again: Again) -> Choices {
        Choices { again, ..Choices::default() }
    }
}

impl Choices {
    /// How the card kept by `key` is settled by itself.
    pub(super) fn alone(&self, key: &str) -> Option<&Settle> {
        self.settled.get(key).map(|alone| &alone.settle)
    }

    /// What the deck at `path` is told, by its own row and those above it.
    pub(super) fn at(&self, path: &[String]) -> Said {
        (0..=path.len()).filter_map(|depth| self.decks.get(&path[..depth])).fold(Said::default(), Said::then)
    }

    /// The nearest collection chosen for the deck at `path`.
    pub(super) fn collection(&self, path: &[String]) -> Option<&ImportCollection> {
        (0..=path.len()).rev().find_map(|depth| self.decks.get(&path[..depth])?.collection.as_ref())
    }
}

/// What a row and those above it say together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Said {
    pub include: bool,
    /// Whether a row ticked them, and none inside it said otherwise.
    pub ticked: bool,
    pub kind: Option<CardKind>,
    pub text: Option<TextAs>,
    pub tags: TagRules,
}

impl Default for Said {
    fn default() -> Said {
        Said { include: true, ticked: false, kind: None, text: None, tags: TagRules::default() }
    }
}

impl Said {
    /// These, with what a card's type says of what no row does; whether its
    /// type leaves it out.
    pub fn of_type(mut self, said: Option<&TypeChoice>) -> (Said, bool) {
        let Some(said) = said else { return (self, false) };
        self.kind = self.kind.or(said.kind.filter(|&k| is_made(k)));
        let out = said.out && !self.ticked;
        (self, out)
    }

    /// These, with what the row inside them says.
    pub fn then(mut self, row: &RowChoice) -> Said {
        self.include = row.include.unwrap_or(self.include);
        self.ticked = row.include.unwrap_or(self.ticked);
        self.kind = row.kind.filter(|&k| is_made(k)).or(self.kind);
        self.text = row.text.or(self.text);
        for (tag, choice) in &row.tags {
            match choice {
                TagChoice::Add => {
                    self.tags.out.remove(tag);
                    self.tags.add.insert(tag.clone());
                }
                TagChoice::Keep => {
                    self.tags.out.remove(tag);
                }
                TagChoice::Out => {
                    self.tags.out.insert(tag.clone());
                }
            }
        }
        self
    }
}

/// Whether an import can make a card into `kind`; one it can't is no choice
/// at all.
const fn is_made(kind: CardKind) -> bool {
    !matches!(kind, CardKind::MultipleChoice | CardKind::Picture)
}

/// The tags a row's cards are given, and those they go without.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct TagRules {
    add: BTreeSet<String>,
    out: BTreeSet<String>,
}

impl TagRules {
    /// Every tag a card with these from the file could have, the file's
    /// first, each once.
    pub fn offered(&self, file: &[String]) -> Vec<String> {
        let mut seen = BTreeSet::new();
        file.iter().chain(&self.add).filter(|t| seen.insert(t.as_str())).cloned().collect()
    }

    pub fn leaves_out(&self, tag: &str) -> bool {
        self.out.contains(tag)
    }
}
