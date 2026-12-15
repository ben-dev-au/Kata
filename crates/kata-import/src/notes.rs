// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards written inside Markdown notes, as Obsidian's flashcard plugins
//! write them:
//!
//! - `Question::Answer` on one line, and `Term:::Meaning` for both ways;
//! - a paragraph, a line holding `?` (`??` for both ways), then the answer;
//! - a paragraph with `==highlighted==` text, which becomes a cloze.
//!
//! Headings, and paragraphs with no card in them, are passed over.
//! Fenced code is part of its paragraph but never holds a card's marker.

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
    /// The cards found, an empty side included, for the plan to list.
    pub cards: Vec<NoteCard>,
    /// Paragraphs that held no card.
    pub skipped: u32,
}

fn heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with([' ', '\t'])
}

/// One line of a paragraph, and whether it sits in fenced code.
#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    code: bool,
}

fn join(lines: &[Line<'_>]) -> String {
    lines.iter().map(|l| l.text).collect::<Vec<_>>().join("\n")
}

/// The cards in `markdown`, from a file named `name`.
#[must_use]
pub fn read(markdown: &str, name: &str) -> NotesSource {
    let text = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let mut cards = Vec::new();
    let mut skipped: u32 = 0;
    for block in paragraphs(&text) {
        let asks = block.iter().position(|l| !l.code && matches!(l.text.trim(), "?" | "??"));
        if let Some(at) = asks {
            let (front, back) = (join(&block[..at]), join(&block[at + 1..]));
            // A side may be empty, for the plan to list; a lone `?` is no card.
            if !front.is_empty() || !back.is_empty() {
                let kind = if block[at].text.trim() == "??" { NoteKind::Reversed } else { NoteKind::Basic };
                cards.push(NoteCard { front, back, kind });
                continue;
            }
        }
        let found: Vec<NoteCard> = block.iter().filter(|l| !l.code).filter_map(|l| inline(l.text)).collect();
        // A line with an empty side is listed, but only a whole card makes
        // the paragraph a set of card lines rather than a cloze.
        let whole = found.iter().any(|c| !c.front.is_empty() && !c.back.is_empty());
        let listed = !found.is_empty();
        cards.extend(found);
        if whole {
            continue;
        }
        if let Some(front) = highlights_to_cloze(&block) {
            cards.push(NoteCard { front, back: String::new(), kind: NoteKind::Cloze });
            continue;
        }
        if !listed {
            skipped += 1;
        }
    }
    NotesSource { name: crate::text::stem(name), cards, skipped }
}

/// A fence's character and length, if `line` opens or closes one. A
/// backtick fence's info string holds no backtick: "```x```" is code inline.
fn fence(line: &str) -> Option<(u8, usize)> {
    let line = line.trim_start();
    let mark = *line.as_bytes().first().filter(|b| matches!(b, b'`' | b'~'))?;
    let len = line.bytes().take_while(|b| *b == mark).count();
    (len >= 3 && !(mark == b'`' && line[len..].contains('`'))).then_some((mark, len))
}

/// Paragraphs: lines between blank lines and headings. Fenced code stays
/// whole in the paragraph it starts in, blank lines and all; a fence
/// closes at a line of its own character, at least as long, and nothing else.
fn paragraphs(text: &str) -> Vec<Vec<Line<'_>>> {
    let mut out = Vec::new();
    let mut block = Vec::new();
    let mut open: Option<(u8, usize)> = None;
    for text in text.split('\n') {
        if let Some((mark, len)) = open {
            let closes = fence(text).is_some_and(|(m, n)| m == mark && n >= len && n == text.trim().len());
            if closes {
                open = None;
            }
            block.push(Line { text, code: true });
        } else if let Some(opens) = fence(text) {
            open = Some(opens);
            block.push(Line { text, code: true });
        } else if text.trim().is_empty() || heading(text) {
            if !block.is_empty() {
                out.push(std::mem::take(&mut block));
            }
        } else {
            block.push(Line { text, code: false });
        }
    }
    if !block.is_empty() {
        out.push(block);
    }
    out
}

