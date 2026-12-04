// SPDX-License-Identifier: AGPL-3.0-or-later
//! Finding clozes: `{{c1::answer}}` and `{{c1::answer::hint}}`.
//!
//! One scanner serves both the prompts a card asks and how it renders, so the
//! two always agree.

use std::collections::BTreeSet;
use std::num::NonZeroU16;

/// Stands in for a cloze's opening `{{cN::` while the text is rendered.
#[cfg_attr(not(test), expect(dead_code, reason = "used by the cloze rendering pass"))]
pub(crate) const OPEN: char = '\u{E000}';
/// Stands in for the last `::` inside a cloze (where a hint would start).
#[cfg_attr(not(test), expect(dead_code, reason = "used by the cloze rendering pass"))]
pub(crate) const HINT: char = '\u{E001}';
/// Stands in for a cloze's closing `}}`.
#[cfg_attr(not(test), expect(dead_code, reason = "used by the cloze rendering pass"))]
pub(crate) const CLOSE: char = '\u{E002}';

/// Text with each cloze's markers swapped for sentinels.
#[cfg_attr(not(test), expect(dead_code, reason = "used by the cloze rendering pass"))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Marked {
    pub(crate) text: String,
    /// The number of each `OPEN`, in order.
    pub(crate) numbers: Vec<NonZeroU16>,
}

/// The cloze numbers a field asks, sorted and unique.
#[must_use]
pub fn cloze_numbers(text: &str) -> BTreeSet<NonZeroU16> {
    scan(text).into_iter().map(|c| c.number).collect()
}

/// Swaps each cloze's markers for the sentinels. Any sentinel characters
/// already in the text become U+FFFD first, so only real clozes carry them.
#[cfg_attr(not(test), expect(dead_code, reason = "used by the cloze rendering pass"))]
pub(crate) fn mark(text: &str) -> Marked {
    let clean: String;
    let text = if text.contains([OPEN, HINT, CLOSE]) {
        clean = text.replace([OPEN, HINT, CLOSE], "\u{FFFD}");
        &clean
    } else {
        text
    };
    let clozes = scan(text);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for c in &clozes {
        out.push_str(&text[at..c.open_start]);
        out.push(OPEN);
        match c.hint {
            Some(hint) => {
                out.push_str(&text[c.content_start..hint]);
                out.push(HINT);
                out.push_str(&text[hint + 2..c.close_start]);
            }
            None => out.push_str(&text[c.content_start..c.close_start]),
        }
        out.push(CLOSE);
        at = c.close_start + 2;
    }
    out.push_str(&text[at..]);
    Marked { text: out, numbers: clozes.iter().map(|c| c.number).collect() }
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
    found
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

    fn n(v: u16) -> NonZeroU16 {
        NonZeroU16::new(v).unwrap()
    }

    fn numbers(text: &str) -> Vec<u16> {
        cloze_numbers(text).into_iter().map(NonZeroU16::get).collect()
    }

    #[test]
    fn simple_cloze_is_marked() {
        let m = mark("The {{c1::sun}} is hot.");
        assert_eq!(m.text, format!("The {OPEN}sun{CLOSE} is hot."));
        assert_eq!(m.numbers, [n(1)]);
    }

    #[test]
    fn hint_follows_the_last_separator() {
        let m = mark("{{c2::std::io::Read}}");
        assert_eq!(m.text, format!("{OPEN}std::io{HINT}Read{CLOSE}"));
        assert_eq!(m.numbers, [n(2)]);
    }

    #[test]
    fn closing_run_keeps_braces() {
        let m = mark("{{c1::fn f() { x }}}");
        assert_eq!(m.text, format!("{OPEN}fn f() {{ x }}{CLOSE}"));
        assert_eq!(numbers("{{c1::fn f() { x }}}"), [1]);
    }

    #[test]
    fn unclosed_is_text() {
        assert_eq!(numbers("{{c1::never closed"), Vec::<u16>::new());
        assert_eq!(mark("{{c1::never closed").text, "{{c1::never closed");
    }

    #[test]
    fn nested_outer_is_text() {
        assert_eq!(numbers("{{c1::a {{c2::b}} c}}"), [2]);
        assert_eq!(mark("{{c1::a {{c2::b}} c}}").text, format!("{{{{c1::a {OPEN}b{CLOSE} c}}}}"));
    }

    #[test]
    fn go_template_is_not_a_cloze() {
        assert_eq!(numbers("Hello {{.Name}} and {{ .Age }}"), Vec::<u16>::new());
        assert_eq!(mark("{{.Name}}").text, "{{.Name}}");
    }

    #[test]
    fn sentinels_in_input_are_replaced() {
        let m = mark("a\u{E000}b\u{E001}c\u{E002}d");
        assert_eq!(m.text, "a\u{FFFD}b\u{FFFD}c\u{FFFD}d");
        assert_eq!(m.numbers, []);
    }

    #[test]
    fn number_limits() {
        assert_eq!(numbers("{{c0::a}} {{c65536::b}} {{c65535::c}} {{c99999999999999999999::d}}"), [65535]);
        assert_eq!(mark("{{c0::a}}").text, "{{c0::a}}");
    }

    #[test]
    fn malformed_openers_are_text() {
        for text in ["{{c::x}}", "{c1::x}", "{{c1:x}}", "{{ c1::x}}", "{{C1::x}}", "{{c1"] {
            assert_eq!(numbers(text), Vec::<u16>::new(), "{text:?}");
            assert_eq!(mark(text).text, text, "{text:?}");
        }
    }

    #[test]
    fn several_clozes_keep_their_order() {
        let m = mark("{{c2::b}} then {{c1::a}} then {{c2::c::hint}}");
        assert_eq!(m.numbers, [n(2), n(1), n(2)]);
        assert_eq!(numbers("{{c2::b}} then {{c1::a}} then {{c2::c::hint}}"), [1, 2]);
        assert_eq!(m.text, format!("{OPEN}b{CLOSE} then {OPEN}a{CLOSE} then {OPEN}c{HINT}hint{CLOSE}"));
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
    fn huge_input_is_linear() {
        let text = "{{c1::x}} {{".repeat(100_000);
        let start = std::time::Instant::now();
        assert_eq!(mark(&text).numbers.len(), 100_000);
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
    }
}
