// SPDX-License-Identifier: AGPL-3.0-or-later
//! A file exported without its pictures, or with some of them gone, still
//! names them. A card already here shows them, so it takes the file's text
//! and keeps its own pictures in it.
//!
//! The library keeps a picture by its bytes, not by the name a file gave
//! it, so which is which is told by where each stands: in a field whose
//! words are the same, by its place; else by the words around it; else by
//! its place among as many in the same field, when words there were only
//! added or only taken out. One word in place of another may be all that
//! tells two pictures apart, so then nothing is guessed.

use std::collections::{HashMap, HashSet};

use kata_core::model::NewCard;
use kata_core::store::CardDetail;
use kata_core::store::media::is_image_name;

use super::{Bracketed, Rewrite, fields_mut, name_of, relink, rewrite};
use crate::convert::escape::encode_uri;

/// Points the pictures `new` names and the file lacks at those the card
/// `here` shows. False when Kata can't tell which is which: the card is
/// best left as it is.
pub(super) fn keep(new: &mut NewCard, here: Option<&CardDetail>, missing: &[String]) -> bool {
    let Some(here) = here else { return true };
    let missing: HashMap<String, String> =
        missing.iter().map(|name| (encode_uri(name), String::new())).collect();
    let to = [&new.front, &new.back, &new.extra].map(|field| Field::read(field, &missing));
    let from = [&here.front, &here.back, &here.extra].map(|field| Field::read(field, &missing));
    // One the card here names too was never held, so there's none to keep.
    let never: HashSet<&str> =
        from.iter().flat_map(|f| &f.slots).map(|s| s.target.as_str()).filter(|t| !is_stored(t)).collect();
    let given: HashSet<&str> = to.iter().flat_map(|f| &f.slots).map(|s| s.target.as_str()).collect();
    let mut pairs = Pairs {
        wanted: given.iter().copied().filter(|t| !is_stored(t) && !never.contains(t)).collect(),
        spare: from
            .iter()
            .flat_map(|f| &f.slots)
            .map(|s| s.target.as_str())
            .filter(|t| is_stored(t) && !given.contains(t))
            .collect(),
        found: HashMap::new(),
    };
    // A field kept apart may hold more of them than the card shows.
    let apart = [&here.front, &here.back, &here.extra].iter().any(|field| holds_apart(field));
    if pairs.wanted.is_empty() || (pairs.spare.is_empty() && !apart) {
        return true;
    }
    if apart {
        return false;
    }
    for (to, from) in to.iter().zip(&from).filter(|(to, from)| to.words == from.words) {
        for (name, stored) in to.slots.iter().zip(&from.slots) {
            pairs.pair(name, stored);
        }
    }
    let (alone_to, alone_from) = (alone(&to), alone(&from));
    for (around, name) in &alone_to {
        if let (Some(name), Some(Some(stored))) = (name, alone_from.get(around)) {
            pairs.pair(name, stored);
        }
    }
    let here: Vec<&Slot> = from.iter().flat_map(|f| &f.slots).collect();
    let several = here.len() > 1 || to.iter().map(|f| f.slots.len()).sum::<usize>() > 1;
    for (to, from) in to.iter().zip(&from) {
        let names: Vec<&Slot> = to.slots.iter().filter(|s| pairs.is_wanted(s)).collect();
        let stored: Vec<&Slot> = from.slots.iter().filter(|s| pairs.is_spare(s)).collect();
        let still = |(name, stored): (&&Slot, &&Slot)| stays(name, stored, &here, several);
        if names.len() == stored.len() && names.iter().zip(&stored).all(still) {
            for (name, stored) in names.into_iter().zip(stored) {
                pairs.pair(name, stored);
            }
        }
    }
    let Pairs { wanted, spare, found } = pairs;
    let left = |all: &HashSet<&str>, told: &HashSet<&str>| all.iter().any(|t| !told.contains(t));
    if left(&wanted, &found.keys().copied().collect()) && left(&spare, &found.values().copied().collect()) {
        return false;
    }
    let links = found.into_iter().map(|(name, stored)| (name.to_string(), stored.to_string())).collect();
    for field in fields_mut(new) {
        relink(field, &links, &HashSet::new());
    }
    true
}

fn is_stored(target: &str) -> bool {
    target.strip_prefix("media/").is_some_and(is_image_name)
}

/// Whether `field` links the text file its whole is kept in.
fn holds_apart(field: &str) -> bool {
    field.contains("](media/") && {
        let mut apart = false;
        rewrite(field, "](", ')', None, |_, target| {
            apart |= target.starts_with("media/") && !is_stored(name_of(target));
            Rewrite::Keep
        });
        apart
    }
}

/// Which of the names the file lacks is which picture here, as told so far.
struct Pairs<'a> {
    wanted: HashSet<&'a str>,
    spare: HashSet<&'a str>,
    found: HashMap<&'a str, &'a str>,
}

impl<'a> Pairs<'a> {
    fn is_wanted(&self, slot: &Slot) -> bool {
        self.wanted.contains(slot.target.as_str()) && !self.found.contains_key(slot.target.as_str())
    }

    fn is_spare(&self, slot: &Slot) -> bool {
        self.spare.contains(slot.target.as_str()) && !self.found.values().any(|t| *t == slot.target)
    }

    /// `name` is the picture `stored`, if one is wanted and the other to
    /// spare. A picture may go by two names, but a name is one picture.
    fn pair(&mut self, name: &'a Slot, stored: &'a Slot) {
        if self.is_wanted(name) && self.spare.contains(stored.target.as_str()) {
            self.found.insert(&name.target, &stored.target);
        }
    }
}

