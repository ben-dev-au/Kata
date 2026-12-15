// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan for text: rows of a pasted list, a text file or a spreadsheet,
//! or the cards found in Markdown notes. Text has no ids, so each row's
//! card is marked with a key made from its file's name and the row's own
//! cells; a row whose key a card here holds is skipped, however that card
//! reads now (edited, or its long back or images stored apart).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use kata_core::event::SourceMark;
use kata_core::ids::CollectionId;
use kata_core::model::{CardKind, NewCard};
use kata_core::prompts::prompt_keys;
use kata_core::store::{ImportCard, ImportCollection, SourceState};
use sha2::{Digest, Sha256};

use super::{
    Example, ImportPlan, MediaPlan, PlannedCard, PlannedDeck, Progress, SkipWhy, Skips, dedupe, example,
    examples_of,
};
use crate::convert::escape::escape;
use crate::convert::{Changes, ConvertOptions, to_markdown_after};
use crate::notes::{NoteKind, NotesSource};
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
fn row_key<'a>(prefix: &str, parts: impl IntoIterator<Item = (u8, &'a str)>) -> String {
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
) -> ImportPlan {
    let header = if text.header { text.rows.first() } else { None };
    let body = &text.rows[usize::from(text.header).min(text.rows.len())..];
    let prefix = row_prefix(&text.name);
    let mut plan = TextPlan::new(text.source, &text.name, text.html, known);
    for row in body {
        let mut row_card = Row::default();
        for (i, cell) in row.iter().enumerate() {
            if cell.is_empty() {
                continue;
            }
            match roles.get(i).copied().unwrap_or(Role::Skip) {
                Role::Front => row_card.front.push(plan.cell(cell, &mut row_card.inline)),
                Role::Back => row_card.back.push(plan.cell(cell, &mut row_card.inline)),
                Role::Extra => {
                    let name = header.and_then(|h| h.get(i)).map_or("", String::as_str);
                    let markdown = plan.cell(cell, &mut row_card.inline);
                    row_card.extra.push(if name.is_empty() {
                        markdown
                    } else {
                        format!("**{}**\n\n{markdown}", escape(name))
                    });
                }
                Role::Tags => row_card.tags.extend(
                    cell.split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|t| !t.is_empty())
                        .map(String::from),
                ),
                Role::Skip => {}
            }
        }
        let front = row_card.front.join("\n\n");
        let row_kind = if has_cloze(&front) { CardKind::Cloze } else { kind };
        let new = NewCard {
            kind: row_kind,
            front,
            back: row_card.back.join("\n\n"),
            extra: row_card.extra.join("\n\n"),
            tags: row_card.tags,
        };
        // The row's own cells, whatever each is taken for, so a column
        // taken another way on the next import finds the same rows.
        // Its tags, deck and the like are left out: retagging a card or
        // renaming its deck where the file came from keeps the key. A
        // column so named but taken for a side is the card's own text.
        let side = |i: usize| matches!(roles.get(i), Some(Role::Front | Role::Back | Role::Extra));
        let about =
            |i: usize| !side(i) && header.and_then(|h| h.get(i)).is_some_and(|n| crate::text::names_about(n));
        let cells: Vec<&str> =
            row.iter().enumerate().filter(|&(i, _)| !about(i)).map(|(_, c)| c.as_str()).collect();
        let cells = &cells[..cells.iter().rposition(|c| !c.is_empty()).map_or(0, |last| last + 1)];
        let key = prefix.as_deref().map(|p| row_key(p, cells.iter().map(|c| (0, *c))));
        plan.card(new, row_card.inline, key);
    }
    plan.finish()
}

/// The plan for the cards found in Markdown notes.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the library's lookups use the standard hasher")]
pub fn build_notes(notes: &NotesSource, known: &HashMap<String, SourceState>) -> ImportPlan {
    let prefix = row_prefix(&notes.name);
    let mut plan = TextPlan::new("Markdown notes", &notes.name, None, known);
    for c in &notes.cards {
        let kind = match c.kind {
            NoteKind::Basic => CardKind::Basic,
            NoteKind::Reversed => CardKind::Reversed,
            NoteKind::Cloze => CardKind::Cloze,
        };
        let key =
            prefix.as_deref().map(|p| row_key(p, [(kind as u8, c.front.as_str()), (0, c.back.as_str())]));
        let new = NewCard {
            kind,
            front: c.front.clone(),
            back: c.back.clone(),
            extra: String::new(),
            tags: Vec::new(),
        };
        plan.card(new, Vec::new(), key);
    }
    // Paragraphs that held no card are prose, not cards left out.
    plan.finish()
}

/// One row's cells, gathered by role.
#[derive(Default)]
struct Row {
    front: Vec<String>,
    back: Vec<String>,
    extra: Vec<String>,
    tags: Vec<String>,
    inline: Vec<Vec<u8>>,
}

