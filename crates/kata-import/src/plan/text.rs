// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan for text: rows of a pasted list, a text file or a spreadsheet,
//! or the cards found in Markdown notes. Text has no ids, so each row's
//! card is marked with a key made from its file's name and the row's own
//! cells; a row whose key a card here holds is skipped, however that card
//! reads now (edited, or its long back or images stored apart).

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use kata_core::event::SourceMark;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{ImportCard, SourceState};
use sha2::{Digest, Sha256};

use super::anki::Preview;
use super::check::{Asking, How, Settled, Stands, With};
use super::choices::{Choices, Said, TextAs};
use super::places::{Here, Places};
use super::shape::Shape;
use super::table::{CardState, Filling, Row};
use super::{
    ImportPlan, Joins, MediaPlan, PlannedCard, PlannedDeck, Progress, Side, SkipWhy, Skips, count, dedupe,
};
use crate::convert::escape::escape;
use crate::convert::{Changes, ConvertOptions, markdown_as_written, to_markdown_after};
use crate::notes::{NoteCard, NoteKind, NotesSource};
use crate::text::{Role, TextSource};

/// The start of the keys of rows from a file named `name`, as
/// `Library::sources` is asked for them; `None` for pasted text, which has
/// no name and isn't matched. The name is hashed, so any name fits a key.
#[must_use]
pub fn row_prefix(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    // A repeat download (`words (1).csv`) is the same file.
    let name = name.trim();
    let name = name
        .strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .filter(|(stem, copy)| {
            !stem.is_empty() && !copy.is_empty() && copy.bytes().all(|b| b.is_ascii_digit())
        })
        .map_or(name, |(stem, _)| stem);
    let mut prefix = String::from("row:");
    hex(&mut prefix, &Sha256::digest(name.to_lowercase().as_bytes())[..8]);
    prefix.push(':');
    Some(prefix)
}

