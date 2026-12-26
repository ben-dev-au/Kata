// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field that holds Markdown, typed into an editor that saves HTML: its
//! lines are `<br>`s and `<div>`s, its indents `&nbsp;`s and its `<` an
//! entity. The Markdown comes out as it was typed. What the editor's own
//! buttons added (bold, lists, pictures) becomes Markdown too, except in
//! code, where only the text is kept.
//!
//! This walks the page into lines, leaving marks that
//! [`super::typed::finish`] writes out once it has read which are code.

use super::code::fence;
use super::dom::Id;
use super::escape::{space, trim};
use super::lines::{Fences, Place, holds_fence};
use super::typed::{AND, CODE, Format, IMAGE, LESS, bracketed_whole, formatted, plain, typed_markdown};
use super::walk::{MAX_DEPTH, Walker, is_block, is_dropped};

/// How many lists and quotes deep a line is marked: past this, a field of
/// nested ones would put more marks than words on every line.
const MAX_NEST: usize = 8;

/// The Markdown the field below `body` holds, its marks not yet written.
pub(super) fn written(walker: &mut Walker<'_>, body: Id) -> String {
    let mut lines = Lines::default();
    walk(walker, body, &mut lines, 0);
    lines.out
}

/// The text below `el` without what the page shows as code, which stands
/// as one mark; what holds a typed fence is read whole.
pub(super) fn typed_text(w: &Walker<'_>, el: Id) -> String {
    const SHOWN_AS_CODE: &str = "\u{fffc}";
    let dom = w.dom;
    let mut out = String::new();
    // Each step opens a node, or ends a block; and whether it is in one
    // read whole.
    let mut stack: Vec<(Option<Id>, bool)> = vec![(Some(el), false)];
    while let Some((n, whole)) = stack.pop() {
        let Some(n) = n else {
            out.push('\n');
            continue;
        };
        if let Some(text) = dom.text(n) {
            out.push_str(&text.replace('\u{a0}', " "));
            continue;
        }
        let tag = dom.tag(n);
        if dom.any_tag(n).is_some_and(is_dropped) {
            continue;
        }
        let code = !whole && (matches!(tag, Some("pre" | "code" | "kbd" | "tt")) || w.mono(n));
        let fenced = code && holds_fence(&dom.text_lines(n, is_block));
        let block = tag.is_some_and(|t| t == "br" || t == "tr" || is_block(t));
        if block {
            out.push('\n');
        }
        if code && !fenced {
            out.push_str(SHOWN_AS_CODE);
        } else {
            if block {
                stack.push((None, whole));
            }
            stack.extend(dom.children(n).iter().rev().map(|&k| (Some(k), whole || fenced)));
        }
    }
    out
}

/// Text that isn't a page, as [`written`] gives it.
pub(super) fn text(text: &str) -> String {
    let mut lines = Lines::default();
    lines.text(text);
    lines.out
}

/// A list item or quote being written: what its first line starts with, if
/// that isn't written yet, and what every later one does.
struct Nest {
    first: Option<String>,
    rest: String,
}

/// What lines are in: only the page holds a block of code.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    Page,
    /// A table's cell, whose lines in a code font are read as words.
    Cell,
    /// A heading or a link's words.
    Phrase,
}

#[allow(clippy::struct_excessive_bools, reason = "separate facts about the last line and what is around it")]
struct Lines {
    out: String,
    nest: Vec<Nest>,
    /// How deep the nest is, with what is around these lines.
    deep: usize,
    /// Directly inside a list item, whose blocks sit together: a blank line
    /// would space the whole list out.
    item: bool,
    /// Where the words of the line being written start, and any that these
    /// lines carry on from.
    start: usize,
    before: String,
    /// How many line breaks the text ends with, and how many must come
    /// before anything else is written.
    breaks: usize,
    gap: usize,
    /// Nothing is written yet, here or in the item being written, so no
    /// break belongs before what comes next.
    fresh: bool,
    /// The last thing written was a `<br>`, so the source's own line break
    /// after it is the same one.
    broke: bool,
    /// The fence the finished lines leave open, and how deep it was opened.
    fences: Fences,
    fence_depth: usize,
    within: Within,
    /// In text found to be Markdown typed in a code font, so the font says
    /// nothing of what is in it.
    typed: bool,
    /// Formatting already around these lines.
    active: Vec<Format>,
}

