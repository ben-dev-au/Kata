// SPDX-License-Identifier: AGPL-3.0-or-later
//! The second pass over Markdown typed into an HTML editor. The first
//! ([`super::written`]) walks the page and leaves a mark for whatever is
//! written one way in code and another outside it. This one reads the lines
//! as Markdown does, a paragraph at a time, and writes each mark out as its
//! place calls for.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::escape::{entity_like, space, trim};
use super::lines::{Fences, Lead, Place, holds_fence};
use super::{Changes, ConvertOptions, code, mochi};

/// A `<` typed as text: outside code it must not open a tag.
pub(super) const LESS: char = '\u{fdd4}';
/// A `&` typed as text: outside code it must not open an entity.
pub(super) const AND: char = '\u{fdd5}';
/// Formatting from the editor's buttons, left out in code: which, and
/// whether it opens or closes, is the character after it.
const MARK: char = '\u{fdd6}';
/// The `!` of an image the page held, already counted and listed.
pub(super) const IMAGE: char = '\u{fdd7}';
/// Either end of text the page showed as code, by an element.
pub(super) const CODE: char = '\u{fdd8}';

/// Formatting the editor's buttons add.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Bold,
    Italic,
    Strike,
    Underline,
    Sub,
    Sup,
}

const FORMATS: [Format; 6] =
    [Format::Bold, Format::Italic, Format::Strike, Format::Underline, Format::Sub, Format::Sup];

impl Format {
    /// Its Markdown marker, if it has one, and its tag.
    fn marker(self) -> (Option<&'static str>, &'static str) {
        match self {
            Format::Bold => (Some("**"), "b"),
            Format::Italic => (Some("*"), "i"),
            Format::Strike => (Some("~~"), "s"),
            Format::Underline => (None, "u"),
            Format::Sub => (None, "sub"),
            Format::Sup => (None, "sup"),
        }
    }

    /// `text` between this formatting's marks: its Markdown marker, or its
    /// tag with `tag` set.
    fn around(self, text: &str, tag: bool) -> String {
        let code = u8::try_from(FORMATS.iter().position(|&f| f == self).unwrap_or(0)).unwrap_or(0) * 4;
        let mark = |closes: u8| char::from(b'A' + code + closes + 2 * u8::from(tag));
        format!("{MARK}{}{text}{MARK}{}", mark(0), mark(1))
    }
}

/// Whether the mark coded `code` closes, and how it is written.
fn mark(code: char) -> (bool, String) {
    let n = u32::from(code).wrapping_sub(u32::from('A')) as usize;
    let Some(format) = FORMATS.get(n / 4) else { return (false, String::new()) };
    let closes = n % 2 == 1;
    let written = match format.marker() {
        (Some(marker), _) if n % 4 < 2 => marker.to_string(),
        (_, tag) => format!("<{}{tag}>", if closes { "/" } else { "" }),
    };
    (closes, written)
}

/// More text than this takes no formatting: marks on each of its lines
/// could add many times what is there.
const FORMATTED: usize = 64 << 10;

/// `text` with `format` on each line's words, past the line's own list or
/// heading marker. Text holding a fence, and a table's rows, go without.
/// `tag` asks for tags where a marker couldn't open or close.
pub(super) fn formatted(text: &str, format: Format, tag: bool) -> String {
    if text.len() > FORMATTED || holds_fence(text) {
        return text.to_string();
    }
    let lines = text.split('\n').map(|line| {
        let lead = Lead::of(line);
        // A marker with nothing after it is what the formatting is for, not
        // the start of a list or a heading.
        let alone = lead.len == line.len() && lead.quotes == 0;
        let (before, rest) = line.split_at(if alone { 0 } else { lead.len });
        let (lead, mid, trail) = super::escape::split_space(rest);
        if mid.is_empty() || mid.starts_with(['|', '<']) {
            return line.to_string();
        }
        // A marker beside one that was typed would be read with it.
        let typed = match format {
            Format::Bold | Format::Italic => mid.contains('*'),
            Format::Strike => mid.contains('~'),
            _ => false,
        };
        format!("{before}{lead}{}{trail}", format.around(mid, tag || typed))
    });
    lines.collect::<Vec<_>>().join("\n")
}