/// A row's key: `prefix` then its parts, hashed.
pub(super) fn row_key<'a>(prefix: &str, parts: impl IntoIterator<Item = (u8, &'a str)>) -> String {
    let mut hasher = Sha256::new();
    for (what, part) in parts {
        hasher.update([what]);
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    let mut key = prefix.to_string();
    hex(&mut key, &hasher.finalize()[..16]);
    key
}

fn hex(out: &mut String, bytes: &[u8]) {
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
}

/// The plan for rows of text. `roles` says what each column is; `kind` is
/// the card kind for rows without a cloze; `known` is the library's cards
/// from this file, by key (`Library::sources` for [`row_prefix`]).
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the library's lookups use the standard hasher")]
pub fn build_text(
    text: &TextSource,
    roles: &[Role],
    kind: CardKind,
    known: &HashMap<String, SourceState>,
    choices: impl Into<Choices>,
) -> ImportPlan {
    let choices = choices.into();
    let prefix = row_prefix(&text.name);
    let mut plan = TextPlan::new(text.source, &text.name, known, &choices);
    for at in 0..body(text).len() {
        let key = plan.apart(row_of(text, prefix.as_deref(), at));
        let said = plan.said(&key.key);
        let read = |said: &Said, how: &How| read_row(text, roles, kind, at, said, how);
        // Kept by no key of its own, it is settled as the others are.
        let as_deck = plan.as_deck(&key, |said| {
            settled(&choices, &plan.deck, "", said, |how| read(said, how)).made.ok().map(|made| made.same())
        });
        let mut row = read(&said, &How::default());
        let settled = settled(&choices, &plan.deck, &key.key, &said, |how| read(&said, how));
        if let Ok(Made { new, .. }) = &settled.made {
            // A column of tags given to a side holds none now.
            row.tags.retain(|t| new.tags.contains(t) || said.tags.leaves_out(t));
        }
        plan.card(at, row, settled, as_deck, key, &said);
    }
    plan.finish()
}

/// The card the row `at`, kept by `key` in the table, makes with these
/// choices.
///
/// # Errors
/// Why it can't be made into a card.
pub fn preview_text(
    text: &TextSource,
    roles: &[Role],
    kind: CardKind,
    choices: &Choices,
    at: usize,
    key: &str,
) -> Result<Preview, SkipWhy> {
    if at >= body(text).len() {
        return Err(SkipWhy::NoCards);
    }
    let deck = deck_named(text.source, &text.name);
    let said = said_of(choices, &deck, key);
    let read = |how: &How| read_row(text, roles, kind, at, &said, how);
    let Settled { made, check, fill } = settled(choices, &deck, key, &said, read);
    let mut lacks = check.filter(|c| c.stands != Stands::Kept).map(|c| c.why);
    let (new, inline) = match (made, lacks) {
        (Err(_), Some(_)) => {
            let how = How { fill, ..How::default() };
            // One left out may have all it needs by now.
            lacks = read(&how).card(&said).err();
            let row = read(&how);
            let inline = row.inline.clone();
            (row.bare(&said), inline)
        }
        (made, _) => made.map(|made| (made.new, made.inline))?,
    };
    Ok(Preview { new, lacks, images: Vec::new(), inline })
}

/// A card made, with the images written into it.
struct Made {
    new: NewCard,
    inline: Vec<Vec<u8>>,
    /// What converting the cells it shows changed.
    changes: Changes,
}

impl Made {
    fn same(&self) -> Same {
        same(&self.new, hashed(&self.inline))
    }
}

/// The card the row kept by `key` makes as settled.
fn settled(
    choices: &Choices,
    path: &[String],
    key: &str,
    said: &Said,
    read: impl Fn(&How) -> Read,
) -> Settled<Made> {
    let make = |how: &How| {
        let mut row = read(how);
        let (inline, changes) = (std::mem::take(&mut row.inline), std::mem::take(&mut row.changes));
        row.card(said).map(|new| Made { new, inline, changes })
    };
    if !choices.asks {
        return Settled::plain(make(&How::default()));
    }
    // A row's key is what it reads: changed, it's another row.
    Asking::new(choices, key, path, String::new(), String::new).settle(make)
}

/// The rows below the header.
fn body(text: &TextSource) -> &[Vec<String>] {
    &text.rows[usize::from(text.header).min(text.rows.len())..]
}

/// A row's key for its choices, and whether the library can keep it: from
/// the row's own cells, whatever each is taken for, so a column taken
/// another way on the next import finds the same rows. Its tags, deck and
/// the like are left out: retagging a card or renaming its deck where the
/// file came from keeps the key. A pasted row goes by its place.
fn row_of(text: &TextSource, prefix: Option<&str>, at: usize) -> (String, bool) {
    let Some(prefix) = prefix else { return (format!("at:{at}"), false) };
    let header = if text.header { text.rows.first() } else { None };
    let about = |i: usize| header.and_then(|h| h.get(i)).is_some_and(|n| crate::text::names_about(n));
    let cells: Vec<&str> =
        body(text)[at].iter().enumerate().filter(|&(i, _)| !about(i)).map(|(_, c)| c.as_str()).collect();
    let cells = &cells[..cells.iter().rposition(|c| !c.is_empty()).map_or(0, |last| last + 1)];
    (row_key(prefix, cells.iter().map(|c| (0, *c))), true)
}

fn read_row(text: &TextSource, roles: &[Role], kind: CardKind, at: usize, said: &Said, how: &How) -> Read {
    let header = if text.header { text.rows.first() } else { None };
    let mut sides: [Vec<String>; 3] = Default::default();
    let read_as = said.text.unwrap_or(TextAs::Plain);
    let mut read = Read { text: Some(read_as), ..Read::default() };
    // A column given to a side the row lacks, or written over, isn't also
    // what it was.
    let given = |i: usize| {
        let fills = |with: &Option<With>| *with == Some(With::Field(i));
        if fills(&how.fill.front) {
            return Role::Front;
        }
        match roles.get(i).copied().unwrap_or(Role::Skip) {
            _ if fills(&how.fill.back) => Role::Back,
            Role::Front if how.fill.front.is_some() => Role::Skip,
            Role::Back if how.fill.back.is_some() => Role::Skip,
            role => role,
        }
    };
    // A picture card's boxes and picture are written as Kata keeps them.
    let is_picture = kind == CardKind::Picture;
    let as_text = |read: &mut Read, cell: &str| {
        if is_picture { cell.trim().to_owned() } else { read.cell(text.html, cell) }
    };
    for (i, cell) in body(text)[at].iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
        match given(i) {
            Role::Front => sides[0].push(as_text(&mut read, cell)),
            Role::Back => sides[1].push(as_text(&mut read, cell)),
            Role::Extra => {
                let name = header.and_then(|h| h.get(i)).map_or("", String::as_str);
                let markdown = as_text(&mut read, cell);
                sides[2].push(if name.is_empty() {
                    markdown
                } else {
                    format!("**{}**\n\n{markdown}", escape(name))
                });
            }
            Role::Tags => read.tags.extend(
                cell.split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|t| !t.is_empty())
                    .map(String::from),
            ),
            Role::Skip => {}
        }
    }
    for (at, side) in [Side::Front, Side::Back].into_iter().enumerate() {
        if let Some(words) = how.fill.words(side).map(str::trim).filter(|w| !w.is_empty()) {
            sides[at].push(if is_picture { words.to_owned() } else { read.cell(Some(false), words) });
        }
    }
    let [front, back, extra] = sides.map(|parts| parts.join("\n\n"));
    let kind = if !is_picture && has_cloze(&front) { CardKind::Cloze } else { kind };
    read.shape = Some(Shape { kind, front, back, extra }.answered(how));
    read
}