impl Default for Lines {
    fn default() -> Self {
        Lines {
            out: String::new(),
            nest: Vec::new(),
            deep: 0,
            item: false,
            start: 0,
            before: String::new(),
            breaks: 0,
            gap: 0,
            fresh: true,
            broke: false,
            fences: Fences::default(),
            fence_depth: 0,
            within: Within::Page,
            typed: false,
            active: Vec::new(),
        }
    }
}

impl Lines {
    /// Lines of their own, with the formatting and nesting around them.
    fn apart_from(&self) -> Lines {
        Lines {
            deep: self.deep,
            within: self.within,
            typed: self.typed,
            active: self.active.clone(),
            ..Lines::default()
        }
    }

    /// Lines of a heading or a link here.
    fn phrase(&self) -> Lines {
        let within = if self.within == Within::Cell { Within::Cell } else { Within::Phrase };
        Lines { within, ..self.apart_from() }
    }

    /// Lines that carry on from these, for [`Lines::join`].
    fn on(&self) -> Lines {
        // Only a short line is all markers, so only one of those can still
        // open a fence.
        let line = &self.out[self.start..];
        let line = if line.len() > 32 { "words" } else { line };
        let before = if self.breaks > 0 { String::new() } else { format!("{}{line}", self.before) };
        Lines {
            before,
            item: self.item,
            breaks: self.breaks,
            gap: self.gap,
            fresh: self.fresh,
            broke: self.broke,
            ..self.apart_from()
        }
    }

    /// Puts back lines that carried on, their text now `text`.
    fn join(&mut self, on: &Lines, text: &str) {
        self.gap = 0;
        self.push(text);
        self.gap = on.gap;
        self.broke = on.broke;
    }

    /// What comes next starts a line.
    fn line(&mut self) {
        self.gap = self.gap.max(1);
    }

    /// What comes next has a blank line before it.
    fn apart(&mut self) {
        self.gap = 2;
    }

    /// A block's edge: a line in a list item, a blank line elsewhere.
    fn edge(&mut self) {
        if self.item { self.line() } else { self.apart() }
    }

    /// Ends the line being written.
    fn newline(&mut self) {
        if self.fresh {
            return;
        }
        if self.breaks > 0 {
            self.lead();
        }
        let before = std::mem::take(&mut self.before);
        let line = &self.out[self.start..];
        let place =
            if before.is_empty() { self.fences.read(line) } else { self.fences.read(&(before + line)) };
        if place == Place::Opens {
            self.fence_depth = self.nest.len();
        }
        self.out.push('\n');
        self.breaks += 1;
        self.start = self.out.len();
    }

    /// Writes the breaks still owed.
    fn settle(&mut self) {
        if self.gap > 0 && self.breaks == 0 {
            self.newline();
        }
        // In code a paragraph is a line.
        while self.gap > self.breaks && !self.fresh && !self.fences.open() {
            self.newline();
        }
        self.gap = 0;
    }

    /// Starts a line with the markers of the items and quotes it is in.
    fn lead(&mut self) {
        for nest in &mut self.nest {
            match nest.first.take() {
                Some(first) => self.out.push_str(&first),
                None => self.out.push_str(&nest.rest),
            }
        }
        self.start = self.out.len();
    }

    fn push(&mut self, text: &str) {
        for (i, piece) in text.split('\n').enumerate() {
            if i > 0 {
                self.settle();
                self.newline();
            }
            if piece.is_empty() {
                continue;
            }
            self.settle();
            if self.breaks > 0 || self.fresh {
                self.lead();
            }
            self.out.push_str(piece);
            self.breaks = 0;
            self.fresh = false;
        }
        self.broke = false;
    }

    /// Text as it was typed.
    fn text(&mut self, text: &str) {
        // The source's own spacing between blocks isn't a line, nor is its
        // break after a `<br>` or a block.
        if self.gap > 0 && text.chars().all(|c| c.is_ascii_whitespace()) {
            return;
        }
        let text = if self.broke || self.gap > 0 { text.strip_prefix('\n').unwrap_or(text) } else { text };
        // Space before an item's first word would move all of it in.
        let text = if self.fresh && self.deep > 0 { text.trim_start_matches(space) } else { text };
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
        self.edge();
        self.push(markdown);
        self.edge();
    }

    /// The pictures a block of code held, as a block after it.
    fn pictures(&mut self, pictures: &[String]) {
        if !pictures.is_empty() {
            self.block(&pictures.iter().map(|p| marked(p)).collect::<Vec<_>>().join(" "));
        }
    }

    /// Whether what is written next is inside a typed fence.
    fn in_code(&mut self) -> bool {
        if self.gap > 0 && self.breaks == 0 {
            self.newline();
        }
        self.fences.open()
    }

