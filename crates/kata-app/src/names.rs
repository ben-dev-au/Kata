// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rule for a name the user types for a deck or collection. Names from
//! other devices are taken as they come; this guards what this app writes.

use serde::Serialize;

/// The longest name, in characters.
pub const MAX_NAME_CHARS: usize = 120;

/// Why a name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NameProblem {
    /// Nothing left once trimmed.
    Empty,
    /// Over [`MAX_NAME_CHARS`] characters once trimmed.
    Long,
    /// A control character (a tab, a new line), or one that reorders the
    /// text around it (a bidirectional override or isolate), which can
    /// make a name show as something other than what it holds.
    Control,
}

/// `text` trimmed, if it makes a good name.
///
/// # Errors
/// The first problem found, in the order: empty, control, long.
pub fn checked_name(text: &str) -> Result<String, NameProblem> {
    let name = text.trim();
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if name.chars().any(|c| c.is_control() || reorders(c)) {
        return Err(NameProblem::Control);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(NameProblem::Long);
    }
    Ok(name.to_owned())
}

/// The bidirectional embeddings, overrides and isolates. Right-to-left
/// letters, and the plain direction marks, are fine.
const fn reorders(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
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
}
