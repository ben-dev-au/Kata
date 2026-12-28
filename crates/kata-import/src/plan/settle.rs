// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which card here each question of a joined picture belongs to. A file may
//! hold some of a picture's parts, or show one with another question than it
//! did, so which parts it puts together says little of how they stand here:
//! a question goes to the card that asks it already, and only one no card
//! asks goes by the file.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_core::prompts::prompt_keys;
use kata_core::store::{ImportReview, SourceState};

use super::anki::{grade, source_id};
use super::classify::{on_question, only_on_answer};
use crate::convert::occlusion;
use crate::package::{Note, Package, SourceCard};

/// `package` with each joined picture's notes as the cards here have them:
/// one note for each card, asking what that card does.
pub(super) fn settled<'p>(package: &'p Package, known: &HashMap<String, SourceState>) -> Cow<'p, Package> {
    let changes = changes(package, known);
    if changes.is_empty() {
        return Cow::Borrowed(package);
    }
    let mut package = package.clone();
    apply(&mut package, changes);
    Cow::Owned(package)
}

/// Settles a package kept to be planned again, each time from what its file
/// says: notes made one for the cards as they were may be several since.
#[derive(Debug, Default)]
pub struct Settling {
    /// The notes and cards as read; none while the package has them so.
    as_read: Option<(Vec<Note>, Vec<SourceCard>)>,
    changes: Vec<Cards>,
}

impl Settling {
    /// Settles `package` by the cards here, `known`; whether that changed it.
    #[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
    pub fn settle(&mut self, package: &mut Package, known: &HashMap<String, SourceState>) -> bool {
        let settled = self.as_read.take().map(|as_read| swap(package, as_read));
        let changes = changes(package, known);
        if changes == self.changes {
            self.as_read = settled.map(|settled| swap(package, settled));
            return false;
        }
        if !changes.is_empty() {
            self.as_read = Some((package.notes.clone(), package.cards.clone()));
        }
        apply(package, changes.clone());
        self.changes = changes;
        true
    }
}

/// Gives `package` these notes and cards, for those it had.
fn swap(package: &mut Package, with: (Vec<Note>, Vec<SourceCard>)) -> (Vec<Note>, Vec<SourceCard>) {
    (std::mem::replace(&mut package.notes, with.0), std::mem::replace(&mut package.cards, with.1))
}

/// What one note asks of a card.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    /// The note's place in the package.
    note: usize,
    numbers: BTreeSet<u16>,
}

/// The notes of one picture, by the guid of the card each piece goes to.
type Cards = BTreeMap<String, Vec<Piece>>;

/// A card here made from a picture's parts.
struct Here<'k> {
    guid: &'k str,
    state: &'k SourceState,
}

/// The pictures whose notes stand otherwise here than in the file.
fn changes(package: &Package, known: &HashMap<String, SourceState>) -> Vec<Cards> {
    let mut notes: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, note) in package.notes.iter().enumerate() {
        if let Some(set) = set_of(&note.guid) {
            notes.entry(set).or_default().push(at);
        }
    }
    if notes.is_empty() {
        return Vec::new();
    }
    let prefix = source_id(package.source, "");
    let mut here: HashMap<&str, Vec<Here<'_>>> = HashMap::new();
    for (id, state) in known {
        let guid = id.strip_prefix(&prefix).unwrap_or_default();
        if let Some(set) = set_of(guid).filter(|set| notes.contains_key(set)) {
            here.entry(set).or_default().push(Here { guid, state });
        }
    }
    if here.is_empty() {
        return Vec::new();
    }
    let answers = Answers::of(package, notes.values().flatten().copied());
    notes
        .into_iter()
        .filter_map(|(set, notes)| {
            let cards = cards(package, &answers, set, &notes, here.get_mut(set)?);
            let as_they_are = cards.len() == notes.len()
                && cards.iter().all(|(guid, pieces)| {
                    matches!(&pieces[..], [piece] if package.notes[piece.note].guid == *guid)
                });
            (!as_they_are).then_some(cards)
        })
        .collect()
}