    /// Starts a list item or a quote.
    fn enter(&mut self, first: Option<String>, rest: String) {
        self.settle();
        self.nest.push(Nest { first, rest });
        self.deep += 1;
        self.fresh = true;
    }

    /// Ends the item or quote being written, and any fence left open in it.
    fn leave(&mut self) {
        // An item with nothing in it still shows its marker.
        if self.nest.last().is_some_and(|n| n.first.is_some()) {
            self.lead();
            self.breaks = 0;
        }
        self.fresh = false;
        if self.breaks == 0 {
            self.newline();
        }
        if self.fences.open() && self.fence_depth >= self.nest.len() {
            if let Some(closing) = self.fences.closing() {
                self.lead();
                self.out.push_str(&closing);
                self.breaks = 0;
                self.newline();
            }
            self.fences = Fences::default();
        }
        self.nest.pop();
        self.deep -= 1;
    }
}

fn walk(w: &mut Walker<'_>, el: Id, lines: &mut Lines, depth: usize) {
    if depth >= MAX_DEPTH {
        return lines.text(&w.dom.text_content(el, true));
    }
    let kids = w.dom.children(el).to_vec();
    let mut k = 0;
    // Where a run of lines in a code font that isn't one block ends.
    let mut tried = 0;
    let typed = lines.typed;
    while let Some(&n) = kids.get(k) {
        if k >= tried && !typed && lines.within != Within::Cell && w.mono_line(n) && !lines.in_code() {
            let (run, past) = w.mono_run(&kids[k..]);
            tried = k + past;
            if code_lines(w, &run, lines) {
                k = tried;
                continue;
            }
        }
        lines.typed = typed || k < tried;
        node(w, n, lines, depth);
        lines.typed = typed;
        k += 1;
    }
}

/// Lines pasted in a code font, as one block of code; not when they hold a
/// typed fence, which says itself which of them are code, or read as
/// Markdown typed in that font. Where no block fits, each is a span.
fn code_lines(w: &mut Walker<'_>, run: &[Id], lines: &mut Lines) -> bool {
    let text = run.iter().map(|&n| w.mono_text(n)).collect::<Vec<_>>().join("\n");
    if holds_fence(&text) || typed_markdown(&text) || trim(&text).is_empty() {
        return false;
    }
    if lines.within == Within::Phrase {
        spans(&text, lines);
        lines.line();
    } else {
        let language = w.language_from_deck_or_guess(&text);
        lines.block(&fence(text.trim_matches('\n'), language.unwrap_or("")));
    }
    let pictures: Vec<String> = run.iter().flat_map(|&n| w.pictures_in(n)).collect();
    lines.pictures(&pictures);
    true
}

/// Each line of `text` as a span of code on a line of its own.
fn spans(text: &str, lines: &mut Lines) {
    for line in text.split('\n').filter(|line| !trim(line).is_empty()) {
        lines.line();
        lines.push(&format!("{CODE}{line}{CODE}"));
    }
}

/// An element the page shows as a block of code: the words beside it, the
/// code, then any pictures it holds.
fn code_block(w: &mut Walker<'_>, n: Id, lines: &mut Lines) {
    let guessed = w.changes.code_guessed;
    let code = w.code(n);
    if !code.words.is_empty() {
        lines.edge();
        lines.text(&code.words);
        lines.edge();
    }
    for block in &code.fences {
        if lines.within == Within::Page {
            lines.block(block);
            continue;
        }
        // Without its fence there is no language to say.
        w.changes.code_guessed = guessed;
        let inside = block.split_once('\n').and_then(|(_, rest)| rest.rsplit_once('\n'));
        spans(inside.map_or("", |(code, _)| code), lines);
        lines.line();
    }
    lines.pictures(&code.pictures);
}

/// A picture's Markdown with its mark, and round brackets in its words: a
/// square one, escaped, would read as maths.
fn marked(image: &str) -> String {
    let image = image.replace("\\[", "(").replace("\\]", ")");
    image.replacen('!', &IMAGE.to_string(), 1)
}

