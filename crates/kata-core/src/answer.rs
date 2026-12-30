// SPDX-License-Identifier: AGPL-3.0-or-later
//! A prompt's answer as plain text, and whether a typed answer matches it.

use kata_render::{ClozeAnswer, Picture, Plain, cloze_answers, plain_text};
use unicode_normalization::UnicodeNormalization as _;

use crate::ids::PromptKey;
use crate::model::CardKind;
use crate::store::fold::fold;

/// The most characters a short answer has: longer ones aren't asked in
/// typed answer, multiple choice or match.
pub const ANSWER_CHARS: usize = 60;

/// A field longer than this isn't read for a short answer at all.
const MAX_FIELD_BYTES: usize = 4_096;

/// What a prompt asks for, as a person would type or pick it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Answer {
    pub text: String,
    /// Whether the answer is code (written in backticks): it must then be
    /// typed exactly.
    pub code: bool,
}

/// Whether accents count when a typed answer is checked.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accents {
    #[default]
    Count,
    /// Ignored as search ignores them: `cafe` is `café`.
    Ignore,
}

/// The plain answer to prompt `key` of a card: the other side, or a
/// cloze's hidden text (each place it is hidden, in order), or the name of a
/// picture's box. `None` when
/// the card doesn't ask `key`, or the answer isn't one line of at most
/// [`ANSWER_CHARS`] characters once its Markdown is removed.
#[must_use]
pub fn answer_of(kind: CardKind, key: PromptKey, front: &str, back: &str) -> Option<Answer> {
    let fields = match (kind, key) {
        (
            CardKind::Basic | CardKind::Typed | CardKind::MultipleChoice | CardKind::Reversed,
            PromptKey::Front,
        ) => {
            vec![back]
        }
        (CardKind::Reversed, PromptKey::Back) => vec![front],
        (CardKind::Cloze, PromptKey::Cloze(n)) => return cloze_answer(&cloze_answers(front, n)),
        (CardKind::Picture, PromptKey::Cloze(n)) => return named(&Picture::read(front).names(n)),
        _ => return None,
    };
    short_answer(&fields)
}

/// The plain answer that a cloze's `places` make, joined with " … ", each
/// read as the card shows it: in code sign for sign, and inside a line, where
/// `> 5` is no quote.
pub(crate) fn cloze_answer(places: &[ClozeAnswer<'_>]) -> Option<Answer> {
    short(places, |place| &place.text, ClozeAnswer::plain)
}

/// The plain answer `fields` make, if it is short enough to ask and can be
/// typed.
pub(crate) fn short_answer(fields: &[&str]) -> Option<Answer> {
    short(fields, |field| field, |field| plain_text(field))
}

/// The answer `sources` make together, each with its text and that text as
/// plain text, if it is short enough to ask and can be typed.
fn short<T>(sources: &[T], text: impl Fn(&T) -> &str, plain: impl Fn(&T) -> Plain) -> Option<Answer> {
    if sources.is_empty() || sources.iter().any(|s| text(s).len() > MAX_FIELD_BYTES) {
        return None;
    }
    let parts: Vec<_> = sources.iter().map(plain).collect();
    if parts.iter().any(|p| p.text.is_empty()) {
        return None;
    }
    let code = parts.len() == 1 && parts[0].code;
    asked(&parts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), code)
}

/// The answer the names of a picture's boxes make: words as written, never
/// Markdown.
pub(crate) fn named(names: &[&str]) -> Option<Answer> {
    asked(names, false)
}

/// The answer `parts` make together, if it can be asked for.
fn asked(parts: &[&str], code: bool) -> Option<Answer> {
    let answer = Answer { text: parts.join(" \u{2026} "), code };
    // A short line that leaves something to type once a final full stop is
    // let off.
    let fits = !answer.text.contains('\n') && answer.text.chars().count() <= ANSWER_CHARS;
    (fits && !answer_key(&answer).is_empty()).then_some(answer)
}

/// Whether `given` is the answer `expected`. Capitals, spaces between and
/// around words, one final full stop, and curly against straight quotes
/// don't matter; accents do unless `accents` is `Ignore`. Code must be
/// typed exactly, but for spaces around it and its backticks. Nothing
/// typed is never right.
#[must_use]
pub fn typed_matches(expected: &Answer, given: &str, accents: Accents) -> bool {
    if expected.code {
        let given = given.trim();
        let given = given.strip_prefix('`').and_then(|g| g.strip_suffix('`')).map_or(given, str::trim);
        return !given.is_empty() && given == expected.text;
    }
    let expected = normalised(&expected.text, accents);
    !expected.is_empty() && expected == normalised(given, accents)
}

/// What two answers are compared by when telling options apart: answers
/// with the same key would read as the same answer.
pub(crate) fn answer_key(answer: &Answer) -> String {
    if answer.code { answer.text.clone() } else { normalised(&answer.text, Accents::Count) }
}

/// `text` as typed answers are compared.
fn normalised(text: &str, accents: Accents) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.nfc() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => out.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => out.push('"'),
            '\u{2026}' => out.push_str("..."),
            // An emoji's text or picture form is the same answer.
            '\u{FE0E}' | '\u{FE0F}' => {}
            c => out.extend(c.to_lowercase()),
        }
    }
    if accents == Accents::Ignore {
        out = fold(&out);
    }
    let mut words = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.ends_with('.') {
        words.pop();
    }
    words.trim_end().to_owned()
}
