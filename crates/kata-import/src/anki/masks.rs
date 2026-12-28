// SPDX-License-Identifier: AGPL-3.0-or-later
//! Image Occlusion Enhanced's notes, one for each part of a picture, joined
//! into one note for each picture with its shapes as text: what Anki's own
//! kind is, so the plan takes both alike. A picture whose notes or mask file
//! can't be read keeps them as they are, with no shapes a card could be made
//! from, so each is left out and listed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use kata_core::event::MAX_FIELD_BYTES;

use super::mask_file::{Mask, read as read_file};
use crate::convert::escape::decode_uri_component;
use crate::convert::occlusion;
use crate::convert::strip_tags;
use crate::package::{Note, NoteType, Package, PackageFiles, SourceCard};
use crate::plan::{on_front, plainly_on_front};

/// The largest mask file read, and the most read of them all.
const FILE_BYTES: u64 = 4 << 20;
const ALL_BYTES: u64 = 256 << 20;
/// The most text all the joined shapes may be: far past any real file, where
/// one drawing shared by many notes would otherwise be written out for each.
const ALL_SHAPES: usize = 256 << 20;
/// The longest name of a picture read: kept for each of its shapes, and made
/// part of its card's id.
const MAX_NAME: usize = 150;
/// How the add-on ends the names of a note's three mask files: the one over
/// the question, the one over the answer, and the one all are drawn in.
const QUESTION: &str = "-Q.svg";
const ENDS: [&str; 3] = [QUESTION, "-A.svg", DRAWN];
const DRAWN: &str = "-O.svg";

/// What the add-on names a note, `<picture>-<mode>-<number>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct NoteId {
    /// The picture and mode, which all of a picture's notes share.
    set: String,
    number: u16,
}

impl NoteId {
    pub fn read(text: &str) -> Option<NoteId> {
        let (set, number) = text.trim().rsplit_once('-')?;
        let (picture, mode) = set.rsplit_once('-')?;
        let named = !picture.is_empty()
            && set.len() <= MAX_NAME
            && !set.contains(|c: char| c.is_whitespace() || "<>\"'&".contains(c));
        let is_mode = mode.len() == 2 && mode.bytes().all(|b| b.is_ascii_lowercase());
        let digits = number.bytes().all(|b| b.is_ascii_digit());
        let number = number.parse().ok().filter(|n| *n > 0)?;
        (named && is_mode && digits).then(|| NoteId { set: set.to_owned(), number })
    }

    /// Whether every part is covered while one is asked; `None` for a mode
    /// Kata doesn't know.
    fn covers_all(&self) -> Option<bool> {
        match self.set.rsplit_once('-')?.1 {
            "ao" => Some(true),
            "oa" => Some(false),
            _ => None,
        }
    }
}

/// One of the add-on's notes, found.
struct Part {
    /// Its place among the package's notes.
    note: usize,
    id: NoteId,
    /// The file all the picture's shapes are drawn in.
    drawn: Option<String>,
}

/// The parts of a picture whose question reads the same: one card.
struct Set {
    parts: Vec<Part>,
}

/// What a type's fields hold, by place.
struct Columns {
    /// The add-on's own things (a note's name, its masks): never words.
    own: BTreeSet<usize>,
    /// The picture; none when no note has one to itself.
    image: Option<usize>,
    /// What is on the question's side, the picture among them, and any answer
    /// to type in: that is one part's own, so parts are told apart by it.
    question: BTreeSet<usize>,
    count: usize,
}

