// SPDX-License-Identifier: AGPL-3.0-or-later
//! Finding clozes: `{{c1::answer}}` and `{{c1::answer::hint}}`.
//!
//! One scanner serves both the prompts a card asks and how it renders, so the
//! two always agree.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::num::{NonZeroU16, NonZeroU32};

use comrak::Arena;
use comrak::nodes::NodeValue;

use crate::plain::block_marker;
use crate::{markdown, segment};

// The sentinels stand in for cloze markers while the text is rendered. They
// are symbols (Unicode category So), as `{` and `:` are punctuation, so
// Markdown reads emphasis and links beside a cloze exactly as it would
// without one. Each is a rarely typed Byzantine musical symbol; any typed or
// entity-encoded copy becomes U+FFFD before rendering, so only real clozes
// carry them.

/// Stands in for `{{cN::`, written as OPEN, the cloze's occurrence (its
/// place among the field's clozes, from 1) in digits, OPEN, so each cloze is
/// known wherever Markdown moves it (footnotes move to the end).
pub(crate) const OPEN: char = '\u{1D000}';
/// Stands in for the last `::` inside a cloze (where a hint would start).
pub(crate) const HINT: char = '\u{1D001}';
/// Stands in for `}}`, written as CLOSE, the occurrence, CLOSE, so a close
/// pairs only with its own opener, never with another cloze of its number.
pub(crate) const CLOSE: char = '\u{1D002}';
pub(crate) const SENTINELS: [char; 3] = [OPEN, HINT, CLOSE];
/// Follows the tab Kata puts before a marker to end an address there (see
/// `markdown.rs`), so those tabs, and only those, can be taken out.
pub(crate) const BREAK_MARK: char = '\u{1D003}';
/// What Kata puts before a marker, for Markdown to end an address there.
pub(crate) const BREAK: &str = "\t\u{1D003}";
/// Characters only Kata may put in a field: a card's own become U+FFFD.
const RESERVED: [char; 4] = [OPEN, HINT, CLOSE, BREAK_MARK];
/// Stands for a hidden answer, as review shows one with no hint.
const BLANK: &str = "[\u{2026}]";

/// The cloze numbers a field asks, sorted and unique.
#[must_use]
pub fn cloze_numbers(text: &str) -> BTreeSet<NonZeroU16> {
    scan(text).into_iter().map(|c| c.number).collect()
}

/// The hidden text of each cloze `number` in a field, in order, without
/// its hint where the card shows one: what the prompt for that number asks
/// for. Where the card shows no hint (the `::` sits in code or maths, or
/// the hint can't stand on its own), the `::` and what follows are part of
/// what the card shows, so they are part of the answer.
#[must_use]
pub fn cloze_answers(text: &str, number: NonZeroU16) -> Vec<&str> {
    answers(text, Some(number)).remove(&number).unwrap_or_default()
}

/// [`cloze_answers`] for every cloze number in a field, by number, from
/// one render of it.
#[must_use]
pub fn all_cloze_answers(text: &str) -> BTreeMap<NonZeroU16, Vec<&str>> {
    answers(text, None)
}

/// The answers of cloze `only`, or of every cloze. The field is rendered
/// only when an answer asked has a hint to judge.
fn answers(text: &str, only: Option<NonZeroU16>) -> BTreeMap<NonZeroU16, Vec<&str>> {
    let clozes = scan(text);
    let asked = |c: &Found| only.is_none_or(|n| c.number == n);
    let judge = clozes.iter().any(|c| asked(c) && c.hint.is_some());
    let kept = if judge { kept_hints(text) } else { BTreeSet::new() };
    let mut out: BTreeMap<NonZeroU16, Vec<&str>> = BTreeMap::new();
    for (c, occurrence) in clozes.iter().zip(1u32..).filter(|(c, _)| asked(c)) {
        let end = match c.hint {
            Some(hint) if kept.contains(&occurrence) => hint,
            _ => c.close_start,
        };
        out.entry(c.number).or_default().push(&text[c.content_start..end]);
    }
    out
}

