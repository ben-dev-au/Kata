// SPDX-License-Identifier: AGPL-3.0-or-later
//! Maths and sounds, taken out of a field's HTML before it is parsed, so
//! nothing after touches them: Anki's `\(..\)`, `\[..\]`, `[$]..[/$]`,
//! `[$$]..[/$$]` and `[latex]..[/latex]` become `$..$` and `$$..$$`, kept
//! aside as placeholders and put back at the end; in code they go back as
//! written. Sounds are removed.

use super::Changes;
use super::dom::Dom;

/// A placeholder's ends: noncharacters, which Unicode keeps for a
/// program's own use. Any a field holds become U+FFFD first ([`unmark`]).
const OPEN: char = '\u{fdd0}';
const CLOSE: char = '\u{fdd1}';
/// Opens a placeholder that goes back as written: one in code.
const AS_WRITTEN: char = '\u{fdd2}';

/// Whether `c` is a noncharacter from the block the importer's marks come
/// from, here and in `typed`.
fn is_marker(c: char) -> bool {
    matches!(c, '\u{fdd0}'..='\u{fdef}')
}

/// What was kept aside, by placeholder number: the maths as Markdown, and
/// as the field wrote it.
#[derive(Default)]
pub(crate) struct Kept(Vec<(String, String)>);

impl Kept {
    fn hold(&mut self, maths: &str, written: &str) -> String {
        // Maths found inside this maths goes back as the field wrote it.
        let (maths, written) = (self.written(maths), self.written(written));
        self.0.push((maths, written));
        format!("{OPEN}{}{CLOSE}", self.0.len() - 1)
    }

    /// `text` with each placeholder put back, maths counted in `maths`.
    pub(crate) fn restore(&self, text: &str, maths: &mut u32) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find([OPEN, AS_WRITTEN]) {
            out.push_str(&rest[..at]);
            let open = rest[at..].chars().next().unwrap_or(OPEN);
            let after = &rest[at + open.len_utf8()..];
            let Some(end) = after.find(CLOSE) else {
                out.push_str(&rest[at..]);
                return out;
            };
            match after[..end].parse::<usize>().ok().and_then(|i| self.0.get(i)) {
                Some((kept, _)) if open == OPEN => {
                    *maths += 1;
                    out.push_str(kept);
                }
                Some((_, written)) => out.push_str(written),
                None => out.push_str(&rest[at..at + open.len_utf8() + end + CLOSE.len_utf8()]),
            }
            rest = &after[end + CLOSE.len_utf8()..];
        }
        out.push_str(rest);
        out
    }
}

/// Code's text with its placeholders marked to go back as written.
fn as_written(code: &str) -> String {
    code.replace(OPEN, &AS_WRITTEN.to_string())
}

impl Kept {
    /// `text` with each placeholder put back as the field wrote it: code's
    /// text, whose backticks and fences are chosen for what it shows.
    pub(crate) fn written(&self, text: &str) -> String {
        if !text.contains([OPEN, AS_WRITTEN]) {
            return text.to_string();
        }
        self.restore(&as_written(text), &mut 0)
    }
}

/// `html` with each of the placeholders' characters it holds, written or as
/// a numeric reference, made U+FFFD, so only placeholders hold them.
pub(super) fn unmark(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(|c: char| c == '&' || is_marker(c)) {
        out.push_str(&rest[..at]);
        let c = rest[at..].chars().next().unwrap_or('&');
        rest = &rest[at + c.len_utf8()..];
        if c != '&' {
            out.push('\u{fffd}');
            continue;
        }
        let (skip, radix) = match rest.as_bytes() {
            [b'#', b'x' | b'X', ..] => (2, 16),
            [b'#', ..] => (1, 10),
            _ => (0, 0),
        };
        if radix > 0 {
            let digits = &rest[skip..];
            let digits =
                &digits[..digits.len() - digits.trim_start_matches(|d: char| d.is_digit(radix)).len()];
            let value = u32::from_str_radix(digits, radix).ok().and_then(char::from_u32);
            if value.is_some_and(is_marker) {
                out.push_str("&#xFFFD;");
                rest = &rest[skip + digits.len()..];
                rest = rest.strip_prefix(';').unwrap_or(rest);
                continue;
            }
        }
        out.push('&');
    }
    out.push_str(rest);
    out
}