/// The plan for the cards found in Markdown notes.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the library's lookups use the standard hasher")]
pub fn build_notes(
    notes: &NotesSource,
    known: &HashMap<String, SourceState>,
    choices: impl Into<Choices>,
) -> ImportPlan {
    let choices = choices.into();
    let prefix = row_prefix(&notes.name);
    let mut plan = TextPlan::new(NOTES, &notes.name, known, &choices);
    for (at, note) in notes.cards.iter().enumerate() {
        let key = plan.apart(note_key(note, prefix.as_deref(), at));
        let said = plan.said(&key.key);
        let as_deck = plan.as_deck(&key, |said| Some(same(&read_note(note).card(said).ok()?, hashed(&[]))));
        let made = read_note(note).card(&said);
        let made = made.map(|new| Made { new, inline: Vec::new(), changes: Changes::default() });
        plan.card(at, read_note(note), Settled::plain(made), as_deck, key, &said);
    }
    // Paragraphs that held no card are prose, not cards left out.
    plan.finish()
}

/// What notes' cards are said to come from.
const NOTES: &str = "Markdown notes";

/// The card the notes' card `at`, kept by `key` in the table, makes with
/// these choices.
///
/// # Errors
/// Why it can't be made into a card.
pub fn preview_notes(
    notes: &NotesSource,
    choices: &Choices,
    at: usize,
    key: &str,
) -> Result<Preview, SkipWhy> {
    let note = notes.cards.get(at).ok_or(SkipWhy::NoCards)?;
    let said = said_of(choices, &deck_named(NOTES, &notes.name), key);
    let new = read_note(note).card(&said)?;
    Ok(Preview { new, lacks: None, images: Vec::new(), inline: Vec::new() })
}

fn note_kind(kind: NoteKind) -> CardKind {
    match kind {
        NoteKind::Basic => CardKind::Basic,
        NoteKind::Reversed => CardKind::Reversed,
        NoteKind::Cloze => CardKind::Cloze,
    }
}

fn note_key(note: &NoteCard, prefix: Option<&str>, at: usize) -> (String, bool) {
    let Some(prefix) = prefix else { return (format!("at:{at}"), false) };
    let parts = [(note_kind(note.kind) as u8, note.front.as_str()), (0, note.back.as_str())];
    (row_key(prefix, parts), true)
}

