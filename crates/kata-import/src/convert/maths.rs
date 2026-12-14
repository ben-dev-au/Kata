// SPDX-License-Identifier: AGPL-3.0-or-later
//! Maths and sounds, taken out of a field's HTML before it is parsed, so
//! nothing after touches them: Anki's `\(..\)`, `\[..\]`, `[$]..[/$]`,
//! `[$$]..[/$$]` and `[latex]..[/latex]` become `$..$` and `$$..$$`, kept
//! aside as placeholders and put back at the end. Sounds are removed.

use super::Changes;
use super::dom::Dom;

/// A placeholder's ends: private-use characters no field holds.
const OPEN: char = '\u{e000}';
const CLOSE: char = '\u{e001}';

/// What was kept aside, by placeholder number.
#[derive(Default)]
pub(crate) struct Kept(Vec<String>);

impl Kept {
    fn hold(&mut self, s: String) -> String {
        self.0.push(s);
        format!("{OPEN}{}{CLOSE}", self.0.len() - 1)
    }

    /// `text` with each placeholder put back.
    pub(crate) fn restore(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find(OPEN) {
            out.push_str(&rest[..at]);
            let after = &rest[at + OPEN.len_utf8()..];
            let Some(end) = after.find(CLOSE) else {
                out.push_str(&rest[at..]);
                return out;
            };
            match after[..end].parse::<usize>().ok().and_then(|i| self.0.get(i)) {
                Some(kept) => out.push_str(kept),
                None => out.push_str(&rest[at..at + OPEN.len_utf8() + end + CLOSE.len_utf8()]),
            }
            rest = &after[end + CLOSE.len_utf8()..];
        }
        out.push_str(rest);
        out
    }
}

/// Every `open ... close` in `s` (the shortest each time) through `make`.
fn replace_spans(s: &str, open: &str, close: &str, mut make: impl FnMut(&str) -> String) -> String {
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
        let Some(end) = tag_end(tag) else {
            text.push_str(tag);
            rest = "";
            break;
        };
        // `<>` is not a tag.
        if end == 1 {
            text.push('<');
            rest = &tag[1..];
            continue;
        }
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

/// The field with maths kept aside and sounds removed, counted in `changes`.
pub(crate) fn protect(html: &str, kept: &mut Kept, changes: &mut Changes) -> String {
    let mut s = html.to_string();
    for (open, close, fence) in [
        ("[$$]", "[/$$]", "$$"),
        ("[$]", "[/$]", "$"),
        ("[latex]", "[/latex]", "$$"),
        ("\\[", "\\]", "$$"),
        ("\\(", "\\)", "$"),
    ] {
        s = replace_spans(&s, open, close, |t| {
            changes.maths += 1;
            kept.hold(format!("{fence}{}{fence}", strip_tags(t).trim()))
        });
    }
    replace_spans(&s, "[sound:", "]", |name| {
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
        assert_eq!(kept.restore(&s), "a $x2$ and $$y$$ ");
        assert_eq!((changes.maths, changes.sounds), (2, 1));
        assert_eq!(strip_tags("a<br>b &amp; c<i>d</i>"), "a\nb & cd");
    }
}