/// The picture a joined note is of: its guid, without the numbers that tell
/// apart several cards of one picture.
fn set_of(guid: &str) -> Option<&str> {
    let named = guid.strip_prefix(occlusion::JOINED)?;
    Some(named.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-'))
}

/// Which of `all` ask each number.
fn by_number(all: &[BTreeSet<u16>]) -> BTreeMap<u16, Vec<usize>> {
    let mut by: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for (at, numbers) in all.iter().enumerate() {
        for &number in numbers {
            by.entry(number).or_default().push(at);
        }
    }
    by
}

/// When the file's joined notes were answered, by their place in it.
struct Answers(HashMap<(usize, u16), Vec<ImportReview>>);

impl Answers {
    fn of(package: &Package, notes: impl Iterator<Item = usize>) -> Answers {
        let notes: HashMap<i64, usize> = notes.map(|at| (package.notes[at].id, at)).collect();
        let number = |ord: u32| u16::try_from(ord.checked_add(1)?).ok();
        let cards: HashMap<i64, (usize, u16)> = package
            .cards
            .iter()
            .filter_map(|c| Some((c.id, (*notes.get(&c.note)?, number(c.ord)?))))
            .collect();
        let mut answers: HashMap<(usize, u16), Vec<ImportReview>> = HashMap::new();
        for r in &package.reviews {
            if let Some(&at) = cards.get(&r.card)
                && let (Some(key), Some(grade)) = (PromptKey::cloze(at.1), grade(r.grade))
            {
                let answer = ImportReview { key, grade, at_ms: r.at_ms, duration_ms: r.duration_ms };
                answers.entry(at).or_default().push(answer);
            }
        }
        Answers(answers)
    }

    /// Those to `number` of the note at `note`.
    fn to(&self, note: usize, number: u16) -> &[ImportReview] {
        self.0.get(&(note, number)).map_or(&[], Vec::as_slice)
    }
}

/// The numbers a note's shapes ask.
fn numbers(note: &Note) -> BTreeSet<u16> {
    asked(&prompt_keys(CardKind::Picture, note.fields.first().map_or("", String::as_str)))
}

fn asked(keys: &[PromptKey]) -> BTreeSet<u16> {
    let number = |key: &PromptKey| match key {
        PromptKey::Cloze(n) => Some(n.get()),
        _ => None,
    };
    keys.iter().filter_map(number).collect()
}

fn cards(package: &Package, answers: &Answers, set: &str, notes: &[usize], here: &mut [Here<'_>]) -> Cards {
    // Of two that ask the same, a card before a deleted one.
    here.sort_by_key(|h| (h.state.deleted, h.guid));
    let guids: Vec<&str> = notes.iter().map(|&at| package.notes[at].guid.as_str()).collect();
    let mut asks: Vec<BTreeSet<u16>> = notes.iter().map(|&at| numbers(&package.notes[at])).collect();
    let mut places = Places::new(here);
    let mut cards = Cards::new();
    let alike = |note: usize, number: u16, card: usize| {
        let SourceState { held, answers_to, .. } = here[card].state;
        let given = answers.to(notes[note], number);
        let at_its_time = given.iter().filter(|r| held.has(r.key, r.at_ms)).count();
        // Those moved back from the future too, which only their grade and
        // length tell.
        (at_its_time, held.held_of(given, *answers_to))
    };
    let mut pieces = places.claimed(&guids, &mut asks, alike);
    for ((&at, own), (pieces, left)) in notes.iter().zip(&guids).zip(pieces.iter_mut().zip(&mut asks)) {
        // What no card asks goes with most of the rest, unless that card was
        // deleted: it's no part of what was, but for the picture's own card.
        let is_open = |card: usize| !here[card].state.deleted || here[card].guid == *own;
        let most = pieces
            .iter()
            .filter(|(card, _)| is_open(**card))
            .max_by_key(|(card, numbers)| {
                (!here[**card].state.deleted, numbers.len(), here[**card].guid == *own, usize::MAX - **card)
            })
            .map(|(&card, _)| card);
        if let Some(card) = most {
            let more: Vec<u16> = left.iter().copied().filter(|&n| places.claim(card, n)).collect();
            left.retain(|n| !more.contains(n));
            pieces.entry(card).or_default().extend(more);
        }
        for (&card, numbers) in pieces.iter() {
            let piece = Piece { note: at, numbers: numbers.clone() };
            cards.entry(here[card].guid.to_owned()).or_default().push(piece);
        }
    }
    let mut used: HashSet<String> = guids.iter().map(|&guid| guid.to_owned()).collect();
    for ((&at, own), (pieces, left)) in notes.iter().zip(&guids).zip(pieces.iter().zip(asks)) {
        if left.is_empty() && !pieces.is_empty() {
            continue;
        }
        let guid = if places.is_free(own, &left) {
            (*own).to_owned()
        } else {
            places.free(set, left.first().copied(), &mut used)
        };
        cards.entry(guid).or_default().push(Piece { note: at, numbers: left });
    }
    cards
}

/// How many pairs of a note and a card asking one part are looked at: 500
/// copies of it here and in the file, past any picture made by hand.
const MOST_PAIRS: usize = 250_000;

/// The cards here of one picture, and which note of the file has each of
/// their questions. A part copied with other words is asked by two notes,
/// and never by one card for both.
struct Places<'h> {
    here: &'h [Here<'h>],
    by_guid: HashMap<&'h str, usize>,
    asks: Vec<BTreeSet<u16>>,
    claimed: HashSet<(usize, u16)>,
}