fn read_note(note: &NoteCard) -> Read {
    let shape = Shape {
        kind: note_kind(note.kind),
        front: note.front.clone(),
        back: note.back.clone(),
        extra: String::new(),
    };
    Read { shape: Some(shape), ..Read::default() }
}

/// The one deck text goes to: its file's name, or its source's for pasted
/// text.
fn deck_named(source: &str, name: &str) -> Vec<String> {
    vec![if name.is_empty() { source.to_string() } else { name.to_string() }]
}

fn said_of(choices: &Choices, deck: &[String], key: &str) -> Said {
    let said = choices.at(deck);
    match choices.cards.get(key) {
        Some(row) => said.then(row),
        None => said,
    }
}

/// One row, or one of the notes' cards, read.
#[derive(Default)]
struct Read {
    shape: Option<Shape>,
    tags: Vec<String>,
    inline: Vec<Vec<u8>>,
    changes: Changes,
    text: Option<TextAs>,
}

impl Read {
    /// A cell as Markdown: HTML converted, and plain text kept as written,
    /// or read as the Markdown it is.
    fn cell(&mut self, html: Option<bool>, cell: &str) -> String {
        let html = if html.unwrap_or_else(|| looks_like_html(cell)) {
            Cow::Borrowed(cell)
        } else {
            let text = cell.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            Cow::Owned(text.replace('\n', "<br>"))
        };
        let media = BTreeSet::new();
        let options = ConvertOptions { media: &media, code_field: false, language_hint: None };
        let read = if self.text == Some(TextAs::Markdown) { markdown_as_written } else { to_markdown_after };
        let (markdown, changes) = read(&html, &options, &mut self.inline);
        self.changes.add(changes);
        markdown
    }

    /// The card it makes, as `said`.
    fn card(mut self, said: &Said) -> Result<NewCard, SkipWhy> {
        let shape = self.shape.take().ok_or(SkipWhy::EmptyFront)?.asked(said.kind)?;
        if shape.back.is_empty() && !matches!(shape.kind, CardKind::Cloze | CardKind::Picture) {
            return Err(SkipWhy::EmptyBack);
        }
        Ok(self.of(shape, said))
    }

    /// The card as far as it goes, whatever it lacks.
    fn bare(mut self, said: &Said) -> NewCard {
        let none =
            Shape { kind: CardKind::Basic, front: String::new(), back: String::new(), extra: String::new() };
        let shape = self.shape.take().unwrap_or(none);
        let shape = shape.clone().asked(said.kind).unwrap_or(shape);
        self.of(shape, said)
    }

    fn of(&self, shape: Shape, said: &Said) -> NewCard {
        let mut tags = said.tags.offered(&self.tags);
        tags.retain(|t| !said.tags.leaves_out(t));
        let Shape { kind, front, back, extra } = shape;
        NewCard { kind, front, back, extra, tags }
    }
}

/// A card's front and back, lower-cased, and its written-in images, hashed:
/// the same text with another image isn't a repeat.
type Same = (String, String, u64);

fn same(new: &NewCard, inline: u64) -> Same {
    (new.front.to_lowercase(), new.back.to_lowercase(), inline)
}

/// What a row's choices, and the card made from it, are kept by.
struct RowKey {
    key: String,
    /// Whether a row above had the same but for its number.
    again: bool,
    /// Whether the library can keep it.
    kept: bool,
}

struct TextPlan<'a> {
    source: &'static str,
    /// The one deck its cards go to.
    deck: Vec<String>,
    known: &'a HashMap<String, SourceState>,
    choices: &'a Choices,
    /// What the deck is told.
    deck_said: Said,
    /// Rows found here, by where their cards are: the plan goes on there.
    here: Here,
    table: Filling,
    seen: HashSet<Same>,
    /// How many rows so far have each key.
    keys: HashMap<String, u32>,
    skips: Skips,
    content: Changes,
    cards: Vec<PlannedCard>,
}