fn node(w: &mut Walker<'_>, n: Id, lines: &mut Lines, depth: usize) {
    if let Some(text) = w.dom.text(n) {
        return lines.text(text);
    }
    let Some(any) = w.dom.any_tag(n) else { return };
    if is_dropped(any) {
        w.changes.removed += 1;
        return;
    }
    let tag = w.dom.tag(n);
    match tag {
        Some("br") => {
            lines.push("\n");
            lines.broke = true;
            return;
        }
        // Inside a typed link's brackets, it is the address.
        Some("img") if lines.out.ends_with("](") => {
            if let Some(target) = w.image_target(n) {
                lines.push(&target);
            }
            return;
        }
        Some("img") => {
            if let Some(image) = w.image(n) {
                lines.push(&marked(&image));
            }
            return;
        }
        _ => {}
    }
    let block = tag.is_some_and(|t| is_block(t) || t == "tr");
    if block {
        lines.line();
    }
    if lines.in_code() {
        // What the editor puts in code is only its text and its lines, one
        // of which may be nothing but spaces.
        if block && is_blank_line(w, n) {
            lines.push("\n");
            lines.broke = true;
        } else {
            walk(w, n, lines, depth + 1);
        }
    } else {
        element(w, n, lines, depth);
    }
    if block {
        lines.line();
    }
}

/// Whether all the block `n` holds is spaces, on one line, in a format or not.
fn is_blank_line(w: &Walker<'_>, n: Id) -> bool {
    let text = w.dom.text_lines(n, is_block);
    !text.is_empty()
        && text.chars().all(|c| matches!(c, ' ' | '\t'))
        && w.find(n, |d| w.dom.tag(d) == Some("img")).is_none()
}