/// Joins the notes of each picture in `package`, reading its mask file.
pub(super) fn join(package: &mut Package, files: &mut PackageFiles) {
    let mut by_type: BTreeMap<i64, Vec<Part>> = BTreeMap::new();
    for (note, n) in package.notes.iter().enumerate() {
        if let Some(part) = find(note, n) {
            by_type.entry(n.mid).or_default().push(part);
        }
    }
    let mut drawings = Drawings { files, last: None, bytes: 0, written: 0 };
    let mut cards = Cards::of(package);
    let mut guids = HashSet::new();
    let mut gone = HashSet::new();
    for (mid, parts) in by_type {
        let Some(joined) = mid.checked_neg().filter(|id| !package.types.contains_key(id)) else { continue };
        let Some(old) = package.types.get(&mid) else { continue };
        let columns = Columns::of(package, old, &parts);
        let named = |i: usize| old.fields.get(i).cloned().unwrap_or_default();
        let new_type = NoteType {
            name: old.name.clone(),
            fields: std::iter::once("Shapes".to_owned()).chain(columns.each(named)).collect(),
            templates: old.templates.clone(),
            // It only laid the masks over the picture.
            css: String::new(),
            cloze: false,
        };
        for set in sets(package, parts, &columns) {
            if let Some(shapes) = shapes(package, &set, &columns, &mut drawings) {
                let words = columns.joined(package, &set.parts);
                let first = set.parts[0].note;
                let guid = guid(&set.parts[0].id, mid, package.notes[first].id, &mut guids);
                cards.point(package, &set.parts);
                let tags: BTreeSet<String> =
                    set.parts.iter().flat_map(|p| package.notes[p.note].tags.iter().cloned()).collect();
                let modified = set.parts.iter().map(|p| package.notes[p.note].modified_s).max();
                gone.extend(set.parts[1..].iter().map(|p| package.notes[p.note].id));
                let note = &mut package.notes[first];
                (note.guid, note.tags) = (guid, tags.into_iter().collect());
                note.modified_s = modified.unwrap_or(note.modified_s);
                (note.mid, note.fields) = (joined, std::iter::once(shapes).chain(words).collect());
            } else {
                for part in &set.parts {
                    let note = &mut package.notes[part.note];
                    let words = columns.each(|i| note.fields.get(i).cloned().unwrap_or_default());
                    let fields = std::iter::once(occlusion::UNREAD.to_owned()).chain(words).collect();
                    (note.mid, note.fields) = (joined, fields);
                }
            }
        }
        package.types.insert(joined, new_type);
        if !package.notes.iter().any(|n| n.mid == mid) {
            package.types.remove(&mid);
        }
    }
    if !gone.is_empty() {
        package.notes.retain(|n| !gone.contains(&n.id));
    }
    cards.drop_extra(package);
}

/// The part `n` is, told by the mask over its question.
fn find(note: usize, n: &Note) -> Option<Part> {
    if !n.fields.iter().any(|f| f.contains(QUESTION)) {
        return None;
    }
    let named = |end: &str| {
        n.fields.iter().flat_map(|f| images(f)).find_map(|name| name.strip_suffix(end).map(str::to_owned))
    };
    let id = NoteId::read(&named(QUESTION)?)?;
    let drawn = named(DRAWN).map(|name| format!("{name}{DRAWN}"));
    Some(Part { note, id, drawn })
}

/// The names of the images `html` shows.
fn images(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tag in html.split("<img").skip(1) {
        let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
        let Some((_, value)) = tag.split_once("src=") else { continue };
        let name = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next(),
            _ => value.split(|c: char| c.is_ascii_whitespace() || c == '/').next(),
        };
        out.extend(name.map(|n| decode_uri_component(n).unwrap_or_else(|| n.to_owned())));
    }
    out
}

/// What one field of a part holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The add-on's own things and nothing else: the note's name, or masks.
    Own,
    /// None of them.
    Words,
    Both,
}

fn held(field: &str, id: &NoteId) -> Held {
    let is_mask = |name: &String| ENDS.iter().any(|end| name.ends_with(end));
    let (images, text) = (images(field), strip_tags(field));
    let named = NoteId::read(&text).as_ref() == Some(id);
    if !named && !images.iter().any(is_mask) {
        Held::Words
    } else if images.iter().all(is_mask) && (named || text.trim().is_empty()) {
        Held::Own
    } else {
        Held::Both
    }
}

impl Columns {
    fn of(package: &Package, t: &NoteType, parts: &[Part]) -> Columns {
        let count = parts.iter().map(|p| package.notes[p.note].fields.len()).max().unwrap_or(0);
        let count = count.max(t.fields.len());
        // How many of the parts hold at each place the add-on's own things,
        // anything at all, and one image alone.
        let (mut own, mut any, mut alone) =
            (vec![0_usize; count], vec![0_usize; count], vec![0_usize; count]);
        let mut question_mask = vec![0_usize; count];
        for part in parts {
            for (i, field) in
                package.notes[part.note].fields.iter().enumerate().filter(|(_, f)| !f.is_empty())
            {
                any[i] += 1;
                own[i] += usize::from(held(field, &part.id) != Held::Words);
                alone[i] += usize::from(occlusion::is_one_image(field));
                question_mask[i] += usize::from(field.contains(QUESTION));
            }
        }
        // One note's slip doesn't make a field the add-on's.
        let own: BTreeSet<usize> = (0..count).filter(|&i| own[i] * 2 > any[i]).collect();
        let mask = (0..count).max_by_key(|&i| question_mask[i]).unwrap_or(0);
        // The masks lie over the picture, which the add-on keeps just before them.
        let nearness = |i: usize| if i < mask { (1, i) } else { (0, count - i) };
        let places = |names: HashSet<String>| -> BTreeSet<usize> {
            t.fields.iter().enumerate().filter(|(_, name)| names.contains(*name)).map(|(i, _)| i).collect()
        };
        let (front, shown) = (places(on_front(t)), places(plainly_on_front(t)));
        let mut question: BTreeSet<usize> = front.difference(&own).copied().collect();
        // One only told with the answer is never the one asked about.
        let is_shown = |i: &usize| !own.contains(i) && (front.is_empty() || shown.contains(i));
        let image =
            (0..count).filter(|i| is_shown(i) && alone[*i] > 0).max_by_key(|&i| (alone[i], nearness(i)));
        question.extend(image);
        Columns { own, image, question, count }
    }

