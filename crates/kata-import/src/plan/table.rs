// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import's table: a row for everything, one for each deck and one for
//! each card, each with what it comes in as and which of that was chosen
//! on the row itself.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kata_core::ids::{CardId, CollectionId};
use kata_core::model::CardKind;
use kata_core::store::{ImportCollection, SourceState};

use super::check::{Check, Fill, Stands};
use super::choices::{Choices, RowChoice, Said, TagChoice, TagRules, TextAs};
use super::places::{Places, place_in};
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
#[allow(clippy::struct_excessive_bools, reason = "separate facts about one card")]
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
    /// Whether it takes what's chosen for it; one that doesn't stays the
    /// card it is here.
    pub takes: bool,
    /// What it lacks, and how that stands.
    pub check: Option<Check>,
    /// What it was given for one side, still lacking the other.
    pub given: Option<Box<Fill>>,
    /// The card it is here, if it's here and not deleted.
    here: Option<CardId>,
    /// Its tags, those left out included, by place in the table's names.
    tags: Vec<(u32, bool)>,
}

impl TableCard {
    /// Whether it comes in as a card not here yet, or could.
    fn is_fresh(&self) -> bool {
        self.takes && self.here.is_none()
    }

    /// Its type, as the choices name it; empty for text.
    #[must_use]
    pub fn type_id(&self) -> String {
        self.source_type.map_or_else(String::new, |id| id.to_string())
    }

    /// What it lacks, while that is still to settle.
    fn asks(&self) -> Option<SkipWhy> {
        self.check.filter(|check| check.stands == Stands::Asks).map(|check| check.why)
    }

    /// The card here that takes nothing of the file's, if it is one. One
    /// that would, but can't be made, is shown as the file has it, with why.
    #[must_use]
    pub fn kept(&self) -> Option<CardId> {
        self.here.filter(|_| !self.takes)
    }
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
    /// Those not here yet, which go to its collection; the others stay
    /// where they are.
    pub fresh: u32,
    /// Those here already that this import doesn't write.
    pub stays: u32,
    /// Those that take the type, text and tags chosen.
    pub takes: u32,
    pub tick: Tick,
    /// The place of a collection in the plan's list: where its new cards
    /// go, or, when none are new, where its cards are.
    pub collection: Cell<usize>,
    pub kind: Cell<CardKind>,
    /// None as well when its cards stay as they are here.
    pub text: Option<Cell<TextAs>>,
    /// The source types of its cards, in no order that means anything.
    pub types: Vec<RowType>,
    /// The groups left out together that have cards inside.
    pub left: Vec<(String, SkipWhy)>,
    /// Its cards still to settle; none when there are none.
    pub asks: Option<RowAsks>,
    /// The first [`ROW_TAGS`] of its tags that come in, those added on the
    /// row first, then those added above, then the most used.
    pub tags: Vec<RowTag>,
    /// How many tags come in.
    pub tag_count: u32,
}

/// The cards still to settle in a deck and the decks inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowAsks {
    pub cards: u32,
    /// Where they start: the deck's own come before those inside it.
    pub first: AskingCard,
}

/// A card still to settle, and what it lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskingCard {
    pub key: String,
    /// The deck it is in.
    pub path: Vec<String>,
    /// As `PlannedType::id`; empty for text.
    pub type_id: String,
    pub why: SkipWhy,
}

/// The cards of one source type in a deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowType {
    /// As `PlannedType::id`.
    pub id: String,
    pub cards: u32,
    /// Those in no deck inside it.
    pub own: u32,
}

/// The cards of one type that lack the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckGroup {
    /// As `PlannedType::id`; empty for text.
    pub type_id: String,
    pub why: SkipWhy,
    pub cards: u32,
    /// Those still to settle.
    pub asks: u32,
    /// Those of them that something was said of by themselves, or that were
    /// given their other side, each with its deck: leaving the others out
    /// leaves them.
    pub alone: Vec<Waiting>,
    /// Those that were settled and come in.
    pub kept: u32,
    /// Those settled together, not each by itself.
    pub together: u32,
}