enum Block {
    /// Shown as it is: a fence, indented code, or a table kept as HTML.
    Code,
    Prose,
}

/// The walked text with each mark written as its place calls for, and
/// whether it holds maths.
pub(super) fn finish(text: &str, options: &ConvertOptions, changes: &mut Changes) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut maths = false;
    for (i, (range, block)) in blocks(text).into_iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match block {
            Block::Code => out.push_str(&plain(&text[range])),
            // A line of only space is a blank one.
            Block::Prose if trim(&text[range.clone()]).is_empty() => {}
            Block::Prose => maths |= prose(&text[range], options, changes, &mut out),
        }
    }
    changes.maths += u32::from(maths);
    out
}

/// The text's blocks, in order, a line break between each: what Markdown
/// reads as one paragraph is one block, since code spans and maths may run
/// over its lines and never past it.
fn blocks(text: &str) -> Vec<(Range<usize>, Block)> {
    let mut out = Vec::new();
    let mut fences = Fences::default();
    // The paragraph being read, and how many quotes it is in.
    let mut open: Option<(Range<usize>, usize)> = None;
    // Whether the line before would take an indented one into its paragraph.
    let mut carries_on = false;
    let mut table = false;
    let mut at = 0;
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let range = at..at + line.len();
        at = range.end + 1;
        let place = fences.read(line);
        if matches!(place, Place::Inside | Place::Closes) {
            out.push((range, Block::Code));
            (carries_on, table) = (false, false);
            continue;
        }
        let lead = Lead::of(line);
        let opens = place == Place::Opens;
        let blank = !lead.item && !lead.heading && trim(&line[lead.len..]).is_empty();
        // Each row of a table is its own; a bar starts one only over a rule.
        table = line[lead.len..].starts_with('|')
            && (table || lines.peek().is_some_and(|next| is_rule(&next[Lead::of(next).len..])));
        let raw = line[lead.len..].starts_with("<table");
        let ends = !lead.item && !lead.heading && ends_a_paragraph(&line[lead.len..], open.is_some());
        let starts = opens
            || blank
            || raw
            || ends
            || table
            || lead.item
            || lead.heading
            || open.as_ref().is_some_and(|(_, quotes)| *quotes < lead.quotes);
        if starts && let Some((paragraph, _)) = open.take() {
            out.push((paragraph, Block::Prose));
        }
        let indented = !carries_on && !fences.in_list() && !blank && lead.indent >= 4;
        carries_on = !(opens || raw || ends || indented || blank || lead.heading);
        if opens || raw || indented {
            out.push((range, Block::Code));
        } else if blank || ends || table || lead.heading {
            out.push((range, Block::Prose));
        } else {
            open = Some(match open.take() {
                Some((paragraph, quotes)) => (paragraph.start..range.end, quotes),
                None => (range, lead.quotes),
            });
        }
    }
    out.extend(open.map(|(paragraph, _)| (paragraph, Block::Prose)));
    out
}

/// Whether `line` is a rule across the page, or the one under a heading's
/// words when it comes just after some.
fn ends_a_paragraph(line: &str, after_words: bool) -> bool {
    let line = trim(line);
    let all = |mark: char| !line.is_empty() && line.chars().all(|c| c == mark);
    // A rule's marks may have space between them.
    let rule = |mark: char| {
        let mut marks = line.chars().filter(|c| !matches!(c, ' ' | '\t'));
        marks.clone().count() >= 3 && marks.all(|c| c == mark)
    };
    ['-', '*', '_'].into_iter().any(rule) || (after_words && (all('-') || all('=')))
}

/// Whether `line` is the rule under a table's first row.
fn is_rule(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

/// The text alone, as code shows it.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            LESS => out.push('<'),
            AND => out.push('&'),
            IMAGE => out.push('!'),
            CODE => {}
            MARK => {
                chars.next();
            }
            c => out.push(c),
        }
    }
    out
}