/// The lines of a heading or a link's words, as the one they are.
fn one_line(text: &str) -> String {
    text.split('\n').map(trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}

/// An element outside any fence.
fn element(w: &mut Walker<'_>, n: Id, lines: &mut Lines, depth: usize) {
    let dom = w.dom;
    match dom.tag(n) {
        // A `<pre>` round Markdown's own fence only keeps its lines.
        Some("pre") if holds_fence(&dom.text_lines(n, is_block)) => walk(w, n, lines, depth + 1),
        Some("pre") => code_block(w, n, lines),
        _ if w.highlighted(n) => code_block(w, n, lines),
        Some("table") => {
            let table = w.table_of(n, &mut |w, cell| {
                let mut inner = Lines { within: Within::Cell, ..lines.apart_from() };
                walk(w, cell, &mut inner, depth + 1);
                inner.out
            });
            lines.apart();
            lines.push(&table);
            lines.apart();
        }
        Some("ul" | "ol") => {
            lines.edge();
            list(w, n, lines, depth + 1);
            // The next line would carry on the list's last one.
            lines.apart();
        }
        Some("hr") => lines.block("---"),
        Some("blockquote") => {
            lines.edge();
            nested(lines, None, "> ".to_string(), |lines| walk(w, n, lines, depth + 1));
            lines.apart();
        }
        Some(h @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6")) => {
            let mut inner = lines.phrase();
            walk(w, n, &mut inner, depth + 1);
            let text = one_line(&inner.out);
            if !text.is_empty() {
                let level = usize::from(h.as_bytes()[1] - b'0');
                lines.block(&format!("{} {text}", "#".repeat(level)));
            }
        }
        Some("p") => {
            lines.edge();
            walk(w, n, lines, depth + 1);
            lines.edge();
        }
        Some("a") => link(w, n, lines, depth),
        Some("code" | "kbd" | "tt") => code(w, n, lines, depth),
        Some("b" | "strong") => format(w, n, lines, depth, &[Format::Bold]),
        Some("i" | "em") => format(w, n, lines, depth, &[Format::Italic]),
        Some("s" | "strike" | "del") => format(w, n, lines, depth, &[Format::Strike]),
        Some("u") => format(w, n, lines, depth, &[Format::Underline]),
        Some("sub") => format(w, n, lines, depth, &[Format::Sub]),
        Some("sup") => format(w, n, lines, depth, &[Format::Sup]),
        Some("span" | "font") if !lines.typed && w.mono(n) => {
            if typed_markdown(&dom.text_lines(n, is_block).replace('\u{a0}', " ")) {
                lines.typed = true;
                element(w, n, lines, depth);
                lines.typed = false;
            } else {
                code(w, n, lines, depth);
            }
        }
        Some("span" | "font" | "mark") => {
            let style = w.style(n);
            if style.coloured && !trim(&dom.text_content(n, false)).is_empty() {
                w.changes.colour += 1;
            }
            let mut formats = Vec::new();
            if style.bold || style.coloured {
                formats.push(Format::Bold);
            }
            if style.italic {
                formats.push(Format::Italic);
            }
            format(w, n, lines, depth, &formats);
        }
        _ => walk(w, n, lines, depth + 1),
    }
}

/// Writes an item or quote through `inside`; past [`MAX_NEST`], as lines.
fn nested(lines: &mut Lines, first: Option<String>, rest: String, inside: impl FnOnce(&mut Lines)) {
    if lines.deep >= MAX_NEST {
        lines.line();
        inside(lines);
        return lines.line();
    }
    let item = std::mem::replace(&mut lines.item, first.is_some());
    lines.enter(first, rest);
    inside(lines);
    lines.leave();
    lines.item = item;
    lines.gap = 1;
}

/// A list's items. Whatever else sits in the list belongs to the item
/// before it, or to one of its own.
fn list(w: &mut Walker<'_>, el: Id, lines: &mut Lines, depth: usize) {
    let mut number = (w.dom.tag(el) == Some("ol")).then(|| w.list_start(el));
    let mut items: Vec<Vec<Id>> = Vec::new();
    for &n in w.dom.children(el) {
        let blank = w.dom.text(n).is_some_and(|t| trim(t).is_empty());
        match items.last_mut() {
            _ if blank => {}
            Some(item) if w.dom.tag(n) != Some("li") => item.push(n),
            _ => items.push(vec![n]),
        }
    }
    for item in items {
        let marker = number.map_or_else(|| "- ".to_string(), |n| format!("{n}. "));
        number = number.map(|n| n.saturating_add(1).min(999_999_999));
        let rest = " ".repeat(marker.len());
        nested(lines, Some(marker), rest, |lines| {
            for n in item {
                match w.dom.tag(n) {
                    Some("li") => walk(w, n, lines, depth + 1),
                    Some("br") => {}
                    _ => node(w, n, lines, depth),
                }
                lines.line();
            }
        });
    }
}

/// A link's words and address; an address the editor linked by itself is
/// the address typed.
fn link(w: &mut Walker<'_>, n: Id, lines: &mut Lines, depth: usize) {
    let Some(href) = w.web_link(n) else { return walk(w, n, lines, depth + 1) };
    let shown = w.dom.text_content(n, false);
    let shown = trim(&shown);
    if shown == href || shown == href.trim_end_matches('/') {
        return lines.text(shown);
    }
    let mut inner = lines.phrase();
    walk(w, n, &mut inner, depth + 1);
    let words = one_line(&inner.out);
    let words = if words.is_empty() { href.to_string() } else { words };
    w.changes.links += 1;
    lines.push(&format!("[{}]({href})", bracketed_whole(&words)));
}

/// An element that shows code: a span, or a fence over several lines. One
/// holding a typed fence is that fence.
fn code(w: &mut Walker<'_>, n: Id, lines: &mut Lines, depth: usize) {
    let text = w.dom.text_lines(n, is_block).replace('\u{a0}', " ");
    let text = text.trim_matches('\n');
    if holds_fence(text) {
        let typed = std::mem::replace(&mut lines.typed, true);
        walk(w, n, lines, depth + 1);
        lines.typed = typed;
        return;
    }
    let pictures = w.pictures_in(n);
    if text.contains('\n') && lines.within != Within::Page {
        spans(text, lines);
    } else if text.contains('\n') {
        lines.edge();
        // The line before may have opened a fence of its own.
        if lines.in_code() {
            lines.text(text);
            lines.line();
        } else {
            lines.block(&fence(text, w.language_around(n).unwrap_or("")));
            return lines.pictures(&pictures);
        }
    } else if !trim(text).is_empty() {
        lines.push(&format!("{CODE}{text}{CODE}"));
        if !pictures.is_empty() {
            lines.push(" ");
        }
    }
    lines.push(&pictures.iter().map(|p| marked(p)).collect::<Vec<_>>().join(" "));
}

/// `n`'s text in `formats`, those it isn't in already.
fn format(w: &mut Walker<'_>, n: Id, lines: &mut Lines, depth: usize, formats: &[Format]) {
    let formats: Vec<Format> = formats.iter().copied().filter(|f| !lines.active.contains(f)).collect();
    if formats.is_empty() {
        return walk(w, n, lines, depth + 1);
    }
    let mut on = lines.on();
    on.active.extend(&formats);
    walk(w, n, &mut on, depth + 1);
    let mut text = std::mem::take(&mut on.out);
    let shown = plain(&text.replace(CODE, "`"));
    if !trim(&shown).is_empty() {
        let typed = |c| c == Some('*') || c == Some('~');
        let tag = w.needs_tag(n, &shown) || typed(w.beside(n, false)) || typed(w.beside(n, true));
        for f in formats {
            text = formatted(&text, f, tag);
        }
    }
    lines.join(&on, &text);
}