impl<'a> TextPlan<'a> {
    fn new(
        source: &'static str,
        name: &str,
        known: &'a HashMap<String, SourceState>,
        choices: &'a Choices,
    ) -> Self {
        let deck = deck_named(source, name);
        TextPlan {
            source,
            deck_said: choices.at(&deck),
            deck,
            known,
            choices,
            here: Here::default(),
            table: Filling::default(),
            seen: HashSet::new(),
            keys: HashMap::new(),
            skips: Skips::default(),
            content: Changes::default(),
            cards: Vec::new(),
        }
    }

    /// A row's key, told apart from those before it that share it: rows
    /// that differ only in a cell the key leaves out, or not at all.
    fn apart(&mut self, (key, kept): (String, bool)) -> RowKey {
        let n = self.keys.entry(key.clone()).and_modify(|n| *n += 1).or_insert(1);
        let again = *n > 1;
        RowKey { key: if again { format!("{key}:{n}") } else { key }, again, kept }
    }

    /// What the row kept by `key` is told.
    fn said(&self, key: &str) -> Said {
        let said = self.deck_said.clone();
        match self.choices.cards.get(key) {
            Some(row) => said.then(row),
            None => said,
        }
    }

    /// The text of a row told something of its own, as it would be without:
    /// one the same as another still is, whatever is chosen for either.
    fn as_deck(&self, RowKey { key, .. }: &RowKey, make: impl FnOnce(&Said) -> Option<Same>) -> Option<Same> {
        let has_own = self.choices.cards.contains_key(key) || self.choices.settled.contains_key(key);
        if has_own { make(&self.deck_said) } else { None }
    }

    fn card(
        &mut self,
        at: usize,
        read: Read,
        settled: Settled<Made>,
        as_deck: Option<Same>,
        key: RowKey,
        said: &Said,
    ) {
        let RowKey { key, again, kept } = key;
        let given = settled.given();
        let Settled { made, check, .. } = settled;

        let Read { tags, text, shape, .. } = read;
        let file_kind = shape.map_or(CardKind::Basic, |s| s.kind);
        let text_of = as_deck.or_else(|| made.as_ref().ok().map(Made::same));
        let repeats = text_of.map_or(again, |text| !self.seen.insert(text));
        if repeats {
            return self.skips.add(SkipWhy::Repeat, 1);
        }
        let known = self.known.get(&key).filter(|_| kept);
        if let Some(state) = known {
            self.here.add(&self.deck, state);
        }
        let takes = known.is_none_or(|state| state.deleted && self.choices.restore);
        let kind = match (known.filter(|_| !takes), &made) {
            (Some(state), _) => state.kind,
            (None, Ok(made)) => made.new.kind,
            (None, Err(_)) => file_kind,
        };
        let text = if takes { text } else { text.map(|_| TextAs::Plain) };
        // A card here takes nothing from its row, so lacks nothing.
        let check = check.filter(|_| takes && self.deck_said.include);
        let included = said.include && check.is_none_or(|c| c.stands != Stands::Left);
        let why = match (known, &made) {
            _ if !included => None,
            (_, Err(why)) => Some(*why),
            (Some(state), _) if !state.deleted => Some(SkipWhy::AlreadyHere),
            (Some(_), _) if !self.choices.restore => Some(SkipWhy::DeletedHere),
            _ => None,
        };
        let state = match (known, &made) {
            (_, Err(why)) if check.is_none() => CardState::Skipped(*why),
            (Some(state), _) if state.deleted => CardState::Deleted,
            (Some(_), _) => CardState::Same,
            (None, _) => CardState::New,
        };
        let written = included && why.is_none();
        let here = known.filter(|state| !state.deleted);
        let row = Row {
            key: key.clone(),
            note: at,
            source_type: None,
            kind,
            text,
            state,
            written,
            takes,
            included,
            check,
            given,
            reads: None,
            here,
            tags: &tags,
        };
        self.table.add(&self.deck, said, row);
        if let Some(why) = why {
            return self.skips.add(why, 1);
        }
        let Some(Made { new, inline, changes }) = made.ok().filter(|_| written) else { return };
        self.content.add(changes.once_a_card());
        let card = ImportCard {
            matched: None,
            take_fields: true,
            keep_edits: false,
            deck: self.deck.clone(),
            here: Vec::new(),
            new,
            source: kept.then_some(SourceMark { id: key, version: 0 }),
            added: None,
            suspended: false,
            reviews: Vec::new(),
        };
        self.cards.push(PlannedCard {
            card,
            joins: Joins::Not,
            into: None,
            images: Vec::new(),
            missing: Vec::new(),
            inline,
        });
    }