/// The occurrences (from 1, in field order) whose hint the card shows,
/// decided by the renderer itself on the field's HTML.
fn kept_hints(text: &str) -> BTreeSet<u32> {
    let marked = mark(text);
    segment::kept_hints(&crate::marked_html(&marked.text), &marked.numbers)
}

/// `text` with each cloze as `[…]`, to list a card without its answers.
/// Never the hint: only a render can tell one from the end of an answer
/// (`std::io` in code), and a list can't wait for that. `cut`: the text is
/// only the start of its field, so a cloze still open at its end is blanked
/// too. In a whole field that is no cloze, and stays as text.
#[must_use]
pub fn blank_clozes(text: &str, cut: bool) -> Cow<'_, str> {
    let (clozes, open) = scan_all(text);
    let open = open.filter(|_| cut);
    if clozes.is_empty() && open.is_none() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for c in &clozes {
        out.push_str(&text[at..c.open_start]);
        out.push_str(BLANK);
        at = c.close_start + 2;
    }
    match open {
        Some(start) => {
            out.push_str(&text[at..start]);
            out.push_str(BLANK);
        }
        None => out.push_str(&text[at..]),
    }
    Cow::Owned(out)
}

/// `text` with each cloze as its answer, as a card shows it once answered:
/// its markers gone, and its hint where the card shows one. A sign that
/// would open a block once the marker before it is gone is escaped.
#[must_use]
pub fn fill_clozes(text: &str) -> Cow<'_, str> {
    let clozes = scan(text);
    if clozes.is_empty() {
        return Cow::Borrowed(text);
    }
    let kept = if clozes.iter().any(|c| c.hint.is_some()) { kept_hints(text) } else { BTreeSet::new() };
    let openers = line_openers(text);
    let mut out = String::with_capacity(text.len());
    let mut opened = Vec::new();
    let mut at = 0;
    for (c, occurrence) in clozes.iter().zip(1u32..) {
        out.push_str(&text[at..c.open_start]);
        if openers.contains(&Marker::Open(occurrence)) {
            opened.push(out.len());
        }
        let end = c.hint.filter(|_| kept.contains(&occurrence)).unwrap_or(c.close_start);
        out.push_str(&text[c.content_start..end]);
        at = c.close_start + 2;
        // Its line may break in the hint, which is gone now.
        if end == c.close_start && openers.contains(&Marker::Close(occurrence)) {
            opened.push(out.len());
        }
    }
    out.push_str(&text[at..]);
    Cow::Owned(escaped_where_shown(&out, &opened))
}

/// [`escaped_from`], but for the lines an answer has made code or HTML: a
/// `\` there shows as it is written.
fn escaped_where_shown(text: &str, starts: &[usize]) -> String {
    let escaped = escaped_from(text, starts.iter().map(|&start| (start, Shown::Read)));
    if escaped == text {
        return escaped;
    }
    let shown = lines_shown(&escaped);
    if shown.is_empty() {
        return escaped;
    }
    let bytes = text.as_bytes();
    let ends_line = |&i: &usize| bytes[i] == b'\n' || bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n');
    let (mut line, mut at) = (1, 0);
    let starts = starts.iter().map(|&start| {
        line += (at..start).filter(ends_line).count();
        at = start;
        (start, shown.get(&line).copied().unwrap_or(Shown::Read))
    });
    escaped_from(text, starts)
}

/// How a line of a field is shown.
#[derive(Clone, Copy)]
enum Shown {
    /// As Markdown.
    Read,
    /// As the edge of a block of code or the first line of one of HTML: its
    /// signs are its own, but indented it would be neither.
    Kept,
    /// As code or HTML, its indent too.
    AsWritten,
}

/// How the lines of `text`, from 1, in its blocks of code and of HTML are
/// shown.
fn lines_shown(text: &str) -> HashMap<usize, Shown> {
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, text, &markdown::options());
    let mut shown = HashMap::new();
    for node in root.descendants() {
        let node = node.data();
        let (first, last) = (node.sourcepos.start.line, node.sourcepos.end.line);
        match &node.value {
            NodeValue::HtmlBlock(_) => {
                shown.extend((first..=last).map(|line| (line, Shown::AsWritten)));
                shown.insert(first, Shown::Kept);
            }
            NodeValue::CodeBlock(code) => {
                shown.extend((first..=last).map(|line| (line, Shown::AsWritten)));
                if code.fenced {
                    shown.insert(first, Shown::Kept);
                    if code.closed {
                        shown.insert(last, Shown::Kept);
                    }
                }
            }
            _ => {}
        }
    }
    shown
}