/// A paragraph: its code as code, its maths as Kata writes it, and the rest
/// with no typed `<` or `&` that would open a tag or an entity. Returns
/// whether it holds maths.
fn prose(text: &str, options: &ConvertOptions, changes: &mut Changes, out: &mut String) -> bool {
    let (spans, crossed) = spans(text);
    let parts = Parts {
        text,
        lost: halved(text, &spans),
        signs: spans.iter().any(|s| s.kind != Kind::Typed),
        dollars: crossed || (text.contains(MARK) && loose_dollars(text, &spans) > 1),
    };
    let mut maths = false;
    let mut at = 0;
    let mut done = String::with_capacity(text.len());
    // Where the code and maths are in what is written.
    let mut hidden = Vec::with_capacity(spans.len());
    for (i, span) in spans.iter().enumerate() {
        parts.words(at..span.range.start, &mut done);
        let inner = plain(&text[span.range.clone()]);
        let written = match span.kind {
            Kind::Typed => inner,
            Kind::Element => code::span(&inner),
            Kind::Anki { open, close, fence } => {
                format!("{fence}{}{fence}", inner[open.len()..inner.len() - close.len()].trim())
            }
        };
        maths |= written.starts_with('$');
        if span.kind != Kind::Typed {
            // Its signs would be read with the same ones just before it,
            // and a backslash there would escape the first.
            if done.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1 {
                done.push('\\');
            } else if done.chars().next_back() == written.chars().next() {
                done.push(' ');
            }
        }
        let from = done.len();
        done.push_str(&written);
        hidden.push(from..done.len());
        at = span.range.end;
        let touches = spans.get(i + 1).is_some_and(|next| next.range.start == at);
        if span.kind == Kind::Element && touches && text[at..].starts_with('`') {
            done.push(' ');
        }
    }
    parts.words(at..text.len(), &mut done);
    // Images typed as Markdown name the file's pictures as `<img>` does. One
    // in code isn't an image, and code in one's words doesn't end them.
    if done.contains("![") {
        let seen = blotted(&done, &hidden);
        done = mochi::pictures(&done, &seen, options, changes);
    }
    out.extend(done.chars().map(|c| if c == IMAGE { '!' } else { c }));
    maths
}

/// `text` with each letter and sign of the `hidden` parts blotted out, and
/// every byte where it was.
fn blotted(text: &str, hidden: &[Range<usize>]) -> String {
    let mut seen = String::with_capacity(text.len());
    let mut at = 0;
    for range in hidden {
        seen.push_str(&text[at..range.start]);
        seen.extend(text[range.clone()].chars().map(|c| if c.is_ascii() { 'x' } else { c }));
        at = range.end;
    }
    seen.push_str(&text[at..]);
    seen
}

/// A paragraph, to write the parts of it that aren't code or maths.
struct Parts<'a> {
    text: &'a str,
    /// The marks to leave out, by where they are.
    lost: HashSet<usize>,
    /// Code or maths in it gets signs that weren't typed, so a typed one
    /// that opens nothing is escaped, or it would pair with them.
    signs: bool,
    /// Formatting is written between its dollars, and the renderer would
    /// read the marker as what is beside them; or one stands before code
    /// that holds another, which the renderer would pair it with.
    dollars: bool,
}