    fn finish(self) -> ImportPlan {
        let TextPlan { source, deck, skips, mut content, mut cards, here, table, choices, .. } = self;
        let mut places = Places::new([deck.as_slice()], choices, &here);
        if let Some(place) = places.decks.get(&deck) {
            for planned in &mut cards {
                planned.into = Some(place.into);
                planned.card.deck.clone_from(&place.path);
                planned.card.here.clone_from(&place.here);
            }
        }
        let table = table.finish(&mut places);
        dedupe(&mut content.missing);
        let total = count(cards.len());
        let decks = if cards.is_empty() {
            Vec::new()
        } else {
            vec![PlannedDeck { name: deck[0].clone(), path: deck, cards: total }]
        };
        let progress = Progress { new: total, ..Progress::default() };
        let mut media = MediaPlan::default();
        media.not_kept.extend(content.missing.iter().map(|n| (n.clone(), super::Why::Missing)));
        ImportPlan {
            source: source.to_string(),
            collections: places.collections,
            table,
            decks,
            types: Vec::new(),
            content,
            progress,
            media,
            again: None,
            skipped: skips.into_vec(),
            cards,
        }
    }
}

/// A row's written-in images as one number, to tell rows apart by.
fn hashed(images: &[Vec<u8>]) -> u64 {
    let mut hasher = DefaultHasher::new();
    images.hash(&mut hasher);
    hasher.finish()
}

/// The HTML elements a card's text is written with; any other `<word` is
/// plain text.
const ELEMENTS: &str = "a abbr article audio b big blockquote br caption center cite code dd del details div dl \
     dt em figcaption figure font footer h1 h2 h3 h4 h5 h6 header hr i img ins kbd label li mark nobr ol p pre q rp \
     rt ruby s samp section small source span strike strong sub summary sup table tbody td th thead tr tt u ul var \
     video wbr";

/// Elements written with no close tag.
const VOID: [&str; 4] = ["br", "hr", "img", "wbr"];

/// The longest name in [`ELEMENTS`].
const NAME_BYTES: usize = 10;

/// The most of a tag read past its name, in bytes, so a cell of many `<`
/// is read in time linear in its length.
const TAG_BYTES: usize = 1_024;

