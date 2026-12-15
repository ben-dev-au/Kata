// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rule for a name the user types for a deck or collection. Names from
//! other devices are taken as they come; this guards what this app writes.

use serde::Serialize;

/// The longest name, in characters.
pub const MAX_NAME_CHARS: usize = 120;

/// Why a name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[serde(rename_all = "camelCase")]
pub enum NameProblem {
    /// Nothing left once trimmed, or only spaces and characters that show
    /// nothing.
    Empty,
    /// Over [`MAX_NAME_CHARS`] characters once trimmed.
    Long,
    /// A control character (a tab, a new line, a line or paragraph
    /// separator), one that reorders the
    /// text around it (a bidirectional override or isolate), or an
    /// invisible one (U+FEFF), which can make a name show as something
    /// other than what it holds.
    Control,
}

/// `text` trimmed, if it makes a good name.
///
/// # Errors
/// The first problem found, in the order: empty, control, long.
pub fn checked_name(text: &str) -> Result<String, NameProblem> {
    let name = text.trim();
    if name.chars().all(|c| unseen(c) || c.is_whitespace()) {
        return Err(NameProblem::Empty);
    }
    if name.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || hides(c)) {
        return Err(NameProblem::Control);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(NameProblem::Long);
    }
    Ok(name.to_owned())
}

/// The bidirectional embeddings, overrides and isolates, and the
/// invisible U+FEFF (which `trim` keeps, as it isn't whitespace).
/// Right-to-left letters, and the plain direction marks, are fine.
pub(crate) const fn hides(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Characters that show nothing (Unicode's default ignorables, less those
/// [`hides`] refuses). Fine inside a name (joiners make emoji and Persian
/// words), but a name of only these looks empty. The form holds the same
/// list.
pub(crate) const fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2060}'..='\u{2065}'
            | '\u{206A}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FFA0}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reordering_character_is_refused_and_marks_are_kept() {
        for c in ['\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}'] {
            assert_eq!(checked_name(&format!("a{c}b")), Err(NameProblem::Control), "{c:?}");
        }
        assert_eq!(checked_name("a\u{200F}b"), Ok("a\u{200F}b".to_owned()));
    }

    #[derive(serde::Deserialize)]
    struct Case {
        text: String,
        name: Option<String>,
        problem: Option<NameProblem>,
    }

    /// The cases the form's own check is tested on too, so the two agree.
    #[test]
    fn the_shared_cases_agree_with_the_form() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../app/src/core/name-cases.json")).unwrap();
        for case in cases {
            let expected = case.name.ok_or_else(|| case.problem.unwrap());
            assert_eq!(checked_name(&case.text), expected, "{:?}", case.text);
        }
    }
}
