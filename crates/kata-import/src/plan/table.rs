// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import's table: a row for everything, one for each deck and one for
//! each card, each with what it comes in as and which of that was chosen
//! on the row itself.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kata_core::model::CardKind;
use kata_core::store::ImportCollection;

use super::choices::{Choices, RowChoice, Said, TagChoice, TextAs};
use super::places::Places;
use super::{SkipWhy, count};

/// How a card in the file stands to the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardState {
    New,
    /// Here already, and the file has a newer version.
    Changed,
    /// Here already, as the file has it.
    Same,
    /// Made from this file once, and deleted here.
    Deleted,
    /// It can't be made into a card as things are chosen.
    Skipped(SkipWhy),
}

/// One card the file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCard {
    /// What its choices are kept by: the same whenever the file is read.
    pub key: String,
    /// Its note's place in the file, to read it again by.
    pub note: usize,
    /// Its note's type, by the source's own number; none for text.
    source_type: Option<i64>,
    pub kind: CardKind,
    /// None for a source that has only one way to read it.
    pub text: Option<TextAs>,
    pub included: bool,
    pub state: CardState,
    /// Whether this import writes it.
    pub written: bool,
    /// Its tags, those left out included, by place in the table's names.
    tags: Vec<(u32, bool)>,
}

/// A value a row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell<T> {
    /// None when the cards inside hold more than one.
    pub value: Option<T>,
    /// Chosen on this row.
    pub set: bool,
    /// Rows inside it that chose something else.
    pub differ: u32,
}

/// Whether a row's cards come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tick {
    On,
    Off,
    Some,
}

/// Where a tag a card is given was added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Added {
    Here,
    Above,
}

/// One of a row's tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowTag {
    pub name: String,
    /// The cards inside that have it, or would but for being left out.
    pub cards: u32,
    pub tick: Tick,
    pub added: Option<Added>,
}

/// A deck's row; the first, with an empty path, is everything's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckRow {
    pub path: Vec<String>,
    /// Cards in it and the decks inside it.
    pub total: u32,
    /// Those this import writes.
    pub cards: u32,
    /// Those in no deck inside it.
    pub own: u32,
    pub tick: Tick,
    /// The place of a collection in the plan's list.
    pub collection: Cell<usize>,
    pub kind: Cell<CardKind>,
    pub text: Option<Cell<TextAs>>,
    /// The source types of its cards (`PlannedType::id`), in no order that means anything.
    pub types: Vec<String>,
    /// The first [`ROW_TAGS`] of its tags that come in, those added on the
    /// row first, then those added above, then the most used.
    pub tags: Vec<RowTag>,
    /// How many tags come in.
    pub tag_count: u32,
}

/// How many tags a deck's row names itself.
pub const ROW_TAGS: usize = 8;

/// Every card the file could bring, by deck.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Table {
    names: Vec<String>,
    decks: BTreeMap<Vec<String>, Vec<TableCard>>,
    /// Where each deck goes, by its place in the plan's collections.
    into: BTreeMap<Vec<String>, usize>,
}

/// A table being filled.
#[derive(Default)]
pub(super) struct Filling {
    table: Table,
    ids: HashMap<String, u32>,
}

/// A card before its tags are numbered.
pub(super) struct Row<'a> {
    pub key: String,
    pub note: usize,
    pub source_type: Option<i64>,
    pub kind: CardKind,
    pub text: Option<TextAs>,
    pub state: CardState,
    pub written: bool,
    /// The tags the file gives it.
    pub tags: &'a [String],
}

impl Filling {
    pub fn add(&mut self, path: &[String], said: &Said, row: Row) {
        let tags = said
            .tags
            .offered(row.tags)
            .into_iter()
            .map(|tag| {
                let kept = !said.tags.leaves_out(&tag);
                let next = u32::try_from(self.ids.len()).unwrap_or(u32::MAX);
                let id = *self.ids.entry(tag.clone()).or_insert_with(|| {
                    self.table.names.push(tag);
                    next
                });
                (id, kept)
            })
            .collect();
        let Row { key, note, source_type, kind, text, state, written, .. } = row;
        let card =
            TableCard { key, note, source_type, kind, text, included: said.include, state, written, tags };
        if let Some(cards) = self.table.decks.get_mut(path) {
            cards.push(card);
        } else {
            self.table.decks.insert(path.to_vec(), vec![card]);
        }
    }

    pub fn finish(mut self, places: &Places) -> Table {
        self.table.into = places.decks.iter().map(|(path, place)| (path.clone(), place.into)).collect();
        self.table
    }

