// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which prompts a card produces.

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
        // The renderer's scanner, so prompts always match what the card shows.
        CardKind::Cloze => kata_render::cloze_numbers(front).into_iter().map(PromptKey::Cloze).collect(),
    }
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
    fn unclosed_cloze_asks_nothing() {
        assert_eq!(prompt_keys(CardKind::Cloze, "{{c1::never closed"), []);
    }

    #[test]
    fn nested_cloze_asks_only_the_inner_one() {
        assert_eq!(prompt_keys(CardKind::Cloze, "{{c1::a {{c2::b}} c}}"), [PromptKey::cloze(2).unwrap()]);
    }

    #[test]
    fn prompts_agree_with_rendering() {
        let fronts = [
            "{{c1::a}}",
            "{{c2::b}} {{c1::a}}",
            "{{c1::std::io::Read}}",
            "{{c1::fn f() { x }}}",
            "{{c1::never closed",
            "{{c1::a {{c2::b}} c}}",
            "{{.Name}} {{c3::x}}",
            "```rust\nfn {{c1::main}}() {}\n```",
            "`{{c4::inline}}`",
            "$x = {{c1::2}}$",
            "**{{c1::bold** more}}",
            "{{c1::para one\n\npara two}}",
            "{{c0::a}} {{c65536::b}} {{c65535::c}}",
            "{{c1::}}",
            "{{{c1::x}}}",
            "{{c1::x}}}}",
            "\u{E000}{{c1::x}}\u{E002}",
            "é{{c1::ü}}日本{{c2::🙂}}",
            "{{c1::a::b::c}}",
            "",
        ];
        for front in fronts {
            let from_rendering: Vec<PromptKey> =
                kata_render::cloze_numbers(front).into_iter().map(PromptKey::Cloze).collect();
            assert_eq!(prompt_keys(CardKind::Cloze, front), from_rendering, "{front:?}");
        }
    }

    #[test]
    fn multibyte_text_around_clozes_is_fine() {
        assert_eq!(
            prompt_keys(CardKind::Cloze, "é{{c1::ü}}日本{{c2::🙂}}"),
            [PromptKey::cloze(1).unwrap(), PromptKey::cloze(2).unwrap()]
        );
    }
}
