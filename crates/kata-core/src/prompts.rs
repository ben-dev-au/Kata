// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which prompts a card produces.

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use crate::ids::PromptKey;
use crate::model::CardKind;

/// The prompts a card of this kind and content asks, sorted and unique.
///
/// Every device derives prompts the same way from the same fields, so they
/// agree on a card's prompts without any coordination.
#[must_use]
pub fn prompt_keys(kind: CardKind, front: &str) -> Vec<PromptKey> {
    match kind {
        CardKind::Basic | CardKind::Typed | CardKind::MultipleChoice => vec![PromptKey::Front],
        CardKind::Reversed => vec![PromptKey::Front, PromptKey::Back],
        CardKind::Cloze => cloze_numbers(front).into_iter().map(PromptKey::Cloze).collect(),
    }
}

/// Every `n` in `{{c<n>::` anywhere in the text, including inside code.
/// Numbers outside 1 to 65535 are ignored.
fn cloze_numbers(text: &str) -> BTreeSet<NonZeroU16> {
    const OPEN: &str = "{{c";
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        rest = &rest[at + OPEN.len()..];
        let digits_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits_len > 0
            && rest[digits_len..].starts_with("::")
            && let Ok(n) = rest[..digits_len].parse::<NonZeroU16>()
        {
            found.insert(n);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use PromptKey::{Back, Front};

    #[test]
    fn basic_has_front_only() {
        assert_eq!(prompt_keys(CardKind::Basic, "Q"), [Front]);
        assert_eq!(prompt_keys(CardKind::Typed, "Q"), [Front]);
        assert_eq!(prompt_keys(CardKind::MultipleChoice, "Q"), [Front]);
    }

    #[test]
    fn non_cloze_kinds_ignore_cloze_markup() {
        assert_eq!(prompt_keys(CardKind::Basic, "{{c1::x}}"), [Front]);
    }

    #[test]
    fn reversed_has_both() {
        assert_eq!(prompt_keys(CardKind::Reversed, "Q"), [Front, Back]);
    }

    #[test]
    fn cloze_numbers_are_unique_and_sorted() {
        assert_eq!(
            prompt_keys(CardKind::Cloze, "{{c2::b}} {{c1::a}} {{c2::c}}"),
            [PromptKey::cloze(1).unwrap(), PromptKey::cloze(2).unwrap()]
        );
    }

    #[test]
    fn cloze_with_hint_counts() {
        assert_eq!(prompt_keys(CardKind::Cloze, "{{c3::answer::hint}}"), [PromptKey::cloze(3).unwrap()]);
    }

    #[test]
    fn cloze_inside_code_fence_counts() {
        let front = "```rust\nfn {{c1::main}}() {\n    let x = {{c2::vec![1]}};\n}\n```";
        assert_eq!(
            prompt_keys(CardKind::Cloze, front),
            [PromptKey::cloze(1).unwrap(), PromptKey::cloze(2).unwrap()]
        );
    }

    #[test]
    fn malformed_clozes_are_ignored() {
        for front in ["{{c::x}}", "{{c0::x}}", "{c1::x}", "{{c1:x}}", "{{ c1::x}}", "{{C1::x}}", "{{c1", ""] {
            assert_eq!(prompt_keys(CardKind::Cloze, front), [], "{front:?}");
        }
    }

    #[test]
    fn cloze_card_without_clozes_has_no_prompts() {
        assert_eq!(prompt_keys(CardKind::Cloze, "plain text"), []);
    }

    #[test]
    fn cloze_number_above_u16_is_ignored() {
        assert_eq!(
            prompt_keys(CardKind::Cloze, "{{c65536::x}} {{c65535::y}}"),
            [PromptKey::cloze(65535).unwrap()]
        );
        assert_eq!(prompt_keys(CardKind::Cloze, "{{c99999999999999999999::x}}"), []);
    }

    #[test]
    fn multibyte_text_around_clozes_is_fine() {
        assert_eq!(
            prompt_keys(CardKind::Cloze, "é{{c1::ü}}日本{{c2::🙂}}"),
            [PromptKey::cloze(1).unwrap(), PromptKey::cloze(2).unwrap()]
        );
    }
}