    /// What `of` gives for each field a joined note keeps: its picture first.
    fn each(&self, of: impl Fn(usize) -> String) -> Vec<String> {
        let rest = (0..self.count).filter(|i| !self.own.contains(i) && Some(*i) != self.image);
        std::iter::once(self.image.map_or_else(String::new, &of)).chain(rest.map(&of)).collect()
    }

    /// The fields of the card `parts` make. What is told with the answers
    /// may differ from part to part: each says its own, once.
    fn joined(&self, package: &Package, parts: &[Part]) -> Vec<String> {
        self.each(|i| {
            let said = parts.iter().filter_map(|p| package.notes[p.note].fields.get(i));
            if self.question.contains(&i) {
                return said.take(1).cloned().collect();
            }
            occlusion::each_once(said.map(String::as_str))
        })
    }
}

/// The parts that make one card each time: one picture's, with the same
/// question. A part copied with other words starts another card, for it and
/// the other copies. The set with a picture's lowest number comes first, and
/// in each the lowest number first.
fn sets(package: &Package, mut parts: Vec<Part>, columns: &Columns) -> Vec<Set> {
    parts.sort_by(|a, b| (&a.id.set, a.id.number, a.note).cmp(&(&b.id.set, b.id.number, b.note)));
    let mut sets: Vec<Set> = Vec::new();
    // All by the hash of what they hold, so the words aren't kept twice.
    let hasher = BuildHasherDefault::<DefaultHasher>::default();
    let mut cards: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut copies: HashMap<(u64, u16), usize> = HashMap::new();
    let mut placed: HashMap<(u64, u16, u64), usize> = HashMap::new();
    for part in parts {
        let fields = &package.notes[part.note].fields;
        let question: Vec<Option<&String>> = columns.question.iter().map(|&i| fields.get(i)).collect();
        let card = hasher.hash_one((&part.id.set, question));
        let words = hasher.hash_one(columns.each(|i| fields.get(i).cloned().unwrap_or_default()));
        let at = *placed.entry((card, part.id.number, words)).or_insert_with(|| {
            let copy = copies.entry((card, part.id.number)).or_default();
            *copy += 1;
            *copy - 1
        });
        let made = cards.entry(card).or_default();
        if let Some(&place) = made.get(at) {
            sets[place].parts.push(part);
        } else {
            made.push(sets.len());
            sets.push(Set { parts: vec![part] });
        }
    }
    sets
}

/// The shapes `set`'s card asks, as Anki's own kind writes them; `None` when
/// they can't be carried whole.
fn shapes(package: &Package, set: &Set, columns: &Columns, drawings: &mut Drawings<'_>) -> Option<String> {
    let first = &set.parts[0];
    let covers_all = first.id.covers_all()?;
    let drawn = first.drawn.as_ref()?;
    let mut asked = BTreeSet::new();
    for part in &set.parts {
        // Two notes for one part, or something out of place: words or a
        // picture where the add-on keeps its own, or its own among them.
        let fields = &package.notes[part.note].fields;
        let misplaced = |(i, field): (usize, &String)| {
            !field.is_empty()
                && held(field, &part.id) != if columns.own.contains(&i) { Held::Own } else { Held::Words }
        };
        if part.drawn.as_ref() != Some(drawn)
            || !asked.insert(part.id.number)
            || fields.iter().enumerate().any(misplaced)
        {
            return None;
        }
    }
    let masks = drawings.read(package, drawn)?;
    if masks.iter().any(|mask| mask.id.set != first.id.set) {
        return None;
    }
    let found: BTreeSet<u16> = masks.iter().map(|mask| mask.id.number).collect();
    if !asked.is_subset(&found) {
        return None;
    }
    let mut out = String::new();
    for mask in masks {
        let here = asked.contains(&mask.id.number);
        if here || covers_all {
            let (number, covers) =
                (if here { mask.id.number } else { 0 }, if covers_all { ":oi=1" } else { "" });
            let _ = writeln!(out, "{{{{c{number}{}{}{covers}}}}}", occlusion::MARK, mask.shape);
        }
        if out.len() > MAX_FIELD_BYTES {
            return None;
        }
    }
    drawings.written += out.len();
    let read = drawings.written <= ALL_SHAPES && occlusion::boxes(&out).is_some();
    read.then(|| out.trim_end().to_owned())
}

