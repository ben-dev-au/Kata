// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards written inside Markdown notes, as Obsidian's flashcard plugins
//! write them:
//!
//! - `Question::Answer` on one line, and `Term:::Meaning` for both ways;
//! - a paragraph, a line holding `?` (`??` for both ways), then the answer;
//! - a paragraph with `==highlighted==` text, which becomes a cloze.
//!
//! Headings are passed over; other paragraphs are counted, not imported.

/// A card found in the notes, its sides still Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteCard {
    pub front: String,
    pub back: String,
    pub kind: NoteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    Basic,
    Reversed,
    Cloze,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesSource {
    /// The file's name without its extension.
    pub name: String,
    pub cards: Vec<NoteCard>,
    /// Paragraphs that held no card.
    pub skipped: u32,
}

fn heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with([' ', '\t'])
}

/// The cards in `markdown`, from a file named `name`.
#[must_use]
pub fn read(markdown: &str, name: &str) -> NotesSource {
    let text = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let mut cards = Vec::new();
    let mut skipped: u32 = 0;
    for block in paragraphs(&text) {
        let lines: Vec<&str> = block.split('\n').collect();
        if lines.len() == 1 && heading(lines[0]) {
            continue;
        }
        if let Some(at) = lines.iter().position(|l| matches!(l.trim(), "?" | "??")).filter(|at| *at > 0) {
            cards.push(NoteCard {
                front: lines[..at].join("\n"),
                back: lines[at + 1..].join("\n"),
                kind: if lines[at].trim() == "??" { NoteKind::Reversed } else { NoteKind::Basic },
            });
            continue;
        }
        let mut any = false;
        for line in &lines {
            if let Some(card) = inline(line) {
                cards.push(card);
                any = true;
            }
        }
        if any {
            continue;
        }
        if let Some(front) = highlights_to_cloze(block) {
            cards.push(NoteCard { front, back: String::new(), kind: NoteKind::Cloze });
            continue;
        }
        if !block.trim().is_empty() && !heading(block.trim()) {
            skipped += 1;
        }
    }
    NotesSource { name: crate::text::stem(name), cards, skipped }
}

/// Blocks separated by one or more blank lines.
fn paragraphs(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\n\n") {
        out.push(&rest[..at]);
        rest = rest[at..].trim_start_matches('\n');
    }
    out.push(rest);
    out
}

/// `Front:::Back` (both ways) or `Front::Back` on one line.
fn inline(line: &str) -> Option<NoteCard> {
    let (at, len, kind) = if let Some(at) = line.find(":::").filter(|at| *at > 0) {
        (at, 3, NoteKind::Reversed)
    } else {
        (line.find("::").filter(|at| *at > 0)?, 2, NoteKind::Basic)
    };
    let (front, back) = (line[..at].trim(), line[at + len..].trim());
    (!front.is_empty() && !back.is_empty()).then(|| NoteCard {
        front: front.to_string(),
        back: back.to_string(),
        kind,
    })
}

/// The block with each `==text==` as a numbered cloze, if it has any.
fn highlights_to_cloze(block: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = block;
    let mut n = 0;
    while let Some(at) = rest.find("==") {
        let inner = &rest[at + 2..];
        match inner.find("==") {
            Some(end) if end > 0 && !inner[..end].contains('=') => {
                n += 1;
                out.push_str(&rest[..at]);
                out.push_str("{{c");
                out.push_str(&n.to_string());
                out.push_str("::");
                out.push_str(&inner[..end]);
                out.push_str("}}");
                rest = &inner[end + 2..];
            }
            _ => {
                out.push_str(&rest[..at + 2]);
                rest = inner;
            }
        }
    }
    out.push_str(rest);
    (n > 0).then_some(out)
}