impl<'h> Places<'h> {
    fn new(here: &'h [Here<'h>]) -> Places<'h> {
        Places {
            here,
            by_guid: here.iter().enumerate().map(|(at, h)| (h.guid, at)).collect(),
            asks: here.iter().map(|h| asked(&h.state.asks)).collect(),
            claimed: HashSet::new(),
        }
    }

    /// Whether question `number` of `card` was still to be had.
    fn claim(&mut self, card: usize, number: u16) -> bool {
        self.claimed.insert((card, number))
    }

    /// What each note, by its guid, asks of the cards that ask it already.
    /// Takes those numbers out of `asks`. Where several notes or cards ask
    /// one, a card goes with the note whose answers it holds, as `alike`
    /// counts them: names follow how a file groups its parts, and change
    /// with it. Then a note's own card comes first, and it alone does past
    /// [`MOST_PAIRS`].
    fn claimed(
        &mut self,
        guids: &[&str],
        asks: &mut [BTreeSet<u16>],
        alike: impl Fn(usize, u16, usize) -> (usize, usize),
    ) -> Vec<BTreeMap<usize, BTreeSet<u16>>> {
        let (askers, askings) = (by_number(&self.asks), by_number(asks));
        let mut pieces: Vec<BTreeMap<usize, BTreeSet<u16>>> = vec![BTreeMap::new(); guids.len()];
        for (number, notes) in askings {
            let cards = askers.get(&number).map_or(&[][..], Vec::as_slice);
            let own = |note: usize| {
                self.by_guid.get(guids[note]).copied().filter(|card| cards.binary_search(card).is_ok())
            };
            let pairs: Vec<(usize, usize)> = if notes.len().saturating_mul(cards.len()) > MOST_PAIRS {
                let owns: Vec<(usize, usize)> =
                    notes.iter().filter_map(|&note| Some((note, own(note)?))).collect();
                let taken: HashSet<usize> = owns.iter().map(|&(_, card)| card).collect();
                let rest = notes.iter().copied().filter(|&note| own(note).is_none());
                let free = cards.iter().copied().filter(|card| !taken.contains(card));
                owns.iter().copied().chain(rest.zip(free)).collect()
            } else {
                let mut pairs: Vec<_> = notes
                    .iter()
                    .flat_map(|&note| cards.iter().map(move |&card| (note, card)))
                    .map(|(note, card)| {
                        (Reverse((alike(note, number, card), own(note) == Some(card))), card, note)
                    })
                    .collect();
                pairs.sort_unstable();
                pairs.into_iter().map(|(_, card, note)| (note, card)).collect()
            };
            for (note, card) in pairs {
                if asks[note].contains(&number) && self.claim(card, number) {
                    asks[note].remove(&number);
                    pieces[note].entry(card).or_default().insert(number);
                }
            }
        }
        pieces
    }

    /// Whether a note asking `numbers`, which no card here has for it, is
    /// the card `guid` still: not one another note has, nor a deleted one
    /// that never asked them.
    fn is_free(&self, guid: &str, numbers: &BTreeSet<u16>) -> bool {
        let Some(&card) = self.by_guid.get(guid) else { return true };
        let state = self.here[card].state;
        // A card of another kind now doesn't say what it asked.
        if state.kind != CardKind::Picture {
            return true;
        }
        let asks = &self.asks[card];
        let is_anothers = asks.iter().any(|&number| self.claimed.contains(&(card, number)));
        let is_no_part = state.deleted && !numbers.is_empty() && asks.is_disjoint(numbers);
        !is_anothers && !is_no_part
    }

    /// A name no other card of the picture has, for the one whose lowest
    /// number is `lowest`; or the card that had it, if that's of another
    /// kind now.
    fn free(&self, set: &str, lowest: Option<u16>, used: &mut HashSet<String>) -> String {
        let is_picture = |guid: &str| {
            self.by_guid.get(guid).is_some_and(|&card| self.here[card].state.kind == CardKind::Picture)
        };
        let mut guid = format!("{}{set}-{}", occlusion::JOINED, lowest.unwrap_or(0));
        while is_picture(&guid) || !used.insert(guid.clone()) {
            guid.push_str("-0");
        }
        guid
    }
}