/// A picture in a field, and the words on either side of it, as far as the
/// next picture; none where the field starts or ends.
#[derive(Debug)]
struct Slot {
    target: String,
    before: (bool, String),
    after: (bool, String),
}

/// A field's pictures, and its text between them.
struct Field {
    slots: Vec<Slot>,
    words: Vec<String>,
}

impl Field {
    /// The pictures of `field`: those stored, and those named in `missing`.
    fn read(field: &str, missing: &HashMap<String, String>) -> Field {
        let longest = missing.keys().map(String::len).max().unwrap_or(0);
        let bracketed = Bracketed { longest, links: missing };
        let mut found: Vec<(usize, usize, String)> = Vec::new();
        for (open, end) in [("](", ')'), ("src=\"", '"')] {
            rewrite(field, open, end, Some(&bracketed), |out, target| {
                let name = if end == ')' { name_of(target) } else { target };
                let target = name.replace("&amp;", "&");
                if is_stored(&target) || missing.contains_key(&target) {
                    // All before it was kept, so what's written so far is where it is.
                    found.push((out.len(), name.len(), target));
                }
                Rewrite::Keep
            });
        }
        found.sort_by_key(|&(at, ..)| at);
        let mut words = Vec::with_capacity(found.len() + 1);
        let mut from = 0;
        for &(at, len, _) in &found {
            words.push(field[from..at].to_string());
            from = at + len;
        }
        words.push(field[from..].to_string());
        let last = found.len();
        let slots = found
            .into_iter()
            .enumerate()
            .map(|(i, (.., target))| Slot {
                target,
                before: (i == 0, plain(&words[i], i > 0, true)),
                after: (i + 1 == last, plain(&words[i + 1], true, i + 1 < last)),
            })
            .collect();
        Field { slots, words }
    }
}

/// The words between two pictures, without the marks that end the one
/// before and start the one after.
fn plain(text: &str, ends: bool, starts: bool) -> String {
    let mut text = text;
    if starts {
        text = ["![", "<img"].iter().filter_map(|mark| text.rfind(mark)).max().map_or(text, |at| &text[..at]);
    }
    if ends {
        text = text.trim_start_matches([')', '"', '/', '>']);
    }
    text.trim().to_string()
}

fn has_words(text: &str) -> bool {
    text.contains(char::is_alphanumeric)
}

type Around<'a> = (&'a (bool, String), &'a (bool, String));

/// The pictures of a card by the words around them; none for words that
/// are around two.
fn alone(fields: &[Field; 3]) -> HashMap<Around<'_>, Option<&Slot>> {
    let mut found = HashMap::new();
    for slot in fields.iter().flat_map(|f| &f.slots) {
        if has_words(&slot.before.1) || has_words(&slot.after.1) {
            found.entry((&slot.before, &slot.after)).and_modify(|one| *one = None).or_insert(Some(slot));
        }
    }
    found
}

/// Whether the words by `name` say it is still the picture `stored`: on
/// each side the same, or closer to its own than to any other's `here`.
fn stays(name: &Slot, stored: &Slot, here: &[&Slot], several: bool) -> bool {
    let words = |slot: &Slot| [&slot.before.1, &slot.after.1].map(|text| words_of(text));
    let now = words(name);
    let changed = |slot: &Slot| {
        let was = words(slot);
        [0, 1].map(|side| added_or_taken(&now[side], &was[side], several))
    };
    let own = changed(stored);
    let others: Vec<_> =
        here.iter().filter(|other| !std::ptr::eq(**other, stored)).map(|other| changed(other)).collect();
    own.iter().enumerate().all(|(side, own)| match *own {
        None => false,
        Some(0) => true,
        Some(own) => others.iter().all(|other| other[side].is_none_or(|n| n > own)),
    })
}

/// How many words `now` has that `was` lacks, or the other way about; none
/// when each has some of its own. Among `several` pictures, words where
/// there were none don't say which picture they are by.
fn added_or_taken(now: &[String], was: &[String], several: bool) -> Option<usize> {
    let (more, fewer) = if now.len() > was.len() { (now, was) } else { (was, now) };
    if several && fewer.is_empty() && !more.is_empty() {
        return None;
    }
    let mut rest = more.iter();
    fewer.iter().all(|word| rest.any(|one| one == word)).then(|| more.len() - fewer.len())
}

/// The words of `text`, and its signs that may tell two things apart
/// (`<`, `+`, `♂`), without its tags, the marks of Markdown and of a
/// sentence, or what an item of a list starts with.
fn words_of(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        let item = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let numbered = item.len() < line.len() && item.starts_with(['.', ')']);
        let line = if numbered { &item[1..] } else { line.strip_prefix("- ").unwrap_or(line) };
        let (mut word, mut before, mut in_tag) = (String::new(), ' ', false);
        let mut next = line.chars().skip(1);
        for c in line.chars() {
            let after = next.next().unwrap_or(' ');
            in_tag |= c == '<' && before != '\\' && (after == '/' || after.is_ascii_alphabetic());
            if c.is_alphanumeric() && !in_tag {
                word.extend(c.to_lowercase());
            } else {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                let joins = c == '-' && (before == '-' || after == '-' || before.is_alphanumeric());
                if !in_tag && !c.is_whitespace() && !joins && !PLAIN_SIGNS.contains(c) {
                    words.push(c.to_string());
                }
            }
            in_tag &= c != '>';
            before = c;
        }
        if !word.is_empty() {
            words.push(word);
        }
    }
    words
}

/// Signs that say nothing of what a picture is.
const PLAIN_SIGNS: &str = ".,:;!?'\"()[]{}*_`\\|#‘’“”…";
