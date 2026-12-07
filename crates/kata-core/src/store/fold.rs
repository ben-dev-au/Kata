// SPDX-License-Identifier: AGPL-3.0-or-later
//! Matching text with case and accents ignored, as the search index does,
//! for the words the index doesn't take.

use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::is_combining_mark;

/// `text` lower-cased with its accents removed: `Café` and `cafe\u{301}`
/// both become `cafe`.
pub(super) fn fold(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

/// Whether `text` holds `word`, a folded word, with case and accents
/// ignored. Text that is all ASCII has no accents, so it is compared as
/// it is, without making a folded copy.
fn holds(text: &[u8], word: &str) -> bool {
    if text.is_ascii() {
        ascii_holds(text, word.as_bytes())
    } else {
        std::str::from_utf8(text).is_ok_and(|text| fold(text).contains(word))
    }
}

/// Whether `text` holds `word`, ASCII case ignored: each place the first
/// letter matches is checked further, which most places aren't.
fn ascii_holds(text: &[u8], word: &[u8]) -> bool {
    let Some((&first, rest)) = word.split_first() else { return true };
    let Some(last) = text.len().checked_sub(word.len()) else { return false };
    let (lower, upper) = (first.to_ascii_lowercase(), first.to_ascii_uppercase());
    text[..=last]
        .iter()
        .enumerate()
        .any(|(i, &b)| (b == lower || b == upper) && text[i + 1..i + word.len()].eq_ignore_ascii_case(rest))
}

/// Adds `kata_has(word, front, back, extra)` to `conn`: whether any of the
/// three fields holds `word`, which must already be folded.
pub(super) fn register(conn: &Connection) -> rusqlite::Result<()> {
    let flags =
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS;
    conn.create_scalar_function("kata_has", 4, flags, |ctx| {
        let text = |i| match ctx.get_raw(i) {
            ValueRef::Text(bytes) => bytes,
            _ => &[],
        };
        let Ok(word) = std::str::from_utf8(text(0)) else { return Ok(false) };
        Ok((1..4).any(|i| holds(text(i), word)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_drops_case_and_accents() {
        assert_eq!(fold("Café"), "cafe");
        assert_eq!(fold("CAFE\u{301}"), "cafe");
        assert_eq!(fold("e\u{301}e"), "ee");
        assert_eq!(fold("Ünïcödé"), "unicode");
    }

    #[test]
    fn holding_ignores_case_and_accents() {
        assert!(holds("Café au lait".as_bytes(), "cafe"));
        assert!(holds(b"CAFETERIA", "cafe"));
        assert!(holds(b"a cafe", "cafe"));
        assert!(holds(b"a_b%c", "_b%"));
        assert!(!holds(b"caf", "cafe"));
        assert!(!holds(b"cafx", "cafe"));
        assert!(holds(b"anything", ""));
        assert!(!holds(b"", "a"));
    }
}
