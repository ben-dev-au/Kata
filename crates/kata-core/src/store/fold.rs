// SPDX-License-Identifier: AGPL-3.0-or-later
//! Matching text with case and accents ignored, as the search index does,
//! for the words the index doesn't take.

use std::cell::RefCell;

use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Whether the index drops the combining mark `c` (the trigram tokenizer's
/// `remove_diacritics 1`): SQLite's own list, a few marks between U+0300
/// and U+0331. Other marks (kana voicing, Indic vowel signs) are letters
/// of their words and stay.
const fn dropped(c: char) -> bool {
    const LOW: u32 = 0x0802_9FDF;
    const HIGH: u32 = 0x0003_61F8;
    match c as u32 {
        c @ 0x300..=0x31F => LOW & (1 << (c - 0x300)) != 0,
        c @ 0x320..=0x331 => HIGH & (1 << (c - 0x320)) != 0,
        _ => false,
    }
}

/// `c` lower-cased, when that is one character, as the index lower-cases.
fn lower(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// The letter the index folds a variant form to, for the few forms whose
/// lower case is not that letter.
const fn variant(c: char) -> Option<char> {
    Some(match c {
        // The micro sign, as the Greek mu.
        '\u{B5}' => '\u{3BC}',
        // The long s, and the long s with a dot.
        '\u{17F}' | '\u{1E9B}' => 's',
        // The a with a dot and a macron: the index keeps both marks.
        '\u{1E0}' | '\u{1E1}' => '\u{1E1}',
        // The iota written under or beside a letter, as iota.
        '\u{345}' | '\u{1FBE}' => '\u{3B9}',
        // Final sigma, and the Greek letters' symbol forms.
        '\u{3C2}' => '\u{3C3}',
        '\u{3D0}' => '\u{3B2}',
        '\u{3D1}' => '\u{3B8}',
        '\u{3D5}' => '\u{3C6}',
        '\u{3D6}' => '\u{3C0}',
        '\u{3F0}' => '\u{3BA}',
        '\u{3F1}' => '\u{3C1}',
        '\u{3F5}' => '\u{3B5}',
        _ => return None,
    })
}

/// Push `c` folded onto `out`: lower-cased, and if it is a letter with
/// marks the index drops (`é`), its letter alone.
fn push_folded(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    if dropped(c) {
        return;
    }
    if let Some(letter) = variant(c) {
        out.push(letter);
        return;
    }
    // Only Latin letters lose their marks, and all of them are in these
    // blocks (and the Angstrom sign); the comparison with the index below
    // checks every character. Looking nothing up for the rest (Hangul,
    // kana, CJK) keeps a scan of their text quick.
    if !matches!(c, '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}' | '\u{212B}') {
        out.push(lower(c));
        return;
    }
    let mut parts = ['\0'; 4];
    let mut count = 0;
    let mut drops = false;
    decompose_canonical(c, |part| {
        drops |= dropped(part);
        if count < parts.len() {
            parts[count] = part;
        }
        count += 1;
    });
    // Only a Latin letter whose every mark is dropped loses them (`ǘ` is
    // `u`). Others stay whole: `й` is a letter of its own in Russian, and
    // the index keeps Greek with its breathings, and a mark it keeps.
    let all_dropped =
        count <= parts.len() && parts[0].is_ascii_alphabetic() && parts[1..count].iter().all(|p| dropped(*p));
    if drops && all_dropped {
        out.push(lower(parts[0]));
    } else {
        out.push(lower(c));
    }
}

/// `text` folded into `out` (cleared first): `Café` and `cafe\u{301}` both
/// become `cafe`.
fn fold_into(text: &str, out: &mut String) {
    out.clear();
    for c in text.chars() {
        push_folded(c, out);
    }
}

/// `text` lower-cased with the accents the index ignores removed.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold_into(text, &mut out);
    out
}

thread_local! {
    /// The folded copy of the field being checked, reused row after row.
    static FOLDED: RefCell<String> = const { RefCell::new(String::new()) };
}

/// A folded word to look for, prepared once per search rather than once
/// per field.
struct Word {
    folded: String,
    /// Finds the word's bytes as they are.
    finder: memchr::memmem::Finder<'static>,
    /// Whether no letter of the word is one another letter folds into,
    /// besides ASCII ones: true for Chinese, Japanese, Korean and digits.
    plain: bool,
    /// Whether the word has an ASCII letter, whose case is ignored.
    cased: bool,
}

impl Word {
    fn new(folded: &str) -> Self {
        Word {
            folded: folded.to_owned(),
            finder: memchr::memmem::Finder::new(folded.as_bytes()).into_owned(),
            plain: folded.chars().all(|c| c.is_ascii() || !(c.is_lowercase() || c.is_uppercase())),
            cased: folded.bytes().any(|b| b.is_ascii_alphabetic()),
        }
    }

    /// Whether `text` holds this word, with case and accents ignored.
    /// Most text needs no folded copy: when it holds nothing that loses a
    /// mark and the word is plain, comparing bytes (ASCII case ignored)
    /// gives the same answer.
    fn in_text(&self, text: &[u8]) -> bool {
        let needs_folding = !text.is_ascii() && (!self.plain || has_marks(text));
        if !needs_folding {
            return if self.cased {
                ascii_holds(text, self.folded.as_bytes())
            } else {
                self.finder.find(text).is_some()
            };
        }
        let Ok(text) = std::str::from_utf8(text) else { return false };
        FOLDED.with_borrow_mut(|folded| {
            fold_into(text, folded);
            self.finder.find(folded.as_bytes()).is_some()
        })
    }
}

/// Whether `text` holds `word`, a folded word, with case and accents ignored.
#[cfg(test)]
fn holds(text: &[u8], word: &str) -> bool {
    Word::new(word).in_text(text)
}

/// Whether UTF-8 `text` holds a character that loses marks when folded:
/// one from U+00C0 to U+024F (lead bytes C3 to C9), a mark from U+0300
/// (CC, CD), one from U+1E00 to U+1EFF (E1 B8 to E1 BB) or the Angstrom
/// sign (E2 84 AB). It may also say so for text that only needs lower-
/// casing (a Kelvin sign, IPA letters), which is then folded in full.
fn has_marks(text: &[u8]) -> bool {
    // Few texts have any of these lead bytes, and a branch-free pass over
    // a chunk finds that quickly; only a chunk that has one is looked at
    // byte by byte.
    const CHUNK: usize = 64;
    let lead = |b: u8| (b.wrapping_sub(0xC3) <= 0x0A) | (b.wrapping_sub(0xE1) <= 1);
    text.chunks(CHUNK).enumerate().any(|(n, chunk)| {
        chunk.iter().fold(false, |any, &b| any | lead(b))
            && (n * CHUNK..n * CHUNK + chunk.len()).any(|i| match text[i] {
                0xC3..=0xC9 | 0xCC | 0xCD => true,
                0xE1 => matches!(text.get(i + 1), Some(0xB8..=0xBB)),
                0xE2 => text.get(i + 1) == Some(&0x84),
                _ => false,
            })
    })
}

/// Whether `text` holds `word`, ASCII case ignored: each place the first
/// letter matches is checked further, which most places aren't.
fn ascii_holds(text: &[u8], word: &[u8]) -> bool {
    let Some((&first, rest)) = word.split_first() else { return true };
    let Some(last) = text.len().checked_sub(word.len()) else { return false };
    memchr::memchr2_iter(first.to_ascii_lowercase(), first.to_ascii_uppercase(), &text[..=last])
        .any(|i| text[i + 1..i + word.len()].eq_ignore_ascii_case(rest))
}

/// A name's place in a sorted list: every combining mark dropped and the
/// rest lower-cased, so `Ébène` sorts by `e`, not after `z`. Simpler than
/// search's folding, so the made-up core can key its lists the same way.
pub(crate) fn sort_key(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase()
}

/// `text` in lower case letter by letter, the same wherever a letter
/// stands: Greek's final sigma is σ, as `Σ` lowers alone. Field and tag
/// matching put both the text and the pattern through it, so a wildcard
/// beside a letter can't change how it lowers.
pub fn lower_text(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).map(|c| if c == 'ς' { 'σ' } else { c }).collect()
}