fn apply(package: &mut Package, changes: Vec<Cards>) {
    if changes.is_empty() {
        return;
    }
    let mut next_id = package.notes.iter().map(|n| n.id).max().unwrap_or(0);
    // Each note's question that goes to another: `(note, number)` to its new note.
    let mut moved: HashMap<(i64, u16), i64> = HashMap::new();
    let mut gone = HashSet::new();
    let mut made = Vec::new();
    for cards in changes {
        let mut kept: HashSet<usize> = HashSet::new();
        gone.extend(cards.values().flatten().map(|piece| piece.note));
        for (guid, pieces) in cards {
            let (base, mut note) = merged(package, &pieces);
            note.guid = guid;
            // The first card made of a note takes its place.
            let place = kept.insert(base).then_some(base);
            if place.is_none() {
                next_id = next_id.saturating_add(1);
                note.id = next_id;
            }
            for piece in &pieces {
                let from = package.notes[piece.note].id;
                moved.extend(piece.numbers.iter().map(|&number| ((from, number), note.id)));
            }
            made.push((place, note));
        }
    }
    for (place, note) in made {
        match place {
            Some(at) => {
                gone.remove(&at);
                package.notes[at] = note;
            }
            None => package.notes.push(note),
        }
    }
    let mut at = 0;
    package.notes.retain(|_| {
        at += 1;
        !gone.contains(&(at - 1))
    });
    for card in &mut package.cards {
        let number = u16::try_from(card.ord.saturating_add(1)).unwrap_or(0);
        if let Some(&note) = moved.get(&(card.note, number)) {
            card.note = note;
        }
    }
}

/// What one part's field says and another's, each part's words once.
fn joined(field: &str, more: Option<&String>) -> String {
    let more = more.map_or("", String::as_str);
    occlusion::each_once([field, more].iter().flat_map(|f| f.split(occlusion::BETWEEN)))
}

/// One note of `pieces`: the words of the one that asks most, with what the
/// others tell with the answer; and that one's place.
fn merged(package: &Package, pieces: &[Piece]) -> (usize, Note) {
    let base = pieces.iter().rev().max_by_key(|p| p.numbers.len()).unwrap_or(&pieces[0]);
    let mut note = package.notes[base.note].clone();
    let shapes = |piece: &Piece| {
        let shapes = package.notes[piece.note].fields.first().map_or("", String::as_str);
        occlusion::asking_only(shapes, &piece.numbers)
    };
    let mut all = shapes(base);
    let t = package.types.get(&note.mid);
    let question = t.map_or_else(HashSet::new, on_question);
    let is_told =
        |i: usize| i > 1 && t.and_then(|t| t.fields.get(i)).is_some_and(|name| !question.contains(name));
    for piece in pieces.iter().filter(|p| p.note != base.note) {
        all = occlusion::with_questions(&all, &shapes(piece));
        let other = &package.notes[piece.note];
        note.modified_s = note.modified_s.max(other.modified_s);
        note.tags.extend(other.tags.iter().cloned());
        if other.mid == note.mid {
            for (i, field) in note.fields.iter_mut().enumerate().filter(|(i, _)| is_told(*i)) {
                *field = joined(field, other.fields.get(i));
            }
            continue;
        }
        // Another type tells with the answer what its own cards do: in the
        // field of the same name, if this one tells that, else in its first.
        let (Some(t), Some(theirs)) = (t, package.types.get(&other.mid)) else { continue };
        let told: Vec<usize> = only_on_answer(t).into_iter().filter(|&i| i > 1).collect();
        for i in only_on_answer(theirs).into_iter().filter(|&i| i > 1) {
            let same = told.iter().find(|&&at| t.fields[at] == theirs.fields[i]).or(told.first());
            if let Some(field) = same.and_then(|&at| note.fields.get_mut(at)) {
                *field = joined(field, other.fields.get(i));
            }
        }
    }
    let mut seen = HashSet::new();
    note.tags.retain(|tag| seen.insert(tag.clone()));
    if let Some(field) = note.fields.first_mut() {
        *field = all;
    }
    (base.note, note)
}