impl Parts<'_> {
    fn words(&self, range: Range<usize>, out: &mut String) {
        let part = &self.text[range.clone()];
        let mut run = String::with_capacity(part.len());
        let mut chars = part.char_indices().peekable();
        // Whether the word being written is a web address, which Markdown links
        // up to the next space, any escape with it.
        let mut address = false;
        // Whether it is in a link's address, which nothing is escaped in.
        let mut target = false;
        while let Some((i, c)) = chars.next() {
            let rest = &part[i + c.len_utf8()..];
            address = !c.is_whitespace() && (address || rest.starts_with("://") || rest.starts_with("ww."));
            target = !c.is_whitespace() && c != ')' && (target || run.ends_with("]("));
            match c {
                LESS if run.ends_with("](") && in_brackets(rest) => run.push('<'),
                LESS if address && opens_tag(rest) => run.push_str(" \\<"),
                '\\' => {
                    run.push('\\');
                    match chars.peek() {
                        // A backslash before formatting is a backslash.
                        Some((_, MARK)) => run.push('\\'),
                        // One before a sign escapes it already.
                        Some(&(_, next)) if next.is_ascii_punctuation() || matches!(next, LESS | AND) => {
                            run.push_str(&plain(next.encode_utf8(&mut [0; 4])));
                            chars.next();
                        }
                        _ => {}
                    }
                }
                LESS => run.push_str(if opens_tag(rest) { "\\<" } else { "<" }),
                AND => run.push_str(if entity_like(rest) { "\\&" } else { "&" }),
                CODE => {}
                '`' | '$' if self.signs && !target && !address => run.extend(['\\', c]),
                '$' if self.dollars && !target && !address => run.push_str("\\$"),
                MARK => {
                    if let Some((_, code)) = chars.next()
                        && !self.lost.contains(&(range.start + i))
                    {
                        run.push_str(&mark(code).1);
                    }
                }
                c => run.push(c),
            }
        }
        out.push_str(&run);
    }
}

/// Whether Markdown would read `<` and then `rest` as a tag. An address in
/// angle brackets is a link, as it was typed.
fn opens_tag(rest: &str) -> bool {
    let tag = rest.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'));
    tag && !["http://", "https://", "mailto:"].iter().any(|p| rest.starts_with(p))
}

/// Whether `rest`, after `](<`, is a link's address up to the `>`.
fn in_brackets(rest: &str) -> bool {
    let end = rest.char_indices().take_while(|&(i, c)| i <= mochi::LONGEST_NAME && c != '\n');
    let Some(end) = end.filter(|&(_, c)| c == '>').map(|(i, _)| i).next() else { return false };
    rest[end + 1..].starts_with([')', ' '])
}

/// How many dollars of a paragraph open and close no maths.
fn loose_dollars(text: &str, spans: &[Span]) -> usize {
    let mut at = 0;
    let mut loose = 0;
    for span in spans {
        loose += text[at..span.range.start].matches('$').count();
        at = span.range.end;
    }
    loose + text[at..].matches('$').count()
}

/// The marks whose other half is in code or maths, by where they are: one
/// alone would show, or format the rest of the paragraph.
fn halved(text: &str, spans: &[Span]) -> HashSet<usize> {
    let mut lost = HashSet::new();
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut next = spans.iter().peekable();
    for (at, _) in text.match_indices(MARK) {
        while next.peek().is_some_and(|s| s.range.end <= at) {
            next.next();
        }
        let hidden = next.peek().is_some_and(|s| s.range.contains(&at));
        let closes = text[at + MARK.len_utf8()..].chars().next().is_some_and(|c| mark(c).0);
        if !closes {
            open.push((at, hidden));
        } else if let Some((opened, opened_hidden)) = open.pop() {
            if opened_hidden && !hidden {
                lost.insert(at);
            } else if hidden && !opened_hidden {
                lost.insert(opened);
            }
        }
    }
    lost
}