/// Adds `kata_has(word, front, back, extra)` to `conn`: whether any of the
/// three fields holds `word`, which must already be folded;
/// `kata_sort_key(name)`, [`sort_key`]; and `kata_lower(text)`, its
/// [`lower_text`] case in full Unicode, which SQLite's own `lower` and `LIKE` keep
/// to A to Z (NULL stays NULL in both).
pub(super) fn register(conn: &Connection) -> rusqlite::Result<()> {
    let flags =
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS;
    conn.create_scalar_function("kata_sort_key", 1, flags, |ctx| {
        Ok(match ctx.get_raw(0) {
            ValueRef::Text(bytes) => Some(sort_key(&String::from_utf8_lossy(bytes))),
            _ => None,
        })
    })?;
    conn.create_scalar_function("kata_lower", 1, flags, |ctx| {
        Ok(match ctx.get_raw(0) {
            ValueRef::Text(bytes) => Some(lower_text(&String::from_utf8_lossy(bytes))),
            _ => None,
        })
    })?;
    conn.create_scalar_function("kata_picture_words", 1, flags, |ctx| {
        Ok(match ctx.get_raw(0) {
            ValueRef::Text(bytes) => {
                Some(kata_render::Picture::read(&String::from_utf8_lossy(bytes)).words())
            }
            _ => None,
        })
    })?;
    conn.create_scalar_function("kata_has", 4, flags, |ctx| {
        let text = |i| match ctx.get_raw(i) {
            ValueRef::Text(bytes) => bytes,
            _ => &[],
        };
        // The word is the same for every row, so SQLite keeps it prepared.
        let word = ctx.get_or_create_aux(0, |word| -> Result<Word, &'static str> {
            word.as_str().map(Word::new).map_err(|_| "kata_has: the word isn't text")
        })?;
        Ok((1..4).any(|i| word.in_text(text(i))))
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
        assert_eq!(fold("한국"), "한국");
        assert_eq!(fold("が"), "が");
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
        assert!(!holds("각".as_bytes(), "가"));
        // Text that needs folding is folded, even for a word that doesn't.
        assert!(holds("Ünï 日本".as_bytes(), "un"));
        assert!(holds("e\u{301}x 日本".as_bytes(), "ex"));
        assert!(holds("ДОМ 日本".as_bytes(), "дом"));
        assert!(holds("日本語".as_bytes(), "本語"));
        assert!(!holds("日本語".as_bytes(), "本日"));
        // A mark at the edge of a 64-byte chunk is still seen.
        let edge = format!("{}e\u{301}x", "日".repeat(21));
        assert_eq!(edge.find('e'), Some(63));
        assert!(holds(edge.as_bytes(), "ex"));
        assert!(holds(format!("{}É", "日".repeat(21)).as_bytes(), "e"));
    }

    /// Every character of the Basic Multilingual Plane folds to the same
    /// length as the index folds it, so a word goes to the index exactly
    /// when the index can find it; and every accented Latin letter folds
    /// to the same text, as does every variant form the index maps to its
    /// letter (`ς` to `σ`). Elsewhere this folds more, never less: it lower-
    /// cases scripts newer than SQLite's case table.
    #[test]
    fn folding_agrees_with_the_index() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE VIRTUAL TABLE t USING fts5(x, tokenize = 'trigram case_sensitive 0 remove_diacritics 1');
             CREATE VIRTUAL TABLE v USING fts5vocab(t, 'instance');",
        )
        .unwrap();
        let chars: Vec<char> = (1..=0xFFFF).filter_map(char::from_u32).collect();
        {
            let mut insert = conn.prepare("INSERT INTO t (rowid, x) VALUES (?1, ?2)").unwrap();
            for &c in &chars {
                // Two letters before it, so each makes one three-character piece.
                insert.execute(rusqlite::params![u32::from(c), format!("qq{c}")]).unwrap();
            }
        }
        let mut index = std::collections::HashMap::new();
        let mut terms = conn.prepare("SELECT doc, term FROM v").unwrap();
        for row in terms.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?))).unwrap() {
            let (doc, term) = row.unwrap();
            index.insert(doc, term.chars().skip(2).collect::<String>());
        }
        let latin = |c: char| matches!(c, '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}');
        let mut wrong = Vec::new();
        for &c in &chars {
            let theirs = index.get(&u32::from(c)).cloned().unwrap_or_default();
            let ours = fold(&c.to_string());
            let same_length = ours.chars().count() == theirs.chars().count();
            if !same_length || ((latin(c) || variant(c).is_some()) && ours != theirs) {
                wrong.push(format!("U+{:04X} index {theirs:?} ours {ours:?}", u32::from(c)));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }
}
