// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field that holds Markdown, typed into an editor that saves HTML: its
//! lines are `<br>`s and `<div>`s, its indents `&nbsp;`s and its `<` an
//! entity. The Markdown comes out as it was typed. What the editor's own
//! buttons added (bold, lists, pictures) becomes Markdown too, except in
//! code, where only the text is kept.
//!
//! The field is walked once, with a mark standing in for whatever is
//! written one way in code and another outside it, and a second pass over
//! the lines, which knows which parts are code, writes each mark out.

use std::collections::HashMap;

use super::dom::Id;
use super::escape::{entity_like, trim};
use super::maths::{AS_WRITTEN, OPEN};
use super::walk::{MAX_DEPTH, Walker, is_block, is_dropped};
use super::{closes_fence, opens_fence};

/// A `<` typed as text: outside code it must not open a tag.
const LESS: char = '\u{fdd4}';
/// A `&` typed as text: outside code it must not open an entity.
const AND: char = '\u{fdd5}';
/// A marker from the editor's buttons, left out in code: which one follows,
/// as a digit.
const MARK: char = '\u{fdd6}';

const MARKS: [&str; 7] = ["**", "*", "~~", "<sub>", "</sub>", "<sup>", "</sup>"];

/// The Markdown the field below `body` holds.
pub(super) fn written(walker: &mut Walker<'_>, body: Id) -> String {
    let mut lines = Lines::default();
    walk(walker, body, &mut lines, 0);
    finish(&lines.out)
}

#[derive(Default)]
struct Lines {
    out: String,
    /// A block ended here: what comes next starts a line.
    ended: bool,
    /// The last thing written was a `<br>`, so the source's own line break
    /// after it is the same one.
    broke: bool,
}

impl Lines {
    /// Starts a line, unless one is starting already.
    fn line(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.ended = false;
    }

    /// Starts a line with a blank one before it.
    fn apart(&mut self) {
        self.line();
        if !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.ended {
            self.line();
        }
        self.out.push_str(text);
        self.broke = false;
    }

    /// Text as it was typed.
    fn text(&mut self, text: &str) {
        let text = if self.broke { text.strip_prefix('\n').unwrap_or(text) } else { text };
        // The source's own spacing between blocks isn't a line.
        if self.ended && trim(text).is_empty() {
            return;
        }
        let typed: String = text
            .chars()
            .map(|c| match c {
                '\u{a0}' => ' ',
                '<' => LESS,
                '&' => AND,
                c => c,
            })
            .collect();
        self.push(&typed);
    }

    /// A block of its own, already Markdown.
    fn block(&mut self, markdown: &str) {
        let markdown = trim(markdown);
        if markdown.is_empty() {
            return;
        }
        self.apart();
        self.push(markdown);
        self.push("\n\n");
    }
}

