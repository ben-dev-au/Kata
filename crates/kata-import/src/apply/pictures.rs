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
/// `here` shows, those told with the answer left out if they are `apart`.
/// False when Kata can't tell which is which: the card is best left as it is.
pub(super) fn keep(new: &mut NewCard, here: Option<&CardDetail>, missing: &[String], apart: bool) -> bool {
    let Some(here) = here else { return true };
    let missing: HashMap<String, String> =
        missing.iter().map(|name| (encode_uri(name), String::new())).collect();
    let to = [&new.front, &new.back, &new.extra].map(|field| Field::read(field, &missing));
    let all = [&here.front, &here.back, &here.extra].map(|field| Field::read(field, &missing));
    // One the card here names too was never held, so there's none to keep.
    let never: HashSet<&str> =
        all.iter().flat_map(|f| &f.slots).map(|s| s.target.as_str()).filter(|t| !is_stored(t)).collect();
    let extra = if apart { "" } else { here.extra.as_str() };
    let shown = [here.front.as_str(), here.back.as_str(), extra];
    let from = shown.map(|field| Field::read(field, &missing));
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
        torn: false,
    };
    // A field kept apart may hold more of them than the card shows.
    let in_file = shown.iter().any(|field| holds_apart(field));
    if pairs.wanted.is_empty() || (pairs.spare.is_empty() && !in_file) {
        return true;
    }
    if in_file {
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
    let several = [&to, &from].iter().any(|fields| {
        fields.iter().flat_map(|f| &f.slots).map(|s| s.target.as_str()).collect::<HashSet<_>>().len() > 1
    });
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
    let Pairs { wanted, spare, found, torn } = pairs;
    if torn {
        return false;
    }
    let left = |all: &HashSet<&str>, told: &HashSet<&str>| all.iter().any(|t| !told.contains(t));
    if left(&wanted, &found.keys().copied().collect()) && left(&spare, &found.values().copied().collect()) {
        return false;
    }
    // One name in more places than its picture was could be either there.
    let places = |fields: &[Field; 3], target: &str| {
        fields.iter().flat_map(|f| &f.slots).filter(|s| s.target == target).count()
    };
    let spread = found.iter().any(|(name, stored)| places(&to, name) > places(&from, stored).max(1));
    if spread && spare.iter().any(|t| !found.values().any(|told| told == t)) {
        return false;
    }
    let links = found.into_iter().map(|(name, stored)| (name.to_string(), stored.to_string())).collect();
    for field in fields_mut(new) {
        relink(field, &links, &HashSet::new());
    }
    true
}

pub(super) fn is_stored(target: &str) -> bool {
    target.strip_prefix("media/").is_some_and(is_image_name)
}

/// Whether `field` links the text file its whole is kept in.
pub(super) fn holds_apart(field: &str) -> bool {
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
    /// One name was told to be two pictures.
    torn: bool,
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
        if self.wanted.contains(name.target.as_str()) && self.spare.contains(stored.target.as_str()) {
            let told = self.found.entry(&name.target).or_insert(&stored.target);
            self.torn |= *told != stored.target;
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
    /// The words on each side, whichever way they are written.
    loosely: [Vec<String>; 2],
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
        let last = found.len();
        let between = |text: &str| {
            let mut parts = Vec::with_capacity(last + 1);
            let mut from = 0;
            for &(at, len, _) in &found {
                parts.push(text[from..at].to_string());
                from = at + len;
            }
            parts.push(text[from..].to_string());
            parts
        };
        let (words, marked) = (between(field), between(&mark_pairs(field)));
        let sides = |parts: &[String], i: usize| {
            [plain(&parts[i], i > 0, true), plain(&parts[i + 1], true, i + 1 < last)]
        };
        let slots = found
            .into_iter()
            .enumerate()
            .map(|(i, (.., target))| {
                let [before, after] = sides(&words, i);
                let loosely = sides(&marked, i).map(|text| loosely(&text));
                Slot { target, before: (i == 0, before), after: (i + 1 == last, after), loosely }
            })
            .collect();
        Field { slots, words }
    }
}