/// A card still to settle, by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub key: String,
    /// The deck it is in.
    pub path: Vec<String>,
    /// Its note's place in the file.
    pub note: usize,
    /// What it was given for its other side.
    pub given: Option<Box<Fill>>,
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
    /// Where the cards here already are, by the same.
    stay: BTreeMap<Vec<String>, Vec<usize>>,
}

/// A table being filled.
#[derive(Default)]
pub(super) struct Filling {
    table: Table,
    ids: HashMap<String, u32>,
    stay: BTreeMap<Vec<String>, Vec<Option<CollectionId>>>,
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
    pub takes: bool,
    pub included: bool,
    pub check: Option<Check>,
    pub given: Option<Box<Fill>>,
    /// The card it is here, if it's here and not deleted.
    pub here: Option<&'a SourceState>,
    /// The tags the file gives it.
    pub tags: &'a [String],
}

impl Filling {
    pub fn add(&mut self, path: &[String], said: &Said, row: Row) {
        let plain = TagRules::default();
        let rules = if row.takes { &said.tags } else { &plain };
        // One that stays has the tags it has here, and how its text was read isn't kept.
        let stays = row.here.filter(|_| !row.takes);
        let text = row.text.filter(|_| stays.is_none());
        let tags = rules
            .offered(stays.map_or(row.tags, |state| &state.tags))
            .into_iter()
            .map(|tag| {
                let kept = !rules.leaves_out(&tag);
                let next = u32::try_from(self.ids.len()).unwrap_or(u32::MAX);
                let id = *self.ids.entry(tag.clone()).or_insert_with(|| {
                    self.table.names.push(tag);
                    next
                });
                (id, kept)
            })
            .collect();
        if let Some(here) = row.here.map(|state| state.collection) {
            put(self.stay.entry(path.to_vec()).or_default(), here);
        }
        let Row { key, note, source_type, kind, state, written, takes, included, check, given, .. } = row;
        let here = row.here.map(|state| state.card);
        let card = TableCard {
            key,
            note,
            source_type,
            kind,
            text,
            included,
            state,
            written,
            takes,
            check,
            given,
            here,
            tags,
        };
        if let Some(cards) = self.table.decks.get_mut(path) {
            cards.push(card);
        } else {
            self.table.decks.insert(path.to_vec(), vec![card]);
        }
    }

    pub fn finish(mut self, places: &mut Places) -> Table {
        for (path, ids) in self.stay {
            let at = |id| place_in(&mut places.collections, &ImportCollection::from(id));
            self.table.stay.insert(path, ids.into_iter().map(at).collect());
        }
        self.table.into = places.decks.iter().map(|(path, place)| (path.clone(), place.into)).collect();
        self.table
    }

    /// The decks holding cards.
    pub fn decks(&self) -> impl Iterator<Item = &[String]> {
        self.table.decks.keys().map(Vec::as_slice)
    }
}

/// What cards come in as, together.
#[derive(Default)]
struct Shown {
    collections: Vec<usize>,
    kinds: Vec<CardKind>,
    texts: Vec<TextAs>,
    /// By the tag's place: the cards it's on, and those of them keeping it.
    tags: HashMap<u32, (u32, u32)>,
}

impl Shown {
    fn card(&mut self, card: &TableCard) {
        put(&mut self.kinds, card.kind);
        if let Some(text) = card.text {
            put(&mut self.texts, text);
        }
        for &(id, kept) in &card.tags {
            let counts = self.tags.entry(id).or_default();
            counts.0 += 1;
            counts.1 += u32::from(kept);
        }
    }

    fn add(&mut self, other: &Shown) {
        other.collections.iter().for_each(|&c| put(&mut self.collections, c));
        other.kinds.iter().for_each(|&k| put(&mut self.kinds, k));
        other.texts.iter().for_each(|&t| put(&mut self.texts, t));
        for (id, counts) in &other.tags {
            let mine = self.tags.entry(*id).or_default();
            mine.0 += counts.0;
            mine.1 += counts.1;
        }
    }
}

