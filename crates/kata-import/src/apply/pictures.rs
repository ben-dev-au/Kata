// SPDX-License-Identifier: AGPL-3.0-or-later
//! A file exported without its pictures, or with some of them gone, still
//! names them. A card already here shows them, so it takes the file's text
//! and keeps its own pictures in it.

use std::collections::HashSet;

use kata_core::model::NewCard;
use kata_core::store::CardDetail;
use kata_core::store::media::is_image_name;

use super::{Rewrite, fields_mut, name_of, relink, rewrite};
use crate::convert::escape::encode_uri;

/// Points the pictures `new` names and the file lacks at those the card
/// `here` shows: the ones `new` doesn't give, each in its turn, or where it
/// shows as many in all, the one in the same place. False when neither
/// tells which is which: the card is best left as it is.
pub(super) fn keep(new: &mut NewCard, here: Option<&CardDetail>, missing: &[String]) -> bool {
    let Some(here) = here else { return true };
    let missing: HashSet<String> = missing.iter().map(|name| encode_uri(name)).collect();
    let is_stored = |target: &str| target.strip_prefix("media/").is_some_and(is_image_name);
    let mut named = targets([&new.front, &new.back, &new.extra]);
    named.retain(|target| missing.contains(target) || is_stored(target));
    let wanted: Vec<&String> = named.iter().filter(|target| missing.contains(*target)).collect();
    let mut shown = targets([&here.front, &here.back, &here.extra]);
    // A field kept apart may hold more of them than the card shows.
    let apart = shown.iter().any(|target| target.starts_with("media/") && !is_stored(target));
    shown.retain(|target| is_stored(target));
    let spare: Vec<&String> = shown.iter().filter(|target| !named.contains(target)).collect();
    if wanted.is_empty() || (spare.is_empty() && !apart) {
        return true;
    }
    let pairs: Vec<(&String, &String)> = if apart {
        return false;
    } else if spare.len() == wanted.len() {
        wanted.into_iter().zip(spare).collect()
    } else if shown.len() == named.len() {
        named.iter().zip(&shown).filter(|(target, _)| missing.contains(*target)).collect()
    } else {
        return false;
    };
    let links = pairs.into_iter().map(|(name, stored)| (name.clone(), stored.clone())).collect();
    for field in fields_mut(new) {
        relink(field, &links, &HashSet::new());
    }
    true
}

/// Where the links and pictures of `fields` point, each once, in order.
fn targets(fields: [&String; 3]) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for field in fields {
        for (open, end) in [("](", ')'), ("src=\"", '"')] {
            rewrite(field, open, end, None, |_, target| {
                let target = name_of(target).replace("&amp;", "&");
                if seen.insert(target.clone()) {
                    found.push(target);
                }
                Rewrite::Keep
            });
        }
    }
    found
}