/// Every `open ... close` in `s` (the shortest each time) through `make`.
pub(super) fn replace_spans(
    s: &str,
    open: &str,
    close: &str,
    mut make: impl FnMut(&str) -> String,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(open) {
        let inner = &rest[at + open.len()..];
        let Some(end) = inner.find(close) else { break };
        out.push_str(&rest[..at]);
        out.push_str(&make(&inner[..end]));
        rest = &inner[end + close.len()..];
    }
    out.push_str(rest);
    out
}

/// HTML as plain text: line breaks for `br`, tags dropped, entities read.
pub(crate) fn strip_tags(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        let tag = &rest[at..];
        // As in a browser, `<` opens a tag only before a letter, `/`, `!` or `?`.
        if !tag[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            text.push('<');
            rest = &tag[1..];
            continue;
        }
        let Some(end) = tag_end(tag) else {
            text.push_str(tag);
            rest = "";
            break;
        };
        let inside = tag[1..end].to_ascii_lowercase();
        if let Some(after) = inside.strip_prefix("br")
            && after.trim_start().trim_end_matches('/').is_empty()
            && after.matches('/').count() <= 1
        {
            text.push('\n');
        }
        rest = &tag[end + 1..];
    }
    text.push_str(rest);
    decode_entities(&text)
}

/// Where a tag (from its `<`) ends: its `>`, outside quoted attribute
/// values; at the first `>` when a quote is never closed.
pub(crate) fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    let mut after_equals = false;
    for (i, c) in tag.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '>' => return Some(i),
            '"' | '\'' if after_equals => quote = Some(c),
            _ => {}
        }
        if !c.is_whitespace() {
            after_equals = c == '=';
        }
    }
    tag.find('>')
}

/// `&amp;`, `&lt;`, `&#233;` and the like, read as a browser reads them;
/// a `<` stays as it is.
pub(crate) fn decode_entities(text: &str) -> String {
    // The parser also turns a carriage return into a line feed and a NUL
    // into U+FFFD, so only text with none of these skips it.
    if !text.contains(['&', '\r', '\0']) {
        return text.to_string();
    }
    // With no tags, the parse stays well within its budget.
    Dom::parse(&text.replace('<', "&lt;"))
        .map_or_else(|| text.to_string(), |dom| dom.text_content(dom.body(), false))
}

/// The field with maths kept aside and sounds removed, sounds counted in
/// `changes` (maths is counted as it is put back).
pub(crate) fn protect(html: &str, kept: &mut Kept, changes: &mut Changes) -> String {
    let mut s = unmark(html);
    for (open, close, fence) in [
        ("[$$]", "[/$$]", "$$"),
        ("[$]", "[/$]", "$"),
        ("[latex]", "[/latex]", "$$"),
        ("\\[", "\\]", "$$"),
        ("\\(", "\\)", "$"),
    ] {
        s = replace_spans(&s, open, close, |t| {
            kept.hold(
                &format!("{fence}{}{fence}", strip_tags(t).trim()),
                &strip_tags(&format!("{open}{t}{close}")),
            )
        });
    }
    without_sounds(&s, changes)
}

/// `html` without its sounds, counted in `changes`.
pub(super) fn without_sounds(html: &str, changes: &mut Changes) -> String {
    replace_spans(html, "[sound:", "]", |name| {
        if name.is_empty() {
            return "[sound:]".to_string();
        }
        changes.sounds += 1;
        String::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maths_is_kept_aside_and_put_back() {
        let (mut kept, mut changes) = (Kept::default(), Changes::default());
        let s = protect(r"a \(x<sup>2</sup>\) and \[y\] [sound:a.mp3]", &mut kept, &mut changes);
        assert!(!s.contains("sound"));
        let mut maths = 0;
        assert_eq!(kept.restore(&s, &mut maths), "a $x2$ and $$y$$ ");
        assert_eq!((maths, changes.sounds), (2, 1));
        assert_eq!(strip_tags("a<br>b &amp; c<i>d</i>"), "a\nb & cd");
    }
}
