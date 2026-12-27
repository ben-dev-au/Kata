// SPDX-License-Identifier: AGPL-3.0-or-later
//! A picture's card here and what a file holds of the same picture, made
//! one. Its parts were notes of their own, which may be in several files, so
//! a file says nothing of the parts it lacks: the card keeps them.

use std::collections::{HashMap, HashSet};

use kata_core::model::{CardKind, NewCard};
use kata_core::store::CardDetail;
use kata_render::Picture;

use super::pictures::{holds_apart, is_stored};
use super::{fields_mut, relink};
use crate::convert::occlusion::{lacks, with_questions};
use crate::plan::Joins;

/// Whether a picture card's picture is one the library keeps.
pub(super) fn has_picture(card: &NewCard) -> bool {
    Picture::read(&card.front).image.is_some_and(|image| is_stored(image.src))
}

/// Gives `new`, as read from the file, the front and back of the card `here`
/// becomes, and says whose words it has: they are joined once its pictures
/// are told ([`join_words`]).
pub(super) fn join(new: &mut NewCard, here: &CardDetail, joins: Joins) -> Words {
    if joins == Joins::Not || here.kind != CardKind::Picture || new.kind != CardKind::Picture {
        return Words::Given;
    }
    // A file without the picture leaves its card the one it shows, wherever
    // else the card names it too.
    let (given, held) = (Picture::read(&new.front).image, Picture::read(&here.front).image);
    if let (Some(given), Some(held)) = (given, held)
        && !is_stored(given.src)
        && is_stored(held.src)
    {
        let links = HashMap::from([(given.src.to_owned(), held.src.to_owned())]);
        let front = new.front.replacen(given.line, held.line, 1);
        for field in fields_mut(new) {
            relink(field, &links, &HashSet::new());
        }
        new.front = front;
    }
    if joins == Joins::Questions {
        new.front = with_questions(&here.front, &new.front);
        new.back.clone_from(&here.back);
        return Words::Both;
    }
    let (given, held) = (Picture::read(&new.front), Picture::read(&here.front));
    // Nor does a file say anything of the words and tags of parts it lacks.
    let words = if lacks(&given, &held) { Words::Both } else { Words::Given };
    new.front = with_questions(&new.front, &here.front);
    words
}

/// Whose words and tags a joined card has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Words {
    /// The file's.
    Given,
    /// Those here, and what the file says that they don't.
    Both,
}

/// Joins the words told with the answer, and the tags.
pub(super) fn join_words(new: &mut NewCard, here: &CardDetail, words: Words) {
    if words == Words::Given {
        return;
    }
    // Words kept apart were joined before, and can't be told from here.
    new.extra = if holds_apart(&here.extra) { here.extra.clone() } else { both(&here.extra, &new.extra) };
    let more: Vec<String> = new.tags.drain(..).filter(|tag| !here.tags.contains(tag)).collect();
    new.tags = here.tags.iter().cloned().chain(more).collect();
}

/// The words here, then each paragraph of `given` they lack.
fn both(here: &str, given: &str) -> String {
    let (here, given) = (here.trim(), given.trim());
    // A blank line inside code, maths or HTML parts nothing.
    let is_whole = ["```", "~~~", "$$", "<"].iter().any(|sign| given.contains(sign));
    let paragraphs = |text| str::split(text, "\n\n").map(str::trim).filter(|p| !p.is_empty());
    let had: HashSet<&str> = paragraphs(here).collect();
    let is_here = |text: &str| format!("\n\n{here}\n\n").contains(&format!("\n\n{text}\n\n"));
    let more: Vec<&str> = if is_whole {
        Some(given).filter(|given| !is_here(given)).into_iter().collect()
    } else {
        paragraphs(given).filter(|p| !had.contains(p)).collect()
    };
    Some(here).filter(|here| !here.is_empty()).into_iter().chain(more).collect::<Vec<_>>().join("\n\n")
}