/// The words between two pictures, without the marks that end the one
/// before and start the one after, whose own words count.
fn plain(text: &str, ends: bool, starts: bool) -> String {
    let (mut text, mut named) = (text, "");
    if starts {
        let mark = ["![", "<img"].iter().filter_map(|mark| Some((text.rfind(mark)?, mark.len()))).max();
        if let Some((at, len)) = mark {
            named = text[at + len..].trim_end_matches("](").trim_end_matches("src=\"").trim();
            text = &text[..at];
        }
    }
    if ends {
        text = text.trim_start_matches([')', '"', '/', '>']);
    }
    // A mark no text holds here keeps its own words from the label's.
    if named.is_empty() { text.trim().to_string() } else { format!("{} ![ {named}", text.trim()) }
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
/// each side the same as they were written, or, read loosely, its own with
/// none in place of another, which no other's `here` could have become.
fn stays(name: &Slot, stored: &Slot, here: &[&Slot], several: bool) -> bool {
    let changes = |slot: &Slot| [0, 1].map(|side| may_be(&name.loosely[side], &slot.loosely[side], several));
    let as_written = [(&name.before.1, &stored.before.1), (&name.after.1, &stored.after.1)]
        .map(|(now, was)| now.split_whitespace().eq(was.split_whitespace()));
    let own = changes(stored);
    let others: Vec<_> =
        here.iter().filter(|other| other.target != stored.target).map(|other| changes(other)).collect();
    [0, 1].into_iter().all(|side| as_written[side] || (own[side] && !others.iter().any(|other| other[side])))
}

/// Whether the words `now` on a side of a picture may be those there `was`,
/// with some added or some taken out: not when each has one the other lacks.
/// Among `several` pictures, words where there were none don't say which
/// picture they are by.
fn may_be(now: &[String], was: &[String], several: bool) -> bool {
    let (more, fewer) = if now.len() > was.len() { (now, was) } else { (was, now) };
    let mut rest = more.iter();
    !(several && fewer.is_empty() && !more.is_empty()) && fewer.iter().all(|word| rest.any(|one| one == word))
}

/// `text` with each star that makes words bold or italic as a [`PAIRED`],
/// which is as long. Stars that find no pair were typed as themselves.
fn mark_pairs(text: &str) -> String {
    let mut marked = text.as_bytes().to_vec();
    // The stars not yet closed: where each run ends, how many, and whether
    // it's inside a word, as in `x**2`. Two such pair in one word only.
    let mut open: Vec<(usize, usize, bool)> = Vec::new();
    let (mut at, mut word_starts) = (0, 0);
    while let Some(c) = text[at..].chars().next() {
        if c.is_whitespace() {
            word_starts = at;
        }
        if c != '*' {
            let rest = &text[at..];
            // Bold ends with its paragraph, and a table kept as HTML has none.
            if rest.starts_with("\n\n") {
                open.clear();
            }
            let table = rest.starts_with("<table").then(|| rest.find("</table>").unwrap_or(rest.len()));
            at += table.unwrap_or_else(|| whole(rest)).max(c.len_utf8());
            continue;
        }
        let mut run = text[at..].len() - text[at..].trim_start_matches('*').len();
        let end = at + run;
        // As Markdown has it: by a word, or by a sign with no word beyond.
        let (before, after) = (text[..at].chars().next_back(), text[end..].chars().next());
        let blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let sign = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && !c.is_alphanumeric());
        let by = |one, beyond| !blank(one) && (!sign(one) || blank(beyond) || sign(beyond));
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if by(before, after) {
            while run > 0 {
                let Some((to, stars, inside)) =
                    open.pop_if(|(to, _, inside)| *to > word_starts || !(*inside && word(after)))
                else {
                    break;
                };
                let pairs = stars.min(run);
                marked[to - pairs..to].fill(PAIRED as u8);
                marked[end - run..end - run + pairs].fill(PAIRED as u8);
                run -= pairs;
                if stars > pairs {
                    open.push((to - pairs, stars - pairs, inside));
                }
            }
        }
        if run > 0 && by(after, before) {
            open.push((end, run, word(before)));
        }
        at = end;
    }
    String::from_utf8(marked).unwrap_or_else(|_| text.to_string())
}

/// The words of `text`, its stars paired by [`mark_pairs`], whichever way
/// they are written: bold, coloured, as a cloze, with curly quotes, a capital
/// first or the marks that end a part of a sentence. In code and maths, and
/// after a backslash, a mark is a sign like any other.
fn loosely(text: &str) -> Vec<String> {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let whole = whole(rest);
        if whole > 0 {
            let (taken, after) = rest.split_at(whole);
            if c == '\\' {
                plain.push_str(taken);
            } else {
                // Each word of code or maths is read as it stands.
                for (i, word) in taken.split_whitespace().enumerate() {
                    plain.push_str(if i > 0 { " " } else { "" });
                    plain.extend([AS_IT_STANDS].into_iter().chain(word.chars()).chain([AS_IT_STANDS]));
                }
            }
            rest = after;
        } else if let Some(after) = past_mark(rest) {
            rest = after;
        } else {
            match c {
                PAIRED => {}
                '\u{2018}' | '\u{2019}' => plain.push('\''),
                '\u{201c}' | '\u{201d}' => plain.push('"'),
                '\u{2026}' => plain.push_str("..."),
                c => plain.push(c),
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    plain
        .split_whitespace()
        .map(|word| word.trim_end_matches(['.', ',', ':', ';', '?']))
        .filter(|word| !word.is_empty())
        .map(|word| {
            // `Aa` and `AA`, or `KRAS` and `Kras`, are two things.
            let mut letters = word.chars().filter(|c| c.is_alphabetic());
            let sentence = letters.next().is_some_and(char::is_uppercase)
                && letters.clone().count() > 1
                && letters.all(char::is_lowercase);
            if sentence && !word.contains(AS_IT_STANDS) { word.to_lowercase() } else { word.to_string() }
        })
        .collect()
}

/// Around each word of code or maths; no card's text holds one.
const AS_IT_STANDS: char = '\u{1}';

/// A star that makes words bold or italic; no card's text holds one.
const PAIRED: char = '\u{2}';

/// How much of the start of `text` is taken as it stands: code or maths, or
/// a sign after a backslash.
fn whole(text: &str) -> usize {
    if let Some(after) = text.strip_prefix('\\') {
        return 1 + after.chars().next().map_or(0, char::len_utf8);
    }
    let Some(mark) = ['`', '$'].into_iter().find(|&mark| text.starts_with(mark)) else { return 0 };
    let run = text.len() - text.trim_start_matches(mark).len();
    text[run..].find(&text[..run]).map_or(run, |end| run + end + run)
}

/// What follows the mark `text` starts with, if it only says how words
/// look, or that they are a cloze.
fn past_mark(text: &str) -> Option<&str> {
    for mark in ["~~", "<u>", "</u>", "</span>", "}}"] {
        if let Some(after) = text.strip_prefix(mark) {
            return Some(after);
        }
    }
    if let Some(cloze) = text.strip_prefix("{{c") {
        let after = cloze.trim_start_matches(|c: char| c.is_ascii_digit());
        return after.strip_prefix("::").filter(|_| after.len() < cloze.len());
    }
    let span = text.strip_prefix("<span")?;
    span.find('>').map(|end| &span[end + 1..])
}
