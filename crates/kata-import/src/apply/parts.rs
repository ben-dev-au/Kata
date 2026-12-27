// SPDX-License-Identifier: AGPL-3.0-or-later
//! A picture's card here and what a file holds of the same picture, made
//! one. Its parts were notes of their own, which may be in several files, so
//! a file says nothing of the parts it lacks: the card keeps them.

use std::borrow::Cow;
use std::collections::HashSet;

use kata_core::model::{CardKind, NewCard};
use kata_core::store::CardDetail;
use kata_render::{Picture, PictureBox};

use super::pictures::is_stored;
use crate::convert::occlusion::Parts;
use crate::plan::Joins;

/// Whether a picture card's picture is one the library keeps.
pub(super) fn has_picture(card: &NewCard) -> bool {
    Picture::read(&card.front).image.is_some_and(|image| is_stored(image.src))
}

/// Makes `new`, as read from the file, the card `here` becomes.
pub(super) fn join(new: &mut NewCard, here: &CardDetail, joins: Joins) {
    if joins == Joins::Not || here.kind != CardKind::Picture || new.kind != CardKind::Picture {
        return;
    }
    let (given, held) = (Picture::read(&new.front), Picture::read(&here.front));
    if joins == Joins::Questions {
        *new = NewCard {
            kind: here.kind,
            front: with_questions(&here.front, &held, &given, held.image.as_ref().map(|i| i.line)),
            back: here.back.clone(),
            extra: here.extra.clone(),
            tags: here.tags.clone(),
        };
        return;
    }
    // A file without the picture leaves its card the one it shows.
    let line = match (&given.image, &held.image) {
        (Some(given), Some(held)) if !is_stored(given.src) && is_stored(held.src) => Some(held.line),
        (given, _) => given.as_ref().map(|i| i.line),
    };
    let lacks = held.boxes.iter().any(|b| !is_asked(b, &given.boxes));
    new.front = with_questions(&new.front, &given, &held, line);
    if lacks {
        // Nor does it say anything of those parts' words and tags.
        new.extra = both(&here.extra, &new.extra);
        let more = new.tags.drain(..).filter(|tag| !here.tags.contains(tag)).collect::<Vec<_>>();
        new.tags = here.tags.iter().cloned().chain(more).collect();
    }
}

/// `front`, read as `into`, with the picture `line` and the questions only
/// `from` asks: a cover over the same part gives way to its question.
fn with_questions(front: &str, into: &Picture<'_>, from: &Picture<'_>, line: Option<&str>) -> String {
    let more: Vec<&PictureBox<'_>> = from.boxes.iter().filter(|b| !is_asked(b, &into.boxes)).collect();
    if more.is_empty() && line == into.image.as_ref().map(|i| i.line) {
        return front.to_owned();
    }
    let mut boxes: Vec<Cow<'_, str>> = into.boxes.iter().map(|b| Cow::Borrowed(b.text)).collect();
    let mut given_way = HashSet::new();
    for shape in more {
        let covers = |(i, b): (usize, &PictureBox<'_>)| {
            (b.numbers.is_empty()
                && (&b.form, b.at, b.turn) == (&shape.form, shape.at, shape.turn)
                && !given_way.contains(&i))
            .then_some(i)
        };
        match into.boxes.iter().enumerate().find_map(covers) {
            Some(i) => {
                given_way.insert(i);
                boxes[i] = Cow::Borrowed(shape.text);
            }
            None => boxes.push(Cow::Borrowed(shape.text)),
        }
    }
    let broken = into.broken.iter().map(|text| (*text).to_owned());
    Parts {
        question: into.question.clone(),
        picture: line.unwrap_or_default().to_owned(),
        boxes: boxes.into_iter().map(Cow::into_owned).chain(broken).collect(),
    }
    .front()
}

/// Whether one of `boxes` asks what `shape` does, or it asks nothing.
fn is_asked(shape: &PictureBox<'_>, boxes: &[PictureBox<'_>]) -> bool {
    shape.numbers.iter().all(|n| boxes.iter().any(|b| b.numbers.contains(n)))
}

/// Both texts, or the one that holds the other.
fn both(here: &str, given: &str) -> String {
    let (here, given) = (here.trim(), given.trim());
    if here.contains(given) {
        here.to_owned()
    } else if given.contains(here) {
        given.to_owned()
    } else {
        format!("{here}\n\n{given}")
    }
}