/// A cell holding HTML: a known element's tag that is one of
/// - one written with no close tag (`<br>`, `<img src=..>`), its name in
///   lower case or all upper case;
/// - one opened (`<b>`, `<p >`, `<td nowrap>`) and closed later in the
///   cell, with space allowed before the `>` (`</b>`, `</b >`); a name in
///   one case closes in either (`<B>x</b>`), a mixed one only as written;
/// - a second paragraph, or a second list item, left open in a cell that
///   starts with a tag (`<p>one<p>two`).
///
///
/// Anki's own text export says which it is (`#html:true`), and is taken at
/// its word.
///
/// `a<b and b>c`, `Option<Header>` and `The <summary> tag` stay plain text.
fn looks_like_html(cell: &str) -> bool {
    let lower_cell = cell.to_ascii_lowercase();
    // Names with no close tag after where they were last looked for, so
    // each is looked for once.
    let mut unclosed: HashSet<String> = HashSet::new();
    // Paragraphs and list items left open, as older HTML leaves them: a
    // second of the same, in a cell that starts with a tag.
    let starts_tagged = cell.trim_start().starts_with('<');
    let (mut open_p, mut open_li) = (0, 0);
    cell.match_indices('<').any(|(i, _)| {
        let rest = &cell[i + 1..];
        let name_len = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        if name_len == 0 || name_len > NAME_BYTES {
            return false;
        }
        let name = &rest[..name_len];
        let lower = name.to_ascii_lowercase();
        if !ELEMENTS.split_ascii_whitespace().any(|e| e == lower) {
            return false;
        }
        let mut end = rest.len().min(name_len + TAG_BYTES);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        if !tag_ends(&rest[name_len..end]) {
            return false;
        }
        // A tag standing alone counts only in one case (`<br>`, `<BR>`), so
        // `Vec<Img>` stays text.
        let one_case = name == lower || name == name.to_ascii_uppercase();
        if VOID.contains(&lower.as_str()) {
            return one_case;
        }
        if one_case && starts_tagged {
            let count = match lower.as_str() {
                "p" => &mut open_p,
                "li" => &mut open_li,
                _ => &mut 0,
            };
            *count += 1;
            if *count >= 2 {
                return true;
            }
        }
        // A name in one case closes in any case (`<B>x</b>`); a mixed one
        // only as written (`<Div>a</Div>`), so `<Div> ... </div>` in prose
        // stays text.
        let key = if one_case { lower.clone() } else { format!("={name}") };
        if unclosed.contains(&key) {
            return false;
        }
        let after = i + 1 + name_len;
        let closed =
            if one_case { closes(&lower_cell[after..], &lower) } else { closes(&cell[after..], name) };
        if !closed {
            unclosed.insert(key);
        }
        closed
    })
}

/// Whether `after` holds a close tag for `name`, spelled as given: `</name>`,
/// with white space allowed before the `>`.
fn closes(after: &str, name: &str) -> bool {
    let open = format!("</{name}");
    after.match_indices(&open).any(|(at, _)| after[at + open.len()..].trim_start().starts_with('>'))
}

/// Whether what follows an element's name ends its opening tag: any
/// attributes (`name`, `name=value`, `name="value"`), each after white
/// space, then `>` or `/>`.
fn tag_ends(mut after: &str) -> bool {
    loop {
        if after.starts_with('>') || after.starts_with("/>") {
            return true;
        }
        let spaced = after.trim_start();
        if spaced.len() == after.len() {
            return false;
        }
        if spaced.starts_with('>') || spaced.starts_with("/>") {
            return true;
        }
        let name = spaced
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')))
            .unwrap_or(spaced.len());
        if name == 0 {
            return false;
        }
        let rest = &spaced[name..];
        after = match rest.trim_start().strip_prefix('=').map(str::trim_start) {
            None => rest,
            Some(value) => {
                if let Some(quote @ ('"' | '\'')) = value.chars().next() {
                    let Some(end) = value[1..].find(quote) else { return false };
                    &value[end + 2..]
                } else {
                    let end = value
                        .find(|c: char| c.is_whitespace() || matches!(c, '>' | '<'))
                        .unwrap_or(value.len());
                    if end == 0 {
                        return false;
                    }
                    &value[end..]
                }
            }
        };
    }
}

/// Whether the front holds a `{{c1::..}}` cloze.
fn has_cloze(front: &str) -> bool {
    front.match_indices("{{c").any(|(i, _)| {
        let rest = &front[i + 3..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        digits > 0 && rest[digits..].starts_with("::")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_of_many_angle_brackets_is_read_quickly() {
        // 200 KB: reading 1,024 characters on from every `<` took seconds.
        let cell = "<&".repeat(100 * 1024);
        let started = std::time::Instant::now();
        assert!(!looks_like_html(&cell));
        assert!(started.elapsed() < std::time::Duration::from_millis(500), "{:?}", started.elapsed());
    }
}