/// What a deck's cards add up to.
#[derive(Default)]
struct Sum {
    total: u32,
    written: u32,
    own: u32,
    on: u32,
    fresh: u32,
    takes: u32,
    /// Those here already.
    here: u32,
    stays: u32,
    /// Each source type's cards, and those in no deck inside.
    types: BTreeMap<i64, (u32, u32)>,
    left: BTreeSet<(Option<i64>, SkipWhy)>,
    /// Those still to settle.
    asks: u32,
    /// The cards that take what's chosen, and where those new here go.
    taking: Shown,
    /// The rest, as they are here.
    staying: Shown,
}

impl Sum {
    fn card(&mut self, card: &TableCard) {
        self.total += 1;
        self.own += 1;
        self.written += u32::from(card.written);
        self.on += u32::from(card.included);
        self.fresh += u32::from(card.is_fresh());
        self.takes += u32::from(card.takes);
        self.here += u32::from(card.here.is_some());
        self.stays += u32::from(card.here.is_some() && !card.written);
        if let Some(id) = card.source_type {
            let held = self.types.entry(id).or_default();
            *held = (held.0 + 1, held.1 + 1);
        }
        self.asks += u32::from(card.asks().is_some());
        if let Some(check) = card.check.filter(|c| c.together && c.stands == Stands::Left) {
            self.left.insert((card.source_type, check.why));
        }
        if card.takes { &mut self.taking } else { &mut self.staying }.card(card);
    }

    /// The cards a row speaks for: those that take what's chosen on it, or
    /// all of them when none do.
    fn shown(&self) -> &Shown {
        if self.takes > 0 { &self.taking } else { &self.staying }
    }

    /// Adds a deck inside this one.
    fn inside(&mut self, other: &Sum) {
        self.total += other.total;
        self.written += other.written;
        self.here += other.here;
        self.stays += other.stays;
        self.on += other.on;
        self.fresh += other.fresh;
        self.takes += other.takes;
        for (&id, &(cards, _)) in &other.types {
            self.types.entry(id).or_default().0 += cards;
        }
        self.left.extend(&other.left);
        self.asks += other.asks;
        self.taking.add(&other.taking);
        self.staying.add(&other.staying);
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
            if sum.fresh > 0 {
                sum.taking.collections.extend(self.into.get(path));
            }
            sum.staying.collections.extend(self.stay.get(path).into_iter().flatten());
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
        let shown = sum.shown();
        let mut tags = self.tags_of(sum, choices, path);
        tags.retain(|t| t.tick != Tick::Off);
        let tag_count = count(tags.len());
        tags.truncate(ROW_TAGS);
        let collection = if sum.fresh > 0 {
            choices.collection(path).and_then(place).or_else(|| single(&sum.taking.collections))
        } else {
            // With none here either, all deleted, where they would go.
            if sum.here == 0 { self.into.get(path).copied() } else { single(&sum.staying.collections) }
        };
        DeckRow {
            path: path.to_vec(),
            total: sum.total,
            cards: sum.written,
            own: sum.own,
            fresh: sum.fresh,
            stays: sum.stays,
            takes: sum.takes,
            tick: tick(sum.on, sum.total),
            collection: Cell {
                value: collection,
                set: own.is_some_and(|r| r.collection.is_some()),
                differ: differ.count(path, |row| {
                    let chosen = choices.collection(path)?;
                    row.collection.as_ref().map(|c| c != chosen)
                }),
            },
            kind: Cell {
                // One no card inside can be isn't what they come in as.
                value: said
                    .kind
                    .filter(|kind| sum.takes > 0 && shown.kinds.contains(kind))
                    .or_else(|| single(&shown.kinds)),
                set: own.is_some_and(|r| r.kind.is_some()),
                differ: differ.count(path, |row| Some(row.kind? != said.kind?)),
            },
            text: (!shown.texts.is_empty()).then(|| Cell {
                value: said.text.filter(|_| sum.takes > 0).or_else(|| single(&shown.texts)),
                set: own.is_some_and(|r| r.text.is_some()),
                differ: differ.count(path, |row| Some(row.text? != said.text?)),
            }),
            types: sum
                .types
                .iter()
                .map(|(id, &(cards, own))| RowType { id: id.to_string(), cards, own })
                .collect(),
            left: sum
                .left
                .iter()
                .map(|(id, why)| (id.map_or_else(String::new, |id| id.to_string()), *why))
                .collect(),
            asks: self.asks(path, sum.asks),
            tags,
            tag_count,
        }
    }