struct TextPlan<'a> {
    source: &'static str,
    name: String,
    /// Every cell HTML, none, or (`None`) each judged by what it holds.
    html: Option<bool>,
    known: &'a HashMap<String, SourceState>,
    /// Rows found here, by the collection holding their card: the plan
    /// goes on in the one holding most.
    here: BTreeMap<CollectionId, u32>,
    /// Each card's front and back, lower-cased, and its written-in images,
    /// hashed: the same text with another image isn't a repeat.
    seen: HashSet<(String, String, u64)>,
    skips: Skips,
    content: Changes,
    /// The changes of the cell being read, until its card is planned.
    pending: Changes,
    examples: BTreeMap<Example, Vec<usize>>,
    cards: Vec<PlannedCard>,
    no_media: BTreeSet<String>,
}

impl<'a> TextPlan<'a> {
    fn new(
        source: &'static str,
        name: &str,
        html: Option<bool>,
        known: &'a HashMap<String, SourceState>,
    ) -> Self {
        TextPlan {
            source,
            name: if name.is_empty() { source.to_string() } else { name.to_string() },
            html,
            known,
            here: BTreeMap::new(),
            seen: HashSet::new(),
            skips: Skips::default(),
            content: Changes::default(),
            pending: Changes::default(),
            examples: BTreeMap::new(),
            cards: Vec::new(),
            no_media: BTreeSet::new(),
        }
    }

    /// A cell as Markdown: HTML converted, plain text kept as written.
    fn cell(&mut self, cell: &str, inline: &mut Vec<Vec<u8>>) -> String {
        let html = if self.html.unwrap_or_else(|| looks_like_html(cell)) {
            cell.to_string()
        } else {
            cell.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>")
        };
        let options = ConvertOptions { media: &self.no_media, code_field: false, language_hint: None };
        let (markdown, changes) = to_markdown_after(&html, &options, inline);
        self.pending.add(changes);
        markdown
    }

    fn card(&mut self, new: NewCard, inline: Vec<Vec<u8>>, key: Option<String>) {
        let changes = std::mem::take(&mut self.pending);
        let sides = (new.front.clone(), new.back.clone());
        let why = if new.front.is_empty() {
            Some(SkipWhy::EmptyFront)
        } else if new.back.is_empty() && new.kind != CardKind::Cloze {
            Some(SkipWhy::EmptyBack)
        } else if new.kind == CardKind::Cloze && prompt_keys(new.kind, &new.front).is_empty() {
            Some(SkipWhy::NoCloze)
        } else if !self.seen.insert((sides.0.to_lowercase(), sides.1.to_lowercase(), hashed(&inline))) {
            Some(SkipWhy::Repeat)
        } else if let Some(state) = key.as_ref().and_then(|k| self.known.get(k)) {
            if state.deleted {
                Some(SkipWhy::DeletedHere)
            } else {
                if let Some(c) = state.collection {
                    *self.here.entry(c).or_insert(0) += 1;
                }
                Some(SkipWhy::AlreadyHere)
            }
        } else {
            None
        };
        if let Some(why) = why {
            return self.skips.add(why, 1);
        }
        let at = self.cards.len();
        for kind in examples_of(&changes) {
            example(&mut self.examples, kind, at);
        }
        self.content.add(changes);
        let card = ImportCard {
            matched: None,
            take_fields: true,
            keep_edits: false,
            deck: vec![self.name.clone()],
            new,
            source: key.map(|id| SourceMark { id, version: 0 }),
            added: None,
            suspended: false,
            reviews: Vec::new(),
        };
        self.cards.push(PlannedCard { card, images: Vec::new(), inline });
    }

    fn finish(self) -> ImportPlan {
        let TextPlan { source, name, skips, mut content, examples, cards, here, .. } = self;
        let collection = here
            .iter()
            .max_by_key(|(id, n)| (**n, std::cmp::Reverse(**id)))
            .map_or_else(|| ImportCollection::New(name.clone()), |(id, _)| ImportCollection::Existing(*id));
        dedupe(&mut content.missing);
        let total = u32::try_from(cards.len()).unwrap_or(u32::MAX);
        let decks = if cards.is_empty() {
            Vec::new()
        } else {
            vec![PlannedDeck { path: vec![name.clone()], name: name.clone(), cards: total, due: 0 }]
        };
        let progress = Progress { new: total, ..Progress::default() };
        let mut media = MediaPlan::default();
        media.not_kept.extend(content.missing.iter().map(|n| (n.clone(), super::Why::Missing)));
        ImportPlan {
            source: source.to_string(),
            collection,
            decks,
            types: Vec::new(),
            content,
            examples,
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
