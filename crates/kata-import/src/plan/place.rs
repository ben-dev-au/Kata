// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where one note's fields go, of the ways its type gives: by what the note
//! holds alone, before any choice and whatever else is in its file, so that
//! importing it again never moves it.

use kata_core::model::CardKind;
use kata_core::prompts::prompt_keys;

use super::Side;
use super::classify::Classified;
use crate::convert::{image_names, plays, seen_text};
use crate::package::Note;

/// What a field gives a card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    Nothing,
    /// Only what Kata can't play or show: a sound, or a picture not kept.
    Sound,
    LostPicture,
    /// No letters beside one of those: a sum, or only the sound's length.
    Signs,
    Something,
}

impl Holds {
    const LOST: [Holds; 3] = [Holds::Sound, Holds::LostPicture, Holds::Signs];

    fn of(html: &str, is_kept: impl Fn(&str) -> bool) -> Self {
        let pictures = image_names(html);
        if pictures.iter().any(|name| is_kept(name)) {
            return Holds::Something;
        }
        let is_heard = plays(html);
        let words = seen_text(html);
        match () {
            () if words.trim().is_empty() && !pictures.is_empty() => Holds::LostPicture,
            () if words.trim().is_empty() && is_heard => Holds::Sound,
            () if words.trim().is_empty() => Holds::Nothing,
            () if (is_heard || !pictures.is_empty()) && !words.contains(char::is_alphabetic) => Holds::Signs,
            () => Holds::Something,
        }
    }
}

/// Where `note`'s fields go. `is_kept` says whether Kata keeps a picture.
///
/// Its type's first way that asks and tells something is taken over the last,
/// with all the cards' questions at once. Where Kata can't show all it asks,
/// the rest may only be a hint: it is taken then only if the last way would
/// tell its answer with the question, of a type of several cards.
pub(super) fn place(t: &Classified, note: &Note, is_kept: impl Fn(&str) -> bool) -> Vec<Side> {
    let Some((together, ways)) = t.ways.split_last() else { return Vec::new() };
    let is_heard = || note.fields.iter().any(|field| plays(field));
    if ways.iter().all(|sides| sides == together) && !(t.kind == CardKind::Basic && is_heard()) {
        return together.clone();
    }
    let held: Vec<Holds> = note.fields.iter().map(|field| Holds::of(field, &is_kept)).collect();
    let any = |sides: &[Side], side: Side, held_as: &[Holds]| {
        sides.iter().zip(&held).any(|(s, held)| *s == side && held_as.contains(held))
    };
    let keeps_clozes = |sides: &[Side]| {
        let moved = sides.iter().zip(together).zip(&note.fields).filter(|((s, was), _)| s != was);
        let mut lost = moved.filter(|((_, was), _)| **was == Side::Front);
        !lost.any(|(_, field)| !prompt_keys(CardKind::Cloze, field).is_empty())
    };
    let tells_at_once = |sides: &[Side]| {
        let mut fields = sides.iter().zip(together).zip(&held);
        fields.any(|((s, last), held)| (*s, *last, *held) == (Side::Back, Side::Front, Holds::Something))
    };
    let is_better = |sides: &[Side]| {
        any(sides, Side::Front, &[Holds::Something, Holds::Signs])
            && (t.kind == CardKind::Cloze || any(sides, Side::Back, &[Holds::Something]))
            && (!any(sides, Side::Front, &Holds::LOST) || t.cards > 1 && tells_at_once(sides))
            && keeps_clozes(sides)
    };
    if let Some(sides) = ways.iter().find(|sides| is_better(sides)) {
        return sides.clone();
    }
    let mut sides = together.clone();
    // One that asks with a sound alone asks with the first of its answers
    // instead, if another is left to tell.
    let asks = [Holds::Something, Holds::Signs, Holds::LostPicture];
    if t.kind == CardKind::Basic
        && any(&sides, Side::Front, &[Holds::Sound])
        && !any(&sides, Side::Front, &asks)
    {
        let mut told = (0..sides.len().min(held.len()))
            .filter(|&i| sides[i] == Side::Back && held[i] == Holds::Something);
        if let (Some(first), Some(_)) = (told.next(), told.next()) {
            sides[first] = Side::Front;
        }
    }
    sides
}

/// Where most of a type's notes have their fields, the first met of any as
/// many: what is said of the type.
pub(super) fn usual<'p>(placed: impl Iterator<Item = &'p Vec<Side>>) -> Option<&'p Vec<Side>> {
    let mut counts: Vec<(&Vec<Side>, usize)> = Vec::new();
    for sides in placed {
        match counts.iter_mut().find(|(of, _)| *of == sides) {
            Some((_, count)) => *count += 1,
            None => counts.push((sides, 1)),
        }
    }
    counts.into_iter().rev().max_by_key(|(_, count)| *count).map(|(sides, _)| sides)
}