    /// The `cards` still to settle at `path` and in the decks inside it.
    fn asks(&self, path: &[String], cards: u32) -> Option<RowAsks> {
        if cards == 0 {
            return None;
        }
        let first = self.within(path).find_map(|(deck, held)| {
            held.iter().find_map(|card| {
                let why = card.asks()?;
                Some(AskingCard { key: card.key.clone(), path: deck.clone(), type_id: card.type_id(), why })
            })
        })?;
        Some(RowAsks { cards, first })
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
        let own = choices.cards.get(&card.key).filter(|_| card.takes);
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
            sum.takes > 0 && row.is_some_and(|r| r.tags.get(tag) == Some(&TagChoice::Add))
        };
        let mut tags: Vec<RowTag> = sum
            .shown()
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

    /// Every card, each deck's together, with the deck it is in.
    pub fn all(&self) -> impl Iterator<Item = (&[String], &TableCard)> {
        self.decks.iter().flat_map(|(path, cards)| cards.iter().map(move |card| (path.as_slice(), card)))
    }

    /// The cards that lack something, grouped by their type and what that
    /// is, the smallest group first.
    #[must_use]
    pub fn checks(&self, choices: &Choices) -> Vec<CheckGroup> {
        let mut groups: BTreeMap<(SkipWhy, Option<i64>), CheckGroup> = BTreeMap::new();
        for (path, card, check) in self.all().filter_map(|(path, card)| Some((path, card, card.check?))) {
            let why = check.why;
            let group = groups.entry((why, card.source_type)).or_insert_with(|| CheckGroup {
                type_id: card.type_id(),
                why,
                cards: 0,
                asks: 0,
                alone: Vec::new(),
                kept: 0,
                together: 0,
            });
            group.cards += 1;
            if card.asks().is_some() {
                group.asks += 1;
                if card.given.is_some() || choices.settled.contains_key(&card.key) {
                    group.alone.push(Waiting {
                        key: card.key.clone(),
                        path: path.to_vec(),
                        note: card.note,
                        given: card.given.clone(),
                    });
                }
            }
            group.kept += u32::from(check.stands == Stands::Kept);
            group.together += u32::from(check.together);
        }
        let mut found: Vec<CheckGroup> = groups.into_values().collect();
        found.sort_by_key(|group| group.cards);
        found
    }

    /// The cards of the type `type_id` that lack the same.
    pub fn lacking<'t>(
        &'t self,
        type_id: &'t str,
        why: SkipWhy,
    ) -> impl Iterator<Item = (&'t [String], &'t TableCard)> {
        self.all()
            .filter(move |(_, card)| card.check.is_some_and(|c| c.why == why) && card.type_id() == type_id)
    }

    /// The deck each card with a choice of its own is in, by the card's key.
    #[must_use]
    pub fn chosen_cards(&self, choices: &Choices) -> Vec<(String, Vec<String>)> {
        if choices.cards.is_empty() && choices.settled.is_empty() {
            return Vec::new();
        }
        let chosen = |card: &&TableCard| {
            choices.cards.contains_key(&card.key) || choices.settled.contains_key(&card.key)
        };
        let found = |(path, cards): (&Vec<String>, &Vec<TableCard>)| -> Vec<(String, Vec<String>)> {
            cards.iter().filter(chosen).map(|card| (card.key.clone(), path.clone())).collect()
        };
        self.decks.iter().flat_map(found).collect()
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
                let cards = cards.iter().filter(|c| c.takes);
                rows.extend(cards.filter_map(|c| Some((path.as_slice(), choices.cards.get(&c.key)?))));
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
