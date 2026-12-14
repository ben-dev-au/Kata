// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text rules the converter shares: what counts as white space (as the
//! browser's script engine counts it, so output matches the prototype's),
//! escaping text so Markdown reads it as text, and link addresses.

use std::fmt::Write;

/// White space as JavaScript's `\s` and `trim` see it.
pub(crate) fn space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

fn line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(space)
}

/// Each run of white space as one space.
pub(crate) fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// `s` split into its leading space, the rest, and its trailing space.
pub(crate) fn split_space(s: &str) -> (&str, &str, &str) {
    let core = s.trim_start_matches(space);
    let lead = &s[..s.len() - core.len()];
    let mid = core.trim_end_matches(space);
    (lead, mid, &core[mid.len()..])
}

/// `s` inside `open` and `close`, its outer space kept outside them; empty
/// or blank text stays as it is.
pub(crate) fn wrap(s: &str, open: &str, close: &str) -> String {
    let (lead, mid, trail) = split_space(s);
    if mid.is_empty() { s.to_string() } else { format!("{lead}{open}{mid}{close}{trail}") }
}

/// Text escaped so Markdown shows it as written: backslashes, `*`, `` ` ``,
/// `<` and `[` (so no link or footnote begins); every `~`, so none strikes
/// through; an `_` that could open or close emphasis; a `$` that could open
/// maths; and a list, heading or quote marker starting a line. A web
/// address keeps its `_` and `~` as written: Markdown links it whole, and
/// a backslash there would show and break the link.
pub(crate) fn escape(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let in_url = urls(&c);
    let mut first = String::with_capacity(text.len() + 8);
    let mut at = 0;
    for (i, &ch) in c.iter().enumerate() {
        if matches!(ch, '\\' | '*' | '`' | '<' | '[')
            || (ch == '&' && entity_like(&text[at + 1..]))
            || (ch == '~' && !in_url[i])
        {
            first.push('\\');
        }
        first.push(ch);
        at += ch.len_utf8();
    }
    let s: Vec<char> = first.chars().collect();
    let in_url = urls(&s);
    let mut second = String::with_capacity(first.len() + 8);
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        // Inside a word (`snake_case`) an `_` can't open or close emphasis;
        // anywhere else (`__init__`) it might.
        let in_word = |at: Option<usize>| at.and_then(|k| s.get(k)).is_some_and(|x| x.is_alphanumeric());
        if c == '_' && !in_url[i] && !(in_word(i.checked_sub(1)) && in_word(Some(i + 1))) {
            second.push_str("\\_");
        } else if c == '$' && s.get(i + 1).is_some_and(|&n| !space(n)) {
            second.push_str("\\$");
        } else {
            second.push(c);
        }
        i += 1;
    }
    escape_markers(&second)
}

/// Which characters are part of a web address Markdown links by itself:
/// from `http://`, `https://` or `www.` at a word's start to the next space.
fn urls(c: &[char]) -> Vec<bool> {
    let mut marks = vec![false; c.len()];
    let mut inside = false;
    for i in 0..c.len() {
        if space(c[i]) {
            inside = false;
        } else if !inside && (i == 0 || space(c[i - 1]) || c[i - 1] == '(') {
            let starts = |p: &str| c[i..].iter().take(p.len()).copied().eq(p.chars());
            inside = starts("http://") || starts("https://") || starts("www.");
        }
        marks[i] = inside;
    }
    marks
}

/// Whether text after an `&` reads as a character reference (`lt;`,
/// `#60;`, `#x3c;`), which Markdown would turn into its character.
fn entity_like(after: &str) -> bool {
    let b = after.as_bytes();
    let (digits, start): (fn(&u8) -> bool, usize) = match b {
        [b'#', b'x' | b'X', ..] => (u8::is_ascii_hexdigit, 2),
        [b'#', ..] => (u8::is_ascii_digit, 1),
        _ => (u8::is_ascii_alphanumeric, 0),
    };
    let body = b[start..].iter().take(32).take_while(|c| digits(c)).count();
    body > 0 && b.get(start + body) == Some(&b';') && (start > 0 || b[0].is_ascii_alphabetic())
}

/// A list, heading or quote marker at a line's start, escaped.
fn escape_markers(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 4);
    let mut i = 0;
    let mut line_start = true;
    while i < c.len() {
        if !line_start {
            line_start = line_end(c[i]);
            out.push(c[i]);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < c.len() && space(c[j]) {
            j += 1;
        }
        // A line of only `-` or `=` would underline the line above into a
        // heading. (A `~~~` fence can't open: its tildes are escaped.)
        let line_end_at = c[j..].iter().position(|&x| line_end(x)).map_or(c.len(), |p| j + p);
        let only = |m: char| c[j..line_end_at].iter().all(|&x| x == m || space(x));
        if j < line_end_at && ((c[j] == '-' && only('-')) || (c[j] == '=' && only('='))) {
            out.extend(&c[i..j]);
            out.push('\\');
            i = j;
            line_start = false;
            continue;
        }
        let mut digits = j;
        while digits < c.len() && c[digits].is_ascii_digit() {
            digits += 1;
        }
        let marker = if j < c.len() && "#>+-".contains(c[j]) {
            Some((j + 1, false))
        } else if digits > j && c.get(digits) == Some(&'.') {
            Some((digits + 1, true))
        } else {
            None
        };
        match marker {
            Some((end, numbered)) if c.get(end).is_some_and(|&w| space(w)) => {
                out.extend(&c[i..j]);
                if numbered {
                    out.extend(&c[j..end - 1]);
                    out.push_str("\\.");
                } else {
                    out.push('\\');
                    out.push(c[j]);
                }
                out.push(c[end]);
                line_start = line_end(c[end]);
                i = end + 1;
            }
            _ => {
                // Every line start inside this run of space fails alike.
                out.extend(&c[i..j]);
                line_start = false;
                i = j;
            }
        }
    }
    out
}

/// A name as JavaScript's `encodeURI` writes it, except that a name
/// starting `inline:` has that colon escaped, so it never reads as an image
/// written into the field (`inline:<n>`).
pub(crate) fn encode_uri(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "-_.!~*'();,/?:@&=+$#".contains(c) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    match out.strip_prefix("inline:") {
        Some(rest) => format!("inline%3A{rest}"),
        None => out,
    }
}

/// An address read as JavaScript's `decodeURIComponent` reads it; `None`
/// where that would fail.
pub(crate) fn decode_uri_component(s: &str) -> Option<String> {
    if !s.contains('%') {
        return Some(s.to_string());
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()))?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_as_the_prototype_escapes_it() {
        assert_eq!(escape("a*b `c` <d> \\"), "a\\*b \\`c\\` \\<d> \\\\");
        assert_eq!(escape("_x snake_case y_ (_z"), "\\_x snake_case y\\_ (\\_z");
        assert_eq!(escape("costs $5, $ 6"), "costs \\$5, $ 6");
        assert_eq!(escape("- a"), "\\- a");
        assert_eq!(escape("12. b"), "12\\. b");
        assert_eq!(escape("#tag"), "#tag");
        assert_eq!(collapse("a \n\t b\u{a0}c"), "a b c");
        assert_eq!(wrap("  x ", "**", "**"), "  **x** ");
        assert_eq!(encode_uri("a b/ü.png"), "a%20b/%C3%BC.png");
        assert_eq!(decode_uri_component("a%20b").as_deref(), Some("a b"));
        assert_eq!(decode_uri_component("100%"), None);
    }
}