/// How Anki writes maths: what opens it, what closes it, and Kata's fence.
/// The doubled backslashes are how it is typed for a Markdown reader that
/// takes one of them away.
const ANKI: [(&str, &str, &str); 7] = [
    ("\\\\(", "\\\\)", "$"),
    ("\\\\[", "\\\\]", "$$"),
    ("\\(", "\\)", "$"),
    ("\\[", "\\]", "$$"),
    ("[$$]", "[/$$]", "$$"),
    ("[$]", "[/$]", "$"),
    ("[latex]", "[/latex]", "$$"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Code or maths written as Markdown writes it.
    Typed,
    /// Code by an element, between [`CODE`] marks.
    Element,
    /// Maths written Anki's way.
    Anki { open: &'static str, close: &'static str, fence: &'static str },
}

struct Span {
    range: Range<usize>,
    kind: Kind,
}

/// Where each thing looked for is next, remembered: asked from places that
/// only move forward, the text is searched once for each in all.
#[derive(Default)]
struct Ahead {
    next: HashMap<&'static str, Option<usize>>,
    /// For each end asked about, where the words before it end, and where
    /// the backslashes those end with start.
    tails: HashMap<usize, (usize, usize)>,
}

impl Ahead {
    fn tail(&mut self, text: &str, end: usize) -> (usize, usize) {
        *self.tails.entry(end).or_insert_with(|| {
            let words = text[..end].trim_end_matches(space);
            (words.len(), words.trim_end_matches('\\').len())
        })
    }

    fn find(&mut self, text: &str, what: &'static str, from: usize) -> Option<usize> {
        match self.next.get(what) {
            Some(&None) => None,
            Some(&Some(at)) if at >= from => Some(at),
            _ => {
                let found = text[from..].find(what).map(|i| from + i);
                self.next.insert(what, found);
                found
            }
        }
    }
}

/// A paragraph's code and maths, found left to right as Markdown finds
/// them, in time in step with its length; and whether some dollar would
/// have ended inside code, so opens no maths.
fn spans(text: &str) -> (Vec<Span>, bool) {
    let mut out = Vec::new();
    let mut crossed = false;
    let mut ahead = Ahead::default();
    let mut doubled = true;
    let ticks = tick_runs(text);
    let mut at = 0;
    while let Some(found) = text[at..].find(['`', '$', '\\', '[', CODE]) {
        at += found;
        let rest = &text[at..];
        if let Some((end, kind)) = anki_maths(text, at, &mut ahead) {
            out.push(Span { range: at..end, kind });
            at = end;
            continue;
        }
        let sign = rest.chars().next().unwrap_or_default();
        let run = || rest.len() - rest.trim_start_matches(sign).len();
        // Where it ends, or how far to go on from it.
        let (end, on) = match sign {
            CODE => {
                let inner = &rest[sign.len_utf8()..];
                (inner.find(CODE).map(|n| at + n + 2 * sign.len_utf8()), sign.len_utf8())
            }
            '`' => (ticks_end(&ticks, at, run()), run()),
            '$' => {
                let end = match run() {
                    1 if rest.starts_with("$`") => ticked_end(text, at, &ticks),
                    1 if rest[1..].starts_with(CODE) => None,
                    1 => dollars_end(text, at, 1),
                    2 if doubled => {
                        let end = dollars_end(text, at, 2);
                        doubled = end.is_some();
                        end
                    }
                    _ => None,
                };
                let whole = end.filter(|&end| !ends_in_code(text, at, end, &ticks));
                crossed |= whole != end;
                let end = whole;
                (end, run())
            }
            // What it escapes opens nothing.
            '\\' => {
                let escaped = rest[1..].chars().next().filter(|&c| c != CODE && c != MARK);
                (None, 1 + escaped.map_or(0, char::len_utf8))
            }
            _ => (None, 1),
        };
        if let Some(end) = end {
            out.push(Span { range: at..end, kind: if sign == CODE { Kind::Element } else { Kind::Typed } });
        }
        at = end.unwrap_or(at + on);
    }
    (out, crossed)
}

/// The words of a link, a bracket in them that has no other escaped: it
/// would end the link, or start it late. One in code or maths is only that.
pub(super) fn bracketed_whole(words: &str) -> Cow<'_, str> {
    if !words.contains(['[', ']']) {
        return Cow::Borrowed(words);
    }
    let ticks = tick_runs(words);
    let (mut open, mut alone) = (Vec::new(), Vec::new());
    let mut at = 0;
    while let Some(found) = words[at..].find(['[', ']', '`', '\\', '$', CODE]) {
        at += found;
        let rest = &words[at..];
        let sign = rest.chars().next().unwrap_or_default();
        let on = sign.len_utf8();
        at = match sign {
            CODE => rest[on..].find(CODE).map_or(at + on, |n| at + n + 2 * on),
            '`' => {
                let run = rest.len() - rest.trim_start_matches('`').len();
                ticks_end(&ticks, at, run).unwrap_or(at + run)
            }
            '$' => {
                let width = if rest.starts_with("$$") { 2 } else { 1 };
                dollars_end(words, at, width).unwrap_or(at + width)
            }
            '\\' => at + 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            _ => {
                if sign == '[' {
                    open.push(at);
                } else if open.pop().is_none() {
                    alone.push(at);
                }
                at + 1
            }
        };
    }
    alone.append(&mut open);
    alone.sort_unstable();
    let mut out = String::with_capacity(words.len() + alone.len());
    let mut from = 0;
    for at in alone {
        out.push_str(&words[from..at]);
        out.push('\\');
        from = at;
    }
    Cow::Owned(out + &words[from..])
}

/// Whether maths from `at` to `end` would end inside code, between
/// backticks or the page's own: the dollar there is the code's.
fn ends_in_code(text: &str, at: usize, end: usize, ticks: &HashMap<usize, Vec<usize>>) -> bool {
    if text[at..end].matches(CODE).count() % 2 == 1 {
        return true;
    }
    let mut from = at;
    while let Some(found) = text[from..end].find('`') {
        let start = from + found;
        let run = text[start..].bytes().take_while(|&b| b == b'`').count();
        match ticks_end(ticks, start, run) {
            Some(close) if close > end => return true,
            Some(close) => from = close,
            None => from = start + run,
        }
        if from >= end {
            break;
        }
    }
    false
}

/// Maths written Anki's way that opens at `at`, and where it ends. A dollar
/// in it would end it there, a backtick first would make it code, and a
/// backslash last would escape its end; code the page marked isn't maths.
fn anki_maths(text: &str, at: usize, ahead: &mut Ahead) -> Option<(usize, Kind)> {
    let &(open, close, fence) = ANKI.iter().find(|(open, ..)| text[at..].starts_with(open))?;
    let from = at + open.len();
    let end = ahead.find(text, close, from)?;
    if ["$", "\u{fdd8}"].iter().any(|what| ahead.find(text, what, from).is_some_and(|i| i < end)) {
        return None;
    }
    let starts = shown_after(text, from, |c| !space(c));
    let (words_end, slashes) = ahead.tail(text, end);
    let escapes = words_end.saturating_sub(slashes.max(from)) % 2 == 1;
    (starts.is_some_and(|(i, c)| i < end && c != '`') && !escapes)
        .then_some((end + close.len(), Kind::Anki { open, close, fence }))
}

/// Each run of backticks, by its length, in order.
fn tick_runs(text: &str) -> HashMap<usize, Vec<usize>> {
    let bytes = text.as_bytes();
    let mut runs: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut i = 0;
    while let Some(found) = text[i..].find(['`', CODE]) {
        let start = i + found;
        if let Some(inner) = text[start..].strip_prefix(CODE) {
            i = inner.find(CODE).map_or(text.len(), |n| start + n + 2 * CODE.len_utf8());
            continue;
        }
        i = start + bytes[start..].iter().take_while(|&&b| b == b'`').count();
        runs.entry(i - start).or_default().push(start);
    }
    runs
}

/// Where the code opened by `run` backticks at `at` ends.
fn ticks_end(ticks: &HashMap<usize, Vec<usize>>, at: usize, run: usize) -> Option<usize> {
    let starts = ticks.get(&run)?;
    starts.get(starts.partition_point(|&start| start < at + run)).map(|start| start + run)
}

/// Where maths written as code between dollars, from `at`, ends.
fn ticked_end(text: &str, at: usize, ticks: &HashMap<usize, Vec<usize>>) -> Option<usize> {
    let run = text[at + 1..].bytes().take_while(|&b| b == b'`').count();
    let end = ticks_end(ticks, at + 1, run)?;
    text[end..].starts_with('$').then_some(end + 1)
}

/// Where maths opened by `width` dollars at `at` ends, by the renderer's
/// rule: one dollar has no space just inside it and no digit after it, and
/// the next dollar that isn't escaped decides.
fn dollars_end(text: &str, at: usize, width: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let from = at + width;
    if width == 1 && shown_after(text, from, |_| true).is_none_or(|(_, c)| c.is_ascii_whitespace()) {
        return None;
    }
    let mut i = from;
    while let Some(found) = text[i..].find('$') {
        let dollar = i + found;
        if width == 1 && shown_before(text, dollar).is_none_or(|c| c.is_ascii_whitespace()) {
            return None;
        }
        let escapes = bytes[from..dollar].iter().rev().take_while(|&&b| b == b'\\').count();
        if escapes % 2 == 1 {
            i = dollar + 1;
            continue;
        }
        let run = bytes[dollar..].iter().take(width).take_while(|&&b| b == b'$').count();
        i = dollar + run;
        if width == 1 && text[i..].starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        if run == width {
            return (dollar > from).then_some(i);
        }
    }
    None
}

/// The first character shown from `at` that `found` picks, past any
/// formatting's marks, and where it is.
fn shown_after(text: &str, at: usize, found: impl Fn(char) -> bool) -> Option<(usize, char)> {
    let mut chars = text[at..].char_indices();
    while let Some((i, c)) = chars.next() {
        if c == MARK {
            chars.next();
        } else if found(c) {
            return Some((at + i, c));
        }
    }
    None
}

/// The character shown before `at`.
fn shown_before(text: &str, at: usize) -> Option<char> {
    let mut rest = &text[..at];
    loop {
        let mut chars = rest.chars();
        let last = chars.next_back()?;
        if chars.next_back() != Some(MARK) {
            return Some(last);
        }
        rest = chars.as_str();
    }
}

/// How surely a field's text reads as Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Signs {
    None,
    /// A heading, or a list typed by hand, which plain text has too.
    Weak,
    /// A fence, code between backticks, or bold between stars.
    Strong,
}