    /// The decks holding cards.
    pub fn decks(&self) -> impl Iterator<Item = &[String]> {
        self.table.decks.keys().map(Vec::as_slice)
    }
}

/// What a deck's cards add up to.
#[derive(Default)]
struct Sum {
    total: u32,
    written: u32,
    own: u32,
    on: u32,
    collections: Vec<usize>,
    kinds: Vec<CardKind>,
    texts: Vec<TextAs>,
    types: BTreeSet<i64>,
    /// By the tag's place: the cards it's on, and those of them keeping it.
    tags: HashMap<u32, (u32, u32)>,
}

impl Sum {
    fn card(&mut self, card: &TableCard) {
        self.total += 1;
        self.own += 1;
        self.written += u32::from(card.written);
        self.on += u32::from(card.included);
        put(&mut self.kinds, card.kind);
        if let Some(text) = card.text {
            put(&mut self.texts, text);
        }
        self.types.extend(card.source_type);
        for &(id, kept) in &card.tags {
            let counts = self.tags.entry(id).or_default();
            counts.0 += 1;
            counts.1 += u32::from(kept);
        }
    }

    /// Adds a deck inside this one.
    fn inside(&mut self, other: &Sum) {
        self.total += other.total;
        self.written += other.written;
        self.on += other.on;
        other.collections.iter().for_each(|&c| put(&mut self.collections, c));
        other.kinds.iter().for_each(|&k| put(&mut self.kinds, k));
        other.texts.iter().for_each(|&t| put(&mut self.texts, t));
        self.types.extend(&other.types);
        for (id, counts) in &other.tags {
            let mine = self.tags.entry(*id).or_default();
            mine.0 += counts.0;
            mine.1 += counts.1;
        }
    }
}

fn put<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

fn tick(on: u32, of: u32) -> Tick {
    match on {
        0 => Tick::Off,
        on if on == of => Tick::On,
        _ => Tick::Some,
    }
}

impl Table {
    /// The rows for everything and for each deck, each deck after the one
    /// it's in.
    #[must_use]
    pub fn rows(&self, choices: &Choices, collections: &[ImportCollection]) -> Vec<DeckRow> {
        let mut sums: BTreeMap<&[String], Sum> = BTreeMap::new();
        sums.insert(&[], Sum::default());
        for path in self.into.keys() {
            sums.insert(path, Sum::default());
        }
        for (path, cards) in &self.decks {
            let sum = sums.entry(path).or_default();
            for card in cards {
                sum.card(card);
            }
            sum.collections.extend(self.into.get(path));
        }
        // Deepest first, so each deck is whole before it's added to the one it's in.
        let mut paths: Vec<&[String]> = sums.keys().copied().collect();
        paths.sort_by_key(|path| std::cmp::Reverse(path.len()));
        for path in paths {
            if let Some((_, above)) = path.split_last()
                && let Some(sum) = sums.remove(path)
            {
                sums.entry(above).or_default().inside(&sum);
                sums.insert(path, sum);
            }
        }
        let differ = Differ::new(self, choices);
        sums.iter().map(|(path, sum)| self.row(path, sum, choices, collections, &differ)).collect()
    }

    fn row(
        &self,
        path: &[String],
        sum: &Sum,
        choices: &Choices,
        collections: &[ImportCollection],
        differ: &Differ,
    ) -> DeckRow {
        let own = choices.decks.get(path);
        let said = choices.at(path);
        let place = |wanted: &ImportCollection| collections.iter().position(|c| c == wanted);
        let mut tags = self.tags_of(sum, choices, path);
        tags.retain(|t| t.tick != Tick::Off);
        let tag_count = count(tags.len());
        tags.truncate(ROW_TAGS);
        DeckRow {
            path: path.to_vec(),
            total: sum.total,
            cards: sum.written,
            own: sum.own,
            tick: tick(sum.on, sum.total),
            collection: Cell {
                value: choices.collection(path).and_then(place).or_else(|| single(&sum.collections)),
                set: own.is_some_and(|r| r.collection.is_some()),
                differ: differ.count(path, |row| {
                    let chosen = choices.collection(path)?;
                    row.collection.as_ref().map(|c| c != chosen)
                }),
            },
            kind: Cell {
                value: said.kind.or_else(|| single(&sum.kinds)),
                set: own.is_some_and(|r| r.kind.is_some()),
                differ: differ.count(path, |row| Some(row.kind? != said.kind?)),
            },
            text: (!sum.texts.is_empty()).then(|| Cell {
                value: said.text.or_else(|| single(&sum.texts)),
                set: own.is_some_and(|r| r.text.is_some()),
                differ: differ.count(path, |row| Some(row.text? != said.text?)),
            }),
            types: sum.types.iter().map(i64::to_string).collect(),
            tags,
            tag_count,
        }
    }