fn walk(w: &mut Walker<'_>, el: Id, lines: &mut Lines, depth: usize) {
    if depth >= MAX_DEPTH {
        return lines.text(&w.dom.text_content(el, true));
    }
    for n in w.dom.children(el).to_vec() {
        if let Some(text) = w.dom.text(n) {
            lines.text(text);
            continue;
        }
        let Some(any) = w.dom.any_tag(n) else { continue };
        if is_dropped(any) {
            w.changes.removed += 1;
            continue;
        }
        let tag = w.dom.tag(n);
        match tag {
            Some("br") => {
                lines.push("\n");
                lines.broke = true;
            }
            Some("img") => {
                if let Some(image) = w.image(n) {
                    lines.push(&image);
                }
            }
            // A `<pre>` round Markdown's own fence only keeps its lines.
            Some("pre") if w.dom.text_content(n, true).contains("```") => {
                lines.line();
                walk(w, n, lines, depth + 1);
                lines.ended = true;
            }
            Some("pre" | "table") => {
                let block = w.blocks(&[n]);
                lines.block(&block);
            }
            Some("ul" | "ol") => {
                let list = list(w, n, depth + 1);
                lines.block(&list);
            }
            Some("hr") => lines.block("---"),
            Some("blockquote") => {
                let inner = inside(w, n, depth + 1);
                let quoted: Vec<String> = trim(&inner).split('\n').map(|l| format!("> {l}")).collect();
                lines.block(&quoted.join("\n"));
            }
            Some(h @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6")) => {
                let level = usize::from(h.as_bytes()[1] - b'0');
                let inner = inside(w, n, depth + 1);
                lines.block(&format!("{} {}", "#".repeat(level), trim(&inner).replace('\n', " ")));
            }
            Some("p") => {
                lines.apart();
                walk(w, n, lines, depth + 1);
                lines.apart();
            }
            Some(t) if is_block(t) => {
                lines.line();
                walk(w, n, lines, depth + 1);
                lines.ended = true;
            }
            Some("a") if w.web_link(n).is_some() => {
                let href = w.web_link(n).unwrap_or_default();
                let inner = inside(w, n, depth + 1);
                // An address the editor linked by itself is the address typed.
                if trim(&w.dom.text_content(n, false)) == href || trim(&inner).is_empty() {
                    lines.push(href);
                } else {
                    w.changes.links += 1;
                    lines.push(&format!("[{inner}]({href})"));
                }
            }
            Some("code" | "kbd" | "tt") => {
                let span = w.code_span(n);
                lines.push(&span);
            }
            Some("b" | "strong") => marked(w, n, lines, depth, (0, 0)),
            Some("i" | "em") => marked(w, n, lines, depth, (1, 1)),
            Some("s" | "strike" | "del") => marked(w, n, lines, depth, (2, 2)),
            Some("sub") => marked(w, n, lines, depth, (3, 4)),
            Some("sup") => marked(w, n, lines, depth, (5, 6)),
            _ => walk(w, n, lines, depth + 1),
        }
    }
}

/// What is below `el`, as lines of its own.
fn inside(w: &mut Walker<'_>, el: Id, depth: usize) -> String {
    let mut lines = Lines::default();
    walk(w, el, &mut lines, depth);
    lines.out
}

/// `n`'s text between two markers. Text over several lines, or holding
/// Markdown's own marks already, goes in without them.
fn marked(w: &mut Walker<'_>, n: Id, lines: &mut Lines, depth: usize, (open, close): (usize, usize)) {
    let inner = inside(w, n, depth + 1);
    let (lead, mid, trail) = super::escape::split_space(&inner);
    if mid.is_empty() || mid.contains(['\n', '*', '`', '~']) {
        return lines.push(&inner);
    }
    lines.push(&format!("{lead}{MARK}{open}{mid}{MARK}{close}{trail}"));
}

/// An HTML list, each item's later lines indented under it.
fn list(w: &mut Walker<'_>, el: Id, depth: usize) -> String {
    if depth >= MAX_DEPTH {
        return w.dom.text_content(el, true);
    }
    let ordered = w.dom.tag(el) == Some("ol");
    let mut out = Vec::new();
    let mut number = 0;
    for item in w.dom.elements(el).collect::<Vec<_>>() {
        let nested = matches!(w.dom.tag(item), Some("ul" | "ol"));
        let inner = if nested { list(w, item, depth + 1) } else { inside(w, item, depth + 1) };
        // Its own lines sit together: a blank one would space the list out.
        let inner = trim(&inner).replace("\n\n- ", "\n- ").replace("\n\n1. ", "\n1. ");
        let marker = match (nested, ordered) {
            (true, _) => "  ".to_string(),
            (false, true) => {
                number += 1;
                format!("{number}. ")
            }
            (false, false) => "- ".to_string(),
        };
        out.push(format!("{marker}{}", inner.replace('\n', &format!("\n{}", " ".repeat(marker.len())))));
    }
    out.join("\n")
}

/// The walked text with each mark written as its place calls for.
fn finish(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut fence = None;
    // Whether a `$$` block runs on from the line before.
    let mut maths = false;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match fence {
            Some(ticks) => {
                code(line, &mut out);
                if closes_fence(line, ticks) {
                    fence = None;
                }
            }
            None => match opens_fence(line) {
                Some(ticks) => {
                    fence = Some(ticks);
                    code(line, &mut out);
                }
                None => prose(line, &mut maths, &mut out),
            },
        }
    }
    out
}