/// The signs of Markdown in `text`. A lone star, dollar or underscore says
/// nothing.
pub(super) fn signs(text: &str) -> Signs {
    if holds_fence(text) || pair(text, "`") || pair(text, "**") {
        return Signs::Strong;
    }
    let block = |line: &str| {
        let rest = line.trim_start();
        let bullet = rest.starts_with("- ") || rest.starts_with("* ");
        // Stars round words, with a space, are a sum or a footnote.
        let starred = rest.starts_with("* ") && rest[2..].contains('*');
        (bullet && !starred) || Lead::of(line).heading
    };
    if text.lines().any(block) { Signs::Weak } else { Signs::None }
}

/// Whether `text`, in a code font, is Markdown typed there and not a program.
pub(super) fn typed_markdown(text: &str) -> bool {
    signs(text) == Signs::Strong && !code::is_program(text)
}

/// Whether some line holds `mark`, words, and `mark` again. One that reads
/// as an apostrophe or an opening quote, as in some spellings of names from
/// other scripts, or that a shell runs, is not Markdown's.
fn pair(text: &str, mark: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    // Scripts that put no space between words put none before a mark.
    let spaced = |c: Option<char>| word(c) && !c.is_some_and(unspaced);
    // Stars with a space inside them, as round a power, are not bold.
    let loose = |c: Option<char>| mark != "`" && c.is_none_or(char::is_whitespace);
    text.lines().any(|line| {
        let mut opened = false;
        let mut at = 0;
        for (i, _) in line.match_indices(mark) {
            let before = line[..i].chars().next_back();
            let after = line[i + mark.len()..].chars().next();
            let opens = !word(before) && before != Some('=') && word(after);
            if opened && !opens && !loose(before) && !line[at..i].trim().is_empty() {
                return true;
            }
            opened = !spaced(before) && before != Some('=') && !loose(after);
            at = i + mark.len();
        }
        false
    })
}

/// Whether `c` belongs to a script written with no space between words.
fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{e00}'..='\u{eff}'
            | '\u{1000}'..='\u{109f}'
            | '\u{1780}'..='\u{17ff}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{3ffff}')
}
