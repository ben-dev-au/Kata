// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which card here each question of a joined picture belongs to. A file may
//! hold some of a picture's parts, or show one with another question than it
//! did, so which parts it puts together says little of how they stand here:
//! a question goes to the card that asks it already, and only one no card
//! asks goes by the file.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_core::prompts::prompt_keys;
use kata_core::store::SourceState;

use super::anki::source_id;
use super::classify::on_question;
use crate::convert::occlusion;
use crate::package::{Note, Package};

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

/// Settles a package kept to be planned again; whether that changed it.
#[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
pub fn settle(package: &mut Package, known: &HashMap<String, SourceState>) -> bool {
    let pictures = changes(package, known);
    let is_changed = !pictures.is_empty();
    apply(package, pictures);
    is_changed
}

/// What one note asks of a card.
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
    notes
        .into_iter()
        .filter_map(|(set, notes)| {
            let cards = cards(package, set, &notes, here.get_mut(set)?);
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

fn cards(package: &Package, set: &str, notes: &[usize], here: &mut [Here<'_>]) -> Cards {
    // Of two that ask the same, a card before a deleted one.
    here.sort_by_key(|h| (h.state.deleted, h.guid));
    let asked_here: Vec<BTreeSet<u16>> = here.iter().map(|h| asked(&h.state.asks)).collect();
    let mut first: BTreeMap<u16, usize> = BTreeMap::new();
    for (at, numbers) in asked_here.iter().enumerate() {
        for &number in numbers {
            first.entry(number).or_insert(at);
        }
    }
    let by_guid: HashMap<&str, usize> = here.iter().enumerate().map(|(at, h)| (h.guid, at)).collect();
    // A part copied with other words is asked by two cards: each note's own
    // comes first.
    let asker = |guid: &str, number: u16| {
        let own = by_guid.get(guid).filter(|&&at| asked_here[at].contains(&number));
        own.or_else(|| first.get(&number)).copied()
    };
    let asks: Vec<BTreeSet<u16>> = notes.iter().map(|&at| numbers(&package.notes[at])).collect();
    let mut spoken_for: HashSet<usize> = HashSet::new();
    for (&at, asks) in notes.iter().zip(&asks) {
        spoken_for.extend(asks.iter().filter_map(|&number| asker(&package.notes[at].guid, number)));
    }
    let mut taken: HashSet<String> = here
        .iter()
        .map(|h| h.guid)
        .chain(notes.iter().map(|&at| package.notes[at].guid.as_str()))
        .map(str::to_owned)
        .collect();
    let mut cards = Cards::new();
    for (&at, asks) in notes.iter().zip(asks) {
        let own = &package.notes[at].guid;
        let mut pieces: BTreeMap<usize, BTreeSet<u16>> = BTreeMap::new();
        let mut new = BTreeSet::new();
        for number in asks {
            match asker(own, number) {
                Some(card) => pieces.entry(card).or_default().insert(number),
                None => new.insert(number),
            };
        }
        // What no card asks goes with most of the rest.
        let most = pieces
            .iter()
            .max_by_key(|(card, numbers)| {
                (!here[**card].state.deleted, numbers.len(), here[**card].guid == own, usize::MAX - **card)
            })
            .map(|(&card, _)| card);
        if let Some(card) = most {
            pieces.entry(card).or_default().append(&mut new);
        }
        for (card, numbers) in pieces {
            cards.entry(here[card].guid.to_owned()).or_default().push(Piece { note: at, numbers });
        }
        if most.is_none() {
            // The card here of its name is another note's.
            let is_anothers = by_guid.get(own.as_str()).is_some_and(|card| spoken_for.contains(card));
            let guid = if is_anothers { free(set, new.first().copied(), &mut taken) } else { own.clone() };
            cards.entry(guid).or_default().push(Piece { note: at, numbers: new });
        }
    }
    cards
}

/// A name no other card of the picture has, for the one whose lowest number
/// is `lowest`.
fn free(set: &str, lowest: Option<u16>, taken: &mut HashSet<String>) -> String {
    let mut guid = format!("{}{set}-{}", occlusion::JOINED, lowest.unwrap_or(0));
    while !taken.insert(guid.clone()) {
        guid.push_str("-0");
    }
    guid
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
        let number = u16::try_from(card.ord + 1).unwrap_or(0);
        if let Some(&note) = moved.get(&(card.note, number)) {
            card.note = note;
        }
    }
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
            for (i, (field, more)) in note.fields.iter_mut().zip(&other.fields).enumerate() {
                if is_told(i) {
                    *field = occlusion::each_once(
                        [field.as_str(), more.as_str()].iter().flat_map(|f| f.split(occlusion::BETWEEN)),
                    );
                }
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