/// Code: the text alone, its maths left as the field wrote it.
fn code(text: &str, out: &mut String) {
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            LESS => out.push('<'),
            AND => out.push('&'),
            MARK => {
                chars.next();
            }
            OPEN => out.push(AS_WRITTEN),
            c => out.push(c),
        }
    }
}

/// A line outside any fence: its code spans as code, its maths as it is,
/// and the rest with no `<` or `&` that would open a tag or an entity.
fn prose(line: &str, maths: &mut bool, out: &mut String) {
    let spans = code_spans(line);
    let mut dollars = line.matches('$').count();
    let mut inline = false;
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        if let Some(&end) = spans.get(&at) {
            code(&line[at..end], out);
            dollars -= line[at..end].matches('$').count();
            at = end;
            continue;
        }
        let rest = &line[at + c.len_utf8()..];
        at += c.len_utf8();
        match c {
            '$' if rest.starts_with('$') => {
                *maths = !*maths;
                dollars -= 2;
                at += 1;
                out.push_str("$$");
            }
            '$' => {
                dollars -= 1;
                inline = !inline && dollars > 0 && !rest.starts_with(char::is_whitespace);
                out.push('$');
            }
            LESS => {
                if !*maths && !inline && opens_tag(rest) {
                    out.push('\\');
                }
                out.push('<');
            }
            AND => {
                if !*maths && !inline && entity_like(rest) {
                    out.push('\\');
                }
                out.push('&');
            }
            MARK => {
                let which = rest.chars().next().and_then(|d| d.to_digit(10)).unwrap_or(0) as usize;
                at += 1;
                out.push_str(MARKS.get(which).copied().unwrap_or_default());
            }
            c => out.push(c),
        }
    }
}

/// Whether Markdown would read `<` and then `rest` as a tag. An address in
/// angle brackets is a link, as it was typed.
fn opens_tag(rest: &str) -> bool {
    let tag = rest.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'));
    tag && !["http://", "https://", "mailto:"].iter().any(|p| rest.starts_with(p))
}

/// Each code span on `line`, by where it starts, and its end: a run of
/// backticks to the next run as long.
fn code_spans(line: &str) -> HashMap<usize, usize> {
    let bytes = line.as_bytes();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let start = i;
        while bytes.get(i) == Some(&b'`') {
            i += 1;
        }
        runs.push((start, i - start));
    }
    // The next run as long as each, found from the end back.
    let mut next = vec![None; runs.len()];
    let mut latest = HashMap::new();
    for (r, &(_, ticks)) in runs.iter().enumerate().rev() {
        next[r] = latest.insert(ticks, r);
    }
    let mut spans = HashMap::new();
    let mut r = 0;
    while r < runs.len() {
        let (start, ticks) = runs[r];
        let escaped = bytes[..start].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1;
        match next[r].filter(|_| !escaped) {
            Some(close) => {
                spans.insert(start, runs[close].0 + ticks);
                r = close + 1;
            }
            None => r += 1,
        }
    }
    spans
}

/// Whether a field reads as Markdown: a fence, code between backticks,
/// bold between stars, a heading, or a list typed by hand. A lone star,
/// dollar or underscore says nothing.
pub(crate) fn looks_written(text: &str) -> bool {
    text.contains("```") || pair(text, "`") || pair(text, "**") || text.lines().any(starts_block)
}

/// Whether some line holds `mark`, words, and `mark` again.
fn pair(text: &str, mark: &str) -> bool {
    text.lines().any(|line| {
        let mut parts = line.split(mark);
        parts.next();
        parts.next().is_some_and(|inner| !inner.trim().is_empty()) && parts.next().is_some()
    })
}

fn starts_block(line: &str) -> bool {
    let line = line.trim_start();
    let hashes = line.len() - line.trim_start_matches('#').len();
    line.starts_with("- ")
        || line.starts_with("* ")
        || ((1..=6).contains(&hashes) && line[hashes..].starts_with(' '))
}
