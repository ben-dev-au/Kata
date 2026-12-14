// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan for text: rows of a pasted list, a text file or a spreadsheet,
//! or the cards found in Markdown notes. Text has no ids, so it never
//! matches cards already here; rows a deck already holds are skipped.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use kata_core::model::{CardKind, NewCard};
use kata_core::store::{ImportCard, ImportCollection};

use super::{
    Example, ImportPlan, MediaPlan, PlannedCard, PlannedDeck, Progress, SkipWhy, Skips, dedupe, example,
    examples_of,
};
use crate::convert::escape::escape;
use crate::convert::{Changes, ConvertOptions, to_markdown_after};
use crate::notes::{NoteKind, NotesSource};
use crate::text::{Role, TextSource};

/// The plan for rows of text. `roles` says what each column is; `kind` is
/// the card kind for rows without a cloze; `skip_known` holds the fronts
/// and backs already in the target deck.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
pub fn build_text(
    text: &TextSource,
    roles: &[Role],
    kind: CardKind,
    skip_known: &HashSet<(String, String)>,
) -> ImportPlan {
    let header = if text.header { text.rows.first() } else { None };
    let body = &text.rows[usize::from(text.header).min(text.rows.len())..];
    let mut plan = TextPlan::new(text.source, &text.name, skip_known);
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
        plan.card(new, row_card.inline);
    }
    plan.finish()
}

/// The plan for the cards found in Markdown notes.
#[must_use]
#[allow(clippy::implicit_hasher, reason = "the app's lookups use the standard hasher")]
pub fn build_notes(notes: &NotesSource, skip_known: &HashSet<(String, String)>) -> ImportPlan {
    let mut plan = TextPlan::new("Markdown notes", &notes.name, skip_known);
    for c in &notes.cards {
        let kind = match c.kind {
            NoteKind::Basic => CardKind::Basic,
            NoteKind::Reversed => CardKind::Reversed,
            NoteKind::Cloze => CardKind::Cloze,
        };
        let new = NewCard {
            kind,
            front: c.front.clone(),
            back: c.back.clone(),
            extra: String::new(),
            tags: Vec::new(),
        };
        plan.card(new, Vec::new());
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
    skip_known: &'a HashSet<(String, String)>,
    seen: HashSet<(String, String)>,
    skips: Skips,
    content: Changes,
    /// The changes of the cell being read, until its card is planned.
    pending: Changes,
    examples: BTreeMap<Example, Vec<usize>>,
    cards: Vec<PlannedCard>,
    no_media: BTreeSet<String>,
}

impl<'a> TextPlan<'a> {
    fn new(source: &'static str, name: &str, skip_known: &'a HashSet<(String, String)>) -> Self {
        TextPlan {
            source,
            name: if name.is_empty() { source.to_string() } else { name.to_string() },
            skip_known,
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
        let html = if looks_like_html(cell) {
            cell.to_string()
        } else {
            cell.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>")
        };
        let options = ConvertOptions { media: &self.no_media, code_field: false, language_hint: None };
        let (markdown, changes) = to_markdown_after(&html, &options, inline);
        self.pending.add(changes);
        markdown
    }

    fn card(&mut self, new: NewCard, inline: Vec<Vec<u8>>) {
        let changes = std::mem::take(&mut self.pending);
        let key = (new.front.clone(), new.back.clone());
        let why = if new.front.is_empty() {
            Some(SkipWhy::EmptyFront)
        } else if new.back.is_empty() && new.kind != CardKind::Cloze {
            Some(SkipWhy::EmptyBack)
        } else if !self.seen.insert((key.0.to_lowercase(), key.1.to_lowercase())) {
            Some(SkipWhy::Repeat)
        } else if self.skip_known.contains(&key) {
            Some(SkipWhy::AlreadyHere)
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
            deck: vec![self.name.clone()],
            new,
            source: None,
            added: None,
            suspended: false,
            reviews: Vec::new(),
        };
        self.cards.push(PlannedCard { card, images: Vec::new(), inline });
    }

    fn finish(self) -> ImportPlan {
        let TextPlan { source, name, skips, mut content, examples, cards, .. } = self;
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
            collection: ImportCollection::New(name),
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

/// A cell holding an HTML tag (an opening or closing one, by letter).
fn looks_like_html(cell: &str) -> bool {
    cell.match_indices('<').any(|(i, _)| {
        let rest = &cell[i + 1..];
        rest.strip_prefix('/').unwrap_or(rest).starts_with(|c: char| c.is_ascii_alphabetic())
    })
}

/// Whether the front holds a `{{c1::..}}` cloze.
fn has_cloze(front: &str) -> bool {
    front.match_indices("{{c").any(|(i, _)| {
        let rest = &front[i + 3..];
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        digits > 0 && rest[digits..].starts_with("::")
    })
}