/// `text` with the sign escaped that would open a block at each of `starts`,
/// which are in order and each start a line, by how it is shown. Spaces there
/// show nowhere but in code, and could make the line code.
fn escaped_from(text: &str, starts: impl Iterator<Item = (usize, Shown)>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, shown) in starts {
        if matches!(shown, Shown::AsWritten) {
            continue;
        }
        let line = &text[start..];
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        out.push_str(&text[at..start]);
        at = start + indent;
        if matches!(shown, Shown::Read)
            && let Some(sign) = block_marker(&text[at..]).map(|sign| at + sign)
        {
            out.push_str(&text[at..sign]);
            out.push('\\');
            at = sign;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The markers that lines of a paragraph start with, as the renderer reads
/// the field: none in code, maths or a table. A line in the middle of bold
/// text or a link starts there too.
fn line_openers(text: &str) -> HashSet<Marker> {
    let marked = mark(text);
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, &marked.text, &markdown::options());
    root.descendants()
        .filter(|node| match node.previous_sibling() {
            Some(before) => matches!(before.data().value, NodeValue::SoftBreak | NodeValue::LineBreak),
            None => node.parent().is_some_and(|p| matches!(p.data().value, NodeValue::Paragraph)),
        })
        .filter_map(|node| match &node.data().value {
            NodeValue::Text(text) => match next_marker(text)? {
                ("", first, _) => Some(first),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// How many times each cloze number occurs in a field.
pub(crate) fn cloze_counts(text: &str) -> BTreeMap<u16, usize> {
    let mut counts = BTreeMap::new();
    for c in scan(text) {
        *counts.entry(c.number.get()).or_insert(0) += 1;
    }
    counts
}

/// A field with its clozes marked.
pub(crate) struct Marked {
    pub(crate) text: String,
    /// Each occurrence's cloze number: occurrence `n` is `numbers[n - 1]`.
    pub(crate) numbers: Vec<u16>,
}

/// Swaps each cloze's markers for the sentinels, after neutralising any
/// sentinel already in the text.
pub(crate) fn mark(text: &str) -> Marked {
    let text = neutralise(text);
    let clozes = scan(&text);
    let mut out = String::with_capacity(text.len() + clozes.len() * 24);
    let mut at = 0;
    for (c, occurrence) in clozes.iter().zip((1..=u32::MAX).filter_map(NonZeroU32::new)) {
        out.push_str(&text[at..c.open_start]);
        push_unit(&mut out, OPEN, occurrence);
        match c.hint {
            Some(hint) => {
                out.push_str(&text[c.content_start..hint]);
                out.push(HINT);
                out.push_str(&text[hint + 2..c.close_start]);
            }
            None => out.push_str(&text[c.content_start..c.close_start]),
        }
        push_unit(&mut out, CLOSE, occurrence);
        at = c.close_start + 2;
    }
    out.push_str(&text[at..]);
    Marked { text: out, numbers: clozes.iter().map(|c| c.number.get()).collect() }
}

fn push_unit(out: &mut String, sentinel: char, occurrence: NonZeroU32) {
    out.push(sentinel);
    out.push_str(&occurrence.to_string());
    out.push(sentinel);
}

/// Replaces every sentinel in `text` with U+FFFD: typed ones, and numeric
/// character references to them (`&#x1D000;`, `&#118784;`, any case, any
/// leading zeros, with or without `;`), which comrak or the HTML parser would
/// otherwise decode into real sentinels.
fn neutralise(text: &str) -> Cow<'_, str> {
    if !text.contains(RESERVED) && !text.contains("&#") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(|c| c == '&' || RESERVED.contains(&c)) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(len) = sentinel_reference(rest) {
            out.push('\u{FFFD}');
            rest = &rest[len..];
        } else {
            let c = rest.chars().next().expect("found above");
            out.push(if c == '&' { c } else { '\u{FFFD}' });
            rest = &rest[c.len_utf8()..];
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// If `text` starts with a numeric character reference to a sentinel, its
/// length in bytes.
fn sentinel_reference(text: &str) -> Option<usize> {
    let body = text.strip_prefix("&#")?;
    let (digits, radix, prefix) = match body.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16, 3),
        None => (body, 10, 2),
    };
    let len = digits.bytes().take_while(|b| (*b as char).is_digit(radix)).count();
    if len == 0 {
        return None;
    }
    // Saturates, so a huge number is simply not a sentinel.
    let value = digits[..len]
        .chars()
        .fold(0u32, |v, d| v.saturating_mul(radix).saturating_add(d.to_digit(radix).unwrap_or(0)));
    let is_sentinel = char::from_u32(value).is_some_and(|c| RESERVED.contains(&c));
    let semicolon = usize::from(digits[len..].starts_with(';'));
    is_sentinel.then_some(prefix + len + semicolon)
}

/// One sentinel unit in rendered text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Marker {
    /// The opener of this occurrence.
    Open(u32),
    Hint,
    /// The close of this occurrence.
    Close(u32),
    /// A sentinel that isn't part of a well-formed unit: dropped, alone.
    Stray,
}

/// The next sentinel unit in `text`: the text before it, the unit, and the
/// text after it. Strict: OPEN and CLOSE count only as the sentinel, 1 to 10
/// ASCII digits (1 to `u32::MAX`), the same sentinel; anything else is a
/// `Stray` of one character, so a broken unit never swallows the text around
/// it.
pub(crate) fn next_marker(text: &str) -> Option<(&str, Marker, &str)> {
    let at = text.find(SENTINELS)?;
    let (before, rest) = text.split_at(at);
    let sentinel = rest.chars().next().expect("found above");
    let after = &rest[sentinel.len_utf8()..];
    if sentinel == HINT {
        return Some((before, Marker::Hint, after));
    }
    let digits = after.bytes().take(11).take_while(u8::is_ascii_digit).count();
    let unit = (1..=10)
        .contains(&digits)
        .then(|| after[..digits].parse::<NonZeroU32>().ok())
        .flatten()
        .filter(|_| after[digits..].starts_with(sentinel));
    match unit {
        Some(number) => {
            let marker =
                if sentinel == OPEN { Marker::Open(number.get()) } else { Marker::Close(number.get()) };
            Some((before, marker, &after[digits + sentinel.len_utf8()..]))
        }
        None => Some((before, Marker::Stray, after)),
    }
}

/// `text` with every sentinel unit removed and hint separators back as `::`.
pub(crate) fn strip(text: &str) -> Cow<'_, str> {
    if !text.contains(SENTINELS) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, marker, after)) = next_marker(rest) {
        out.push_str(before);
        if marker == Marker::Hint {
            out.push_str("::");
        }
        rest = after;
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Where one cloze sits in the text (byte offsets).
struct Found {
    number: NonZeroU16,
    /// Start of `{{cN::`.
    open_start: usize,
    /// Just after `{{cN::`.
    content_start: usize,
    /// Start of the last `::` inside the content, if any.
    hint: Option<usize>,
    /// Start of the closing `}}`.
    close_start: usize,
}

/// Finds every cloze in one pass. A cloze ends at the end of the first run
/// of two or more `}`; a new opener before that abandons the earlier one,
/// which stays as text (so nested clozes are never half-applied).
fn scan(text: &str) -> Vec<Found> {
    scan_all(text).0
}

/// [`scan`], and where the cloze still open at the end starts, if any.
fn scan_all(text: &str) -> (Vec<Found>, Option<usize>) {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut open: Option<(usize, usize, NonZeroU16)> = None;
    let mut i = 0;
    while let Some(step) = bytes[i..].iter().position(|&b| b == b'{' || b == b'}') {
        i += step;
        if let Some((content_start, number)) = opener(text, i) {
            open = Some((i, content_start, number));
            i = content_start;
        } else if bytes[i] == b'}' && bytes.get(i + 1) == Some(&b'}') {
            let run_end = i + bytes[i..].iter().take_while(|&&b| b == b'}').count();
            if let Some((open_start, content_start, number)) = open.take() {
                let close_start = run_end - 2;
                let hint = text[content_start..close_start].rfind("::").map(|h| content_start + h);
                found.push(Found { number, open_start, content_start, hint, close_start });
            }
            i = run_end;
        } else {
            i += 1;
        }
    }
    (found, open.map(|(start, ..)| start))
}

/// If an opener `{{c<n>::` with 1 <= n <= 65535 starts at `at`, where its
/// content starts and its number.
fn opener(text: &str, at: usize) -> Option<(usize, NonZeroU16)> {
    let rest = text[at..].strip_prefix("{{c")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let number = rest[..digits].parse::<NonZeroU16>().ok()?;
    rest[digits..].starts_with("::").then_some((at + 3 + digits + 2, number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filled_field_reads_as_the_answered_card() {
        assert_eq!(fill_clozes("no cloze"), "no cloze");
        assert_eq!(fill_clozes("The {{c1::heart::organ}} beats {{c2::often}}."), "The heart beats often.");
        // No hint in code: the `::` is the answer's own.
        assert_eq!(fill_clozes("`{{c1::std::io}}`"), "`std::io`");
        assert_eq!(fill_clozes("{{c1::a {{c2::b}} c}}"), "{{c1::a b c}}");
    }

    /// A card shows a cloze inside its line, whatever its answer starts with.
    #[test]
    fn an_answer_that_opens_its_line_opens_no_block() {
        for (field, filled) in [
            ("{{c1::>140}} is high", "\\>140 is high"),
            ("High:\n{{c1::>140}}", "High:\n\\>140"),
            ("Sign:\n{{c1::-}}", "Sign:\n\\-"),
            ("- {{c1::>5}}\n- {{c2::1945}}. End", "- \\>5\n- 1945\\. End"),
            ("> {{c1::# 1}}", "> \\# 1"),
            ("{{c1::- a}}\n{{c2::- b}}", "\\- a\n\\- b"),
            ("a {{c1::- b}}", "a - b"),
            ("```\n{{c1::- b}}\n```", "```\n- b\n```"),
            ("**High:\n{{c1::>140}}**", "**High:\n\\>140**"),
            ("*{{c1::- a}}*", "*- a*"),
            ("{{c1::a\n}}- b", "a\n\\- b"),
            ("{{c1::a\n}}{{c2::- b}}", "a\n\\- b"),
            ("x\n\n{{c1::    - a}}", "x\n\n\\- a"),
            // A line that breaks only inside a hint starts nowhere once it's gone.
            ("The {{c1::heart::organ\n}} beats", "The heart beats"),
            ("{{c1::19::digits\n}}45. The end", "1945\\. The end"),
            ("{{c1::::organ\n}} beats", "beats"),
            ("{{c1::\n- a\n- b}}", "\n- a\n- b"),
            ("| a |\n| - |\n| {{c1::- b}} |", "| a |\n| - |\n| - b |"),
        ] {
            assert_eq!(fill_clozes(field), filled);
        }
    }

    /// Code and HTML show a `\` as it is written.
    #[test]
    fn a_line_an_answer_makes_code_is_filled_as_written() {
        for (field, filled) in [
            ("{{c1::~~~}}\n{{c2::>5}}", "~~~\n>5"),
            ("{{c1::```}}\n{{c2::    - b}}\n{{c3::```}}\n{{c4::- c}}", "```\n    - b\n```\n\\- c"),
            ("a\r\n\r\n{{c1::~~~}}\r\n{{c2::>5}}", "a\r\n\r\n~~~\r\n>5"),
            ("- {{c1::~~~}}\n  {{c2::>5}}\n\n{{c3::>6}}", "- ~~~\n  >5\n\n\\>6"),
            ("> {{c1::~~~}}\n> {{c2::>5}}", "> ~~~\n> >5"),
            ("{{c1::<div>}}\n{{c2::>5}}", "<div>\n>5"),
            ("{{c1::<!-- a -->}}\n{{c2::>5}}", "<!-- a -->\n\\>5"),
            // A quote's fence ends with it, and one after an escaped sign opens nothing.
            ("> {{c1::~~~}}\n{{c2::>5}}", "> ~~~\n\\>5"),
            ("{{c1::- ~~~}}\n{{c2::>5}}", "\\- ~~~\n\\>5"),
            ("{{c1::text}}\n{{c2::>5}}", "text\n\\>5"),
            // An indent that would undo a fence or HTML goes; one in code stays.
            ("{{c1::~~~}}\n{{c2::    ~~~}}\n{{c3::>5}}", "~~~\n~~~\n\\>5"),
            ("{{c1::    ~~~}}\n{{c2::>5}}", "~~~\n>5"),
            ("a:\n{{c1::    <div>}}\n{{c2::>5}}", "a:\n<div>\n>5"),
            ("{{c1::    ~~~\nx = 1}}\n{{c2::# note}}\n{{c3::~~~}}", "~~~\nx = 1\n# note\n~~~"),
            ("{{c1::    ```}}\n{{c2::  - a}}", "```\n  - a"),
            ("  {{c1::   ```}}\n{{c2::>5}}", "  ```\n>5"),
            ("{{c1::<pre>def f():}}\n{{c2::    return 1}}\n</pre>", "<pre>def f():\n    return 1\n</pre>"),
        ] {
            assert_eq!(fill_clozes(field), filled, "{field:?}");
        }
    }

    fn numbers(text: &str) -> Vec<u16> {
        cloze_numbers(text).into_iter().map(NonZeroU16::get).collect()
    }

    /// The marked text, checking each occurrence's number.
    fn marked(text: &str, expected: &[u16]) -> String {
        let marked = mark(text);
        assert_eq!(marked.numbers, expected, "{text:?}");
        marked.text
    }

    #[test]
    fn simple_cloze_is_marked() {
        assert_eq!(
            marked("The {{c1::sun}} is hot.", &[1]),
            format!("The {OPEN}1{OPEN}sun{CLOSE}1{CLOSE} is hot.")
        );
    }

    #[test]
    fn hint_follows_the_last_separator() {
        assert_eq!(
            marked("{{c2::std::io::Read}}", &[2]),
            format!("{OPEN}1{OPEN}std::io{HINT}Read{CLOSE}1{CLOSE}")
        );
    }

    #[test]
    fn closing_run_keeps_braces() {
        assert_eq!(
            marked("{{c1::fn f() { x }}}", &[1]),
            format!("{OPEN}1{OPEN}fn f() {{ x }}{CLOSE}1{CLOSE}")
        );
        assert_eq!(numbers("{{c1::fn f() { x }}}"), [1]);
    }

    #[test]
    fn blanking_leaves_no_answer() {
        assert_eq!(blank_clozes("a {{c1::b}} c {{c2::d::e}}", false), "a [\u{2026}] c [\u{2026}]");
        assert_eq!(blank_clozes("{{c1::f() { x }}} y", false), "[\u{2026}] y");
        assert_eq!(blank_clozes("a {{c1::b}} {{c2::cut of", false), "a [\u{2026}] {{c2::cut of");
        assert_eq!(blank_clozes("a {{c1::b}} {{c2::cut of", true), "a [\u{2026}] [\u{2026}]");
        assert_eq!(blank_clozes("a {{c1::b}} c", true), "a [\u{2026}] c");
        assert!(matches!(blank_clozes("no { cloze }}", true), Cow::Borrowed(_)));
    }

    #[test]
    fn unclosed_is_text() {
        assert_eq!(numbers("{{c1::never closed"), Vec::<u16>::new());
        assert_eq!(marked("{{c1::never closed", &[]), "{{c1::never closed");
    }

    #[test]
    fn nested_outer_is_text() {
        assert_eq!(numbers("{{c1::a {{c2::b}} c}}"), [2]);
        assert_eq!(
            marked("{{c1::a {{c2::b}} c}}", &[2]),
            format!("{{{{c1::a {OPEN}1{OPEN}b{CLOSE}1{CLOSE} c}}}}")
        );
    }

    #[test]
    fn go_template_is_not_a_cloze() {
        assert_eq!(numbers("Hello {{.Name}} and {{ .Age }}"), Vec::<u16>::new());
        assert_eq!(marked("{{.Name}}", &[]), "{{.Name}}");
    }

    #[test]
    fn sentinels_in_input_are_replaced() {
        assert_eq!(marked(&format!("a{OPEN}b{HINT}c{CLOSE}d"), &[]), "a\u{FFFD}b\u{FFFD}c\u{FFFD}d");
    }

    #[test]
    fn number_limits() {
        assert_eq!(numbers("{{c0::a}} {{c65536::b}} {{c65535::c}} {{c99999999999999999999::d}}"), [65535]);
        assert_eq!(marked("{{c0::a}}", &[]), "{{c0::a}}");
    }

    #[test]
    fn malformed_openers_are_text() {
        for text in ["{{c::x}}", "{c1::x}", "{{c1:x}}", "{{ c1::x}}", "{{C1::x}}", "{{c1"] {
            assert_eq!(numbers(text), Vec::<u16>::new(), "{text:?}");
            assert_eq!(marked(text, &[]), text, "{text:?}");
        }
    }

    #[test]
    fn several_clozes_keep_their_order() {
        assert_eq!(numbers("{{c2::b}} then {{c1::a}} then {{c2::c::hint}}"), [1, 2]);
        assert_eq!(
            marked("{{c2::b}} then {{c1::a}} then {{c2::c::hint}}", &[2, 1, 2]),
            format!(
                "{OPEN}1{OPEN}b{CLOSE}1{CLOSE} then {OPEN}2{OPEN}a{CLOSE}2{CLOSE} then {OPEN}3{OPEN}c{HINT}hint{CLOSE}3{CLOSE}"
            )
        );
    }

    #[test]
    fn empty_answer_is_still_a_cloze() {
        assert_eq!(numbers("{{c1::}}"), [1]);
    }

    #[test]
    fn clozes_span_lines_and_multibyte_text() {
        assert_eq!(numbers("é{{c1::ü\n日本}}{{c2::🙂}}"), [1, 2]);
    }

    #[test]
    fn huge_input_is_marked_within_budget() {
        let text = "{{c1::x}} {{".repeat(100_000);
        let start = crate::timing::Stopwatch::now();
        assert_eq!(mark(&text).text.matches(CLOSE).count(), 200_000);
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn encoded_sentinels_are_neutralised() {
        for text in ["&#x1D000;", "&#X1d001", "&#118786;", "&#000118784", "&#x01D002;x"] {
            assert!(!mark(text).text.contains(RESERVED), "{text}");
            assert!(mark(text).text.contains('\u{FFFD}'), "{text}");
        }
        assert_eq!(marked("&#x41; &amp; &#", &[]), "&#x41; &amp; &#");
        assert_eq!(marked("&#99999999999999999999;", &[]), "&#99999999999999999999;");
    }

    #[test]
    fn markers_parse_strictly() {
        let unit = |s: char, n: &str| format!("{s}{n}{s}");
        assert_eq!(next_marker(&unit(OPEN, "7")).map(|m| m.1), Some(Marker::Open(7)));
        assert_eq!(next_marker(&unit(CLOSE, "65536")).map(|m| m.1), Some(Marker::Close(65_536)));
        assert_eq!(next_marker(&unit(OPEN, "4294967295")).map(|m| m.1), Some(Marker::Open(u32::MAX)));
        for bad in [
            unit(OPEN, ""),
            unit(OPEN, "0"),
            unit(OPEN, "4294967296"),
            unit(OPEN, "12345678901"),
            unit(OPEN, "a"),
            format!("{OPEN}12{CLOSE}"),
        ] {
            let (before, marker, after) = next_marker(&bad).unwrap();
            assert_eq!((before, marker), ("", Marker::Stray), "{bad:?}");
            assert_eq!(after.len(), bad.len() - OPEN.len_utf8(), "a stray drops one character: {bad:?}");
        }
    }

    #[test]
    fn strip_removes_units_and_restores_separators() {
        assert_eq!(strip(&mark("a {{c1::b::c}} d").text), "a b::c d");
        assert_eq!(strip(&format!("x{OPEN}y\"z")), "xy\"z");
    }
}
