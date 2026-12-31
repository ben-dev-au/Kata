// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where one note's fields go, of the ways its type gives: by what the note
//! holds alone, before any choice and whatever else is in its file, so that
//! importing it again never moves it.

use std::num::NonZeroU16;

use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_core::prompts::prompt_keys;
use kata_render::{hides, shown_text, unseen};

use super::Side;
use super::classify::Classified;
use crate::convert::{Changes, strip_tags};
use crate::package::Note;

/// What a field gives a card.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Holds {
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

    /// Whether it leaves something on the card.
    pub fn is_shown(self) -> bool {
        matches!(self, Holds::Something | Holds::Signs)
    }

    /// Of a field that is its own words, or blank; none of one to be read
    /// first, as it may hold a tag, a sound or a character never shown.
    pub fn of_plain(field: &str) -> Option<Self> {
        if field.trim().is_empty() {
            return Some(Holds::Nothing);
        }
        // Some characters count as letters but show nothing.
        let has_letter = field.contains(|c: char| c.is_alphanumeric() && is_seen(c));
        let is_plain = has_letter && !field.contains(['<', '&', '[', '!']);
        is_plain.then_some(Holds::Something)
    }

    /// Of a field read as `markdown`, with what that `changes` of it.
    pub fn of(markdown: &str, changes: &Changes, shows_picture: bool) -> Self {
        if shows_picture {
            return Holds::Something;
        }
        let (is_heard, lacks_picture) = (changes.sounds + changes.removed > 0, changes.images > 0);
        let words = shown_text(markdown, strip_tags);
        let is_blank = !words.contains(is_seen);
        match () {
            () if is_blank && lacks_picture => Holds::LostPicture,
            () if is_blank && is_heard => Holds::Sound,
            () if is_blank => Holds::Nothing,
            () if (is_heard || lacks_picture)
                && !words.contains(|c: char| c.is_alphabetic() && is_seen(c)) =>
            {
                Holds::Signs
            }
            () => Holds::Something,
        }
    }
}

/// Whether a character leaves a mark on the card.
fn is_seen(c: char) -> bool {
    !(c.is_whitespace() || c.is_control() || unseen(c) || hides(c))
}

/// Where `note`'s fields go. `held` says what each gives a card, by place.
///
/// Its type's first way that asks and tells something is taken over the last,
/// with all the cards' questions at once; one that asks in words, before one
/// of only a number or a mark. Where Kata can't show all it asks,
/// the rest may only be a hint: it is taken then only if the last way would
/// tell its answer with the question, of a type of several cards.
pub(super) fn place(t: &Classified, note: &Note, held: impl Fn(usize) -> Holds) -> Vec<Side> {
    let Some((together, ways)) = t.ways.split_last() else { return Vec::new() };
    let asks = || (0..together.len()).any(|i| together[i] == Side::Front && held(i) == Holds::Something);
    if ways.iter().all(|sides| sides == together) && (t.kind != CardKind::Basic || asks()) {
        return together.clone();
    }
    let held: Vec<Holds> = (0..note.fields.len()).map(held).collect();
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
        fields.any(|((s, last), held)| (*s, *last) == (Side::Back, Side::Front) && *held != Holds::Nothing)
    };
    let is_better = |sides: &[Side]| {
        (t.kind == CardKind::Cloze || any(sides, Side::Back, &[Holds::Something, Holds::Signs]))
            && (!any(sides, Side::Front, &Holds::LOST) || t.asked.len() > 1 && tells_at_once(sides))
            && keeps_clozes(sides)
    };
    for asked in [Holds::Something, Holds::Signs] {
        let found = ways.iter().find(|sides| any(sides, Side::Front, &[asked]) && is_better(sides));
        if let Some(sides) = found {
            return sides.clone();
        }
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

/// Which of a type's cards, by place, ask what the sides of a note's Kata
/// card do: the ones whose answers they take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Askers {
    pub front: u32,
    /// The one that asks the back of a card asked both ways.
    pub back: Option<u32>,
    /// The number of the first blank, of a question made a cloze.
    pub blank: NonZeroU16,
}

impl Askers {
    /// The type's first card, and its second as the first turned round.
    pub const FIRST: Askers = Askers { front: 0, back: Some(1), blank: NonZeroU16::MIN };

    /// One card alone.
    pub fn only(ord: u32) -> Askers {
        Askers { front: ord, back: None, ..Askers::FIRST }
    }

    /// These, but for `ord` asking the side `key` does. Where it asked the
    /// other, the two are turned round.
    pub fn with(self, key: PromptKey, ord: u32) -> Askers {
        let Askers { front, back, blank } = self;
        match key {
            PromptKey::Back if front == ord => {
                Askers { front: back.unwrap_or(front), back: Some(ord), blank }
            }
            PromptKey::Back => Askers { front, back: Some(ord), blank },
            _ if back == Some(ord) => Askers { front: ord, back: Some(front), blank },
            _ => Askers { front: ord, back, blank },
        }
    }

    /// Of a note with its fields on `sides` and the cards `ords`, made a card
    /// of `kind`; `held` says what each field gives a card. The first where
    /// none asks just that.
    pub fn of(
        t: &Classified,
        kind: CardKind,
        ords: &[u32],
        sides: &[Side],
        held: impl Fn(usize) -> Holds,
    ) -> Askers {
        let on = |side: Side| (0..sides.len()).filter(move |&i| sides[i] == side);
        let is_first = t.asked.first().is_some_and(|asked| on(Side::Front).eq(asked.iter().copied()));
        let is_told_apart = kind == CardKind::Reversed && t.asked.len() > 2;
        // What fields hold takes reading them, and nearly every note is this.
        if *ords == [0] || is_first && ords.contains(&0) && !is_told_apart {
            return Askers::FIRST;
        }
        let held: Vec<Holds> = (0..sides.len()).map(held).collect();
        let is_shown = |i: &usize| held[*i].is_shown();
        // One that asks all this side shows, and nothing the other tells: one
        // that asks with nothing lost that this side doesn't have, before the
        // rest.
        let asks = |side: Side, other: Side, but: Option<u32>| {
            let shown: Vec<usize> = on(side).filter(is_shown).collect();
            let fits = |ord: &&u32| {
                let asked = t.asked.get(**ord as usize);
                Some(**ord) != but
                    && !shown.is_empty()
                    && asked.is_some_and(|asked| {
                        shown.iter().all(|i| asked.contains(i))
                            && !asked.iter().any(|i| sides[*i] == other && is_shown(i))
                    })
            };
            let loses = |ord: &&u32| {
                t.asked[**ord as usize].iter().any(|&i| sides[i] != side && Holds::LOST.contains(&held[i]))
            };
            ords.iter().filter(fits).min_by_key(loses).copied()
        };
        let front = asks(Side::Front, Side::Back, None).unwrap_or(0);
        let back = asks(Side::Back, Side::Front, Some(front)).or((front == 0).then_some(1));
        Askers { front, back, blank: NonZeroU16::MIN }
    }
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