    /// Every tag on the cards at `path` and in the decks inside it, left
    /// out or not, for its menu.
    #[must_use]
    pub fn tags(&self, choices: &Choices, path: &[String]) -> Vec<RowTag> {
        let mut sum = Sum::default();
        for (_, cards) in self.within(path) {
            for card in cards {
                sum.card(card);
            }
        }
        self.tags_of(&sum, choices, path)
    }

    /// Every tag on `card`, in the deck at `path`, left out or not.
    #[must_use]
    pub fn card_tags(&self, choices: &Choices, path: &[String], card: &TableCard) -> Vec<RowTag> {
        let mut sum = Sum::default();
        sum.card(card);
        let mut tags = self.tags_of(&sum, choices, path);
        // What its deck adds is added above it.
        let own = choices.cards.get(&card.key);
        for tag in &mut tags {
            let here = own.is_some_and(|r| r.tags.get(&tag.name) == Some(&TagChoice::Add));
            tag.added = if here { Some(Added::Here) } else { tag.added.map(|_| Added::Above) };
        }
        tags.sort_by_key(|t| rank(t.added));
        tags
    }

    fn tags_of(&self, sum: &Sum, choices: &Choices, path: &[String]) -> Vec<RowTag> {
        let adds = |depth: usize, tag: &str| {
            let row = choices.decks.get(&path[..depth]);
            row.is_some_and(|r| r.tags.get(tag) == Some(&TagChoice::Add))
        };
        let mut tags: Vec<RowTag> = sum
            .tags
            .iter()
            .map(|(&id, &(cards, kept))| {
                let name = self.names[id as usize].clone();
                let added = if adds(path.len(), &name) {
                    Some(Added::Here)
                } else {
                    (0..path.len()).any(|depth| adds(depth, &name)).then_some(Added::Above)
                };
                RowTag { name, cards, tick: tick(kept, cards), added }
            })
            .collect();
        tags.sort_by(|a, b| {
            (rank(a.added), std::cmp::Reverse(a.cards))
                .cmp(&(rank(b.added), std::cmp::Reverse(b.cards)))
                .then_with(|| a.name.cmp(&b.name))
        });
        tags
    }

    /// The cards in the deck at `path` itself, in the file's order.
    #[must_use]
    pub fn cards(&self, path: &[String]) -> &[TableCard] {
        self.decks.get(path).map_or(&[], Vec::as_slice)
    }

    /// The card in the deck at `path` with this key.
    #[must_use]
    pub fn card(&self, path: &[String], key: &str) -> Option<&TableCard> {
        self.cards(path).iter().find(|card| card.key == key)
    }

    /// The deck at `path` and those inside it, with their cards.
    fn within<'a>(
        &'a self,
        path: &'a [String],
    ) -> impl Iterator<Item = (&'a Vec<String>, &'a Vec<TableCard>)> {
        self.decks
            .range::<[String], _>((std::ops::Bound::Included(path), std::ops::Bound::Unbounded))
            .take_while(move |(deck, _)| deck.starts_with(path))
    }
}

fn single<T: Copy>(values: &[T]) -> Option<T> {
    match values {
        [value] => Some(*value),
        _ => None,
    }
}

const fn rank(added: Option<Added>) -> u8 {
    match added {
        Some(Added::Here) => 0,
        Some(Added::Above) => 1,
        None => 2,
    }
}

/// The rows that chose something, by the deck each is in, to count those
/// inside a row that chose otherwise.
struct Differ<'c> {
    rows: Vec<(&'c [String], &'c RowChoice)>,
}

impl<'c> Differ<'c> {
    fn new(table: &'c Table, choices: &'c Choices) -> Differ<'c> {
        let mut rows: Vec<(&[String], &RowChoice)> = choices
            .decks
            .iter()
            .filter(|(path, _)| table.into.contains_key(*path))
            .map(|(path, row)| (path.as_slice(), row))
            .collect();
        if !choices.cards.is_empty() {
            for (path, cards) in &table.decks {
                rows.extend(cards.iter().filter_map(|c| Some((path.as_slice(), choices.cards.get(&c.key)?))));
            }
        }
        Differ { rows }
    }

    /// The rows inside `path` for which `differs` says so; its own never
    /// does, being what the others are held to.
    fn count(&self, path: &[String], differs: impl Fn(&RowChoice) -> Option<bool>) -> u32 {
        count(self.rows.iter().filter(|(at, row)| at.starts_with(path) && differs(row) == Some(true)).count())
    }
}
