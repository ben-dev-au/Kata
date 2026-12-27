// SPDX-License-Identifier: AGPL-3.0-or-later
//! Image Occlusion Enhanced's notes, one for each part of a picture, joined
//! into one note for each picture with its shapes as text: what Anki's own
//! kind is, so the plan takes both alike. A picture whose notes or mask file
//! can't be read keeps them as they are, with no shapes a card could be made
//! from, so each is left out and listed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use kata_core::event::MAX_FIELD_BYTES;

use super::mask_file::{Mask, read as read_file};
use crate::convert::escape::decode_uri_component;
use crate::convert::occlusion;
use crate::convert::strip_tags;
use crate::package::{Note, NoteType, Package, PackageFiles, SourceCard};

/// The largest mask file read, and the most read of them all.
const FILE_BYTES: u64 = 4 << 20;
const ALL_BYTES: u64 = 256 << 20;
/// The most text all the joined shapes may be: far past any real file, where
/// one drawing shared by many notes would otherwise be written out for each.
const ALL_SHAPES: usize = 256 << 20;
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
        let named = !picture.is_empty() && !set.contains(|c: char| c.is_whitespace() || "<>\"'&".contains(c));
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

/// The parts of a picture whose other fields say the same: one card.
struct Set {
    parts: Vec<Part>,
    /// What the card's own fields hold.
    words: Vec<String>,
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
        let own = own_fields(package, &parts);
        let new_type = NoteType {
            name: old.name.clone(),
            fields: std::iter::once("Shapes".to_owned()).chain(but(&old.fields, &own)).collect(),
            templates: old.templates.clone(),
            // It only laid the masks over the picture.
            css: String::new(),
            cloze: false,
        };
        for set in sets(package, parts, &own) {
            if let Some(shapes) = shapes(package, &set, &own, &mut drawings) {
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
                (note.mid, note.fields) = (joined, std::iter::once(shapes).chain(set.words).collect());
            } else {
                for part in &set.parts {
                    let note = &mut package.notes[part.note];
                    let words = but(&note.fields, &own);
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

/// The fields that hold the add-on's own things (a note's name, its masks),
/// by place: never a card's words.
fn own_fields(package: &Package, parts: &[Part]) -> BTreeSet<usize> {
    let mut own = BTreeSet::new();
    for part in parts {
        for (i, field) in package.notes[part.note].fields.iter().enumerate() {
            let mask = || images(field).iter().any(|name| ENDS.iter().any(|end| name.ends_with(end)));
            if mask() || NoteId::read(&strip_tags(field)).as_ref() == Some(&part.id) {
                own.insert(i);
            }
        }
    }
    own
}

/// `all` without those at `own`.
fn but<'a>(all: &'a [String], own: &'a BTreeSet<usize>) -> impl Iterator<Item = String> + 'a {
    all.iter().enumerate().filter(|(i, _)| !own.contains(i)).map(|(_, field)| field.clone())
}

/// The parts that make one card each time: one picture's, with the same
/// words. The set with a picture's lowest number comes first, and in each
/// the lowest number first.
fn sets(package: &Package, mut parts: Vec<Part>, own: &BTreeSet<usize>) -> Vec<Set> {
    parts.sort_by(|a, b| (&a.id.set, a.id.number, a.note).cmp(&(&b.id.set, b.id.number, b.note)));
    let mut sets: Vec<Set> = Vec::new();
    // By the hash of what they hold, so the words aren't kept twice.
    let mut at: HashMap<u64, Vec<usize>> = HashMap::new();
    for part in parts {
        let words: Vec<String> = but(&package.notes[part.note].fields, own).collect();
        let mut hasher = DefaultHasher::new();
        (&part.id.set, &words).hash(&mut hasher);
        let places = at.entry(hasher.finish()).or_default();
        let same = |place: &&usize| {
            let set: &Set = &sets[**place];
            set.parts[0].id.set == part.id.set && set.words == words
        };
        if let Some(&place) = places.iter().find(same) {
            sets[place].parts.push(part);
        } else {
            places.push(sets.len());
            sets.push(Set { parts: vec![part], words });
        }
    }
    sets
}

/// The shapes `set`'s card asks, as Anki's own kind writes them; `None` when
/// they can't be carried whole.
fn shapes(
    package: &Package,
    set: &Set,
    own: &BTreeSet<usize>,
    drawings: &mut Drawings<'_>,
) -> Option<String> {
    let first = &set.parts[0];
    let covers_all = first.id.covers_all()?;
    let drawn = first.drawn.as_ref()?;
    let mut asked = BTreeSet::new();
    for part in &set.parts {
        // Two notes for one part, or words where the add-on keeps its own.
        let words = |i: &usize| {
            let text = package.notes[part.note].fields.get(*i).map_or_else(String::new, |f| strip_tags(f));
            !text.trim().is_empty() && NoteId::read(&text).as_ref() != Some(&part.id)
        };
        if part.drawn.as_ref() != Some(drawn) || !asked.insert(part.id.number) || own.iter().any(words) {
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
    let whole = format!("ioe:{}", id.set);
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