/// A name for a picture's card that stays the same each time the file is
/// read: the picture's, with the card's lowest number where it has several.
fn guid(id: &NoteId, mid: i64, note: i64, taken: &mut HashSet<String>) -> String {
    let whole = format!("{}{}", occlusion::JOINED, id.set);
    let numbered = format!("{whole}-{}", id.number);
    let typed = format!("{numbered}-{mid}");
    // A note's own id is no other's.
    let own = format!("{typed}-{note}");
    [whole, numbered, typed].into_iter().find(|guid| taken.insert(guid.clone())).unwrap_or(own)
}

/// The mask files, read one at a time: a picture's cards come together.
struct Drawings<'a> {
    files: &'a mut PackageFiles,
    /// The last one read, by name, and its shapes if it could be read.
    last: Option<(String, Option<Vec<Mask>>)>,
    /// Unpacked so far, and written out as shapes.
    bytes: u64,
    written: usize,
}

impl Drawings<'_> {
    fn read(&mut self, package: &Package, name: &str) -> Option<&Vec<Mask>> {
        if self.last.as_ref().is_none_or(|(last, _)| last != name) {
            let masks = self.unpack(package, name).and_then(|svg| read_file(&svg));
            self.last = Some((name.to_owned(), masks));
        }
        self.last.as_ref()?.1.as_ref()
    }

    fn unpack(&mut self, package: &Package, name: &str) -> Option<String> {
        let entry = &package.media.get(name)?.entry;
        let max = FILE_BYTES.min(ALL_BYTES.checked_sub(self.bytes)?);
        let before = self.files.unpacked;
        let bytes = self.files.media(entry, max);
        self.bytes += self.files.unpacked - before;
        String::from_utf8(bytes.ok()??).ok()
    }
}

/// The package's cards, by note.
struct Cards {
    of: HashMap<i64, Vec<usize>>,
    /// Those a joined note has no place for.
    extra: HashSet<i64>,
}

impl Cards {
    fn of(package: &Package) -> Cards {
        let mut of: HashMap<i64, Vec<usize>> = HashMap::new();
        for (at, card) in package.cards.iter().enumerate() {
            of.entry(card.note).or_default().push(at);
        }
        Cards { of, extra: HashSet::new() }
    }

    /// Makes each part's card the joined note's card for its number. A part
    /// asks one thing, so any more cards an altered type made are dropped.
    fn point(&mut self, package: &mut Package, parts: &[Part]) {
        let joined = package.notes[parts[0].note].id;
        for part in parts {
            let mut cards = self.of.remove(&package.notes[part.note].id).unwrap_or_default();
            cards.sort_by_key(|&at| package.cards[at].ord);
            for (i, at) in cards.into_iter().enumerate() {
                let card: &mut SourceCard = &mut package.cards[at];
                if i == 0 {
                    (card.note, card.ord) = (joined, u32::from(part.id.number) - 1);
                } else {
                    self.extra.insert(card.id);
                }
            }
        }
    }

    fn drop_extra(&self, package: &mut Package) {
        if !self.extra.is_empty() {
            package.cards.retain(|c| !self.extra.contains(&c.id));
            package.reviews.retain(|r| !self.extra.contains(&r.card));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_id_is_a_picture_a_mode_and_a_number() {
        let read = |text: &str| NoteId::read(text).map(|id| (id.set, id.number));
        assert_eq!(read(" 3f9c-e1-ao-4 "), Some(("3f9c-e1-ao".into(), 4)));
        assert!(read(&format!("{}-ao-1", "a".repeat(147))).is_some());
        assert_eq!(read(&format!("{}-ao-1", "a".repeat(148))), None);
        for not in
            ["", "svg_1", "ao-1", "-ao-1", "a-ao-0", "a-ao-+1", "a-ao-99999", "a-AO-1", "a b-ao-1", "a-b-1"]
        {
            assert_eq!(read(not), None, "{not}");
        }
    }

    #[test]
    fn an_image_is_named_however_it_is_quoted() {
        let html = "x <img src=\"a b.svg\"><img alt='' src='c%20d.svg' /> <img src=e.svg> <img>";
        assert_eq!(images(html), ["a b.svg", "c d.svg", "e.svg"]);
    }
}