/// `Front:::Back` (both ways) or `Front::Back` on one line, split at its
/// first separator; a side may be empty, for the plan to list.
fn inline(line: &str) -> Option<NoteCard> {
    let at = separator(line)?;
    let (len, kind) =
        if line[at..].starts_with(":::") { (3, NoteKind::Reversed) } else { (2, NoteKind::Basic) };
    let (front, back) = (line[..at].trim(), line[at + len..].trim());
    (!front.is_empty() || !back.is_empty()).then(|| NoteCard {
        front: front.to_string(),
        back: back.to_string(),
        kind,
    })
}

/// Where the first `::` outside inline code and highlights starts.
fn separator(line: &str) -> Option<usize> {
    let (runs, closers) = backtick_runs(line);
    let mut at = 0;
    while let Some(i) = line[at..].find(['`', '=', ':']).map(|i| at + i) {
        let rest = &line[i..];
        if rest.starts_with("::") {
            return Some(i);
        }
        at = if rest.starts_with('`') {
            // A code span closes at the next run of as many backticks.
            match runs.binary_search_by_key(&i, |r| r.0) {
                Ok(k) => closers[k].map_or(i + runs[k].1, |c| runs[c].0 + runs[c].1),
                Err(_) => i + 1,
            }
        } else if let Some(inner) = rest.strip_prefix("==") {
            highlight(inner).map_or(i + 2, |end| i + 2 + end + 2)
        } else {
            i + 1
        };
    }
    None
}

/// Each run of backticks on `line` (where it starts, how long it is), and
/// for each the next run as long, which closes a code span it opens; found
/// in one pass, so a line of runs that never close reads in linear time.
fn backtick_runs(line: &str) -> (Vec<(usize, usize)>, Vec<Option<usize>>) {
    let bytes = line.as_bytes();
    let mut runs = Vec::new();
    let mut at = 0;
    while let Some(i) = line[at..].find('`').map(|i| at + i) {
        let len = bytes[i..].iter().take_while(|b| **b == b'`').count();
        runs.push((i, len));
        at = i + len;
    }
    let mut next_of_length = std::collections::HashMap::new();
    let mut closers = vec![None; runs.len()];
    for (k, &(_, len)) in runs.iter().enumerate().rev() {
        closers[k] = next_of_length.insert(len, k);
    }
    (runs, closers)
}

/// The length of a highlight's text, given what follows its opening `==`:
/// text up to the next `==`, not empty, and neither starting nor ending
/// with `=` or a space (`1 + 1 == 2` is no highlight).
fn highlight(inner: &str) -> Option<usize> {
    let end = inner.find("==")?;
    let text = &inner[..end];
    let edge = |c: char| c == '=' || c.is_whitespace();
    (end > 0 && !text.starts_with(edge) && !text.ends_with(edge)).then_some(end)
}

/// The block with each `==text==` outside fenced code as a numbered cloze,
/// if it has any.
fn highlights_to_cloze(block: &[Line<'_>]) -> Option<String> {
    let mut out = String::new();
    let mut n = 0;
    let mut at = 0;
    while at < block.len() {
        if at > 0 {
            out.push('\n');
        }
        if block[at].code {
            out.push_str(block[at].text);
            at += 1;
            continue;
        }
        let end = block[at..].iter().position(|l| l.code).map_or(block.len(), |i| at + i);
        clozes(&join(&block[at..end]), &mut n, &mut out);
        at = end;
    }
    (n > 0).then_some(out)
}

/// `text` onto `out` with each highlight a cloze, numbered on from `n`.
fn clozes(text: &str, n: &mut u32, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find("==") {
        let inner = &rest[at + 2..];
        if let Some(end) = highlight(inner) {
            *n += 1;
            out.push_str(&rest[..at]);
            out.push_str("{{c");
            out.push_str(&n.to_string());
            out.push_str("::");
            out.push_str(&inner[..end]);
            // A cloze's last `::` starts its hint: an empty one keeps each
            // `::` in the highlight part of the answer.
            if inner[..end].contains("::") {
                out.push_str("::");
            }
            out.push_str("}}");
            rest = &inner[end + 2..];
        } else {
            out.push_str(&rest[..at + 2]);
            rest = inner;
        }
    }
    out.push_str(rest);
}
