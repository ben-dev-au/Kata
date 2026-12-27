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
        // From the text alone, with the renderer's own scanner, so prompts
        // never change with the renderer. The renderer reports any cloze it
        // can't hide (`Rendered::unhideable`) for the editor to warn about.
        CardKind::Cloze => kata_render::cloze_numbers(front).into_iter().map(PromptKey::Cloze).collect(),
        CardKind::Picture => kata_render::picture_numbers(front).into_iter().map(PromptKey::Cloze).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PromptKey::{Back, Front};
    use std::num::NonZeroU16;

    fn cloze(number: u16) -> PromptKey {
        PromptKey::Cloze(NonZeroU16::new(number).unwrap())
    }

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
            "\u{1D000}{{c1::x}}\u{1D002}",
            "![{{c1::cat}}](cat.png) {{c2::dog}}",
            "<!-- {{c3::hidden}} -->",
            "é{{c1::ü}}日本{{c2::🙂}}",
            "{{c1::a::b::c}}",
            "",
        ];
        let kata = kata_render::Renderer::new();
        for front in fronts {
            let rendered = kata.render_field(front, true);
            let mut accounted: std::collections::BTreeSet<NonZeroU16> = rendered
                .html
                .split(r#"data-cloze=""#)
                .skip(1)
                .filter_map(|rest| rest.split('"').next()?.parse().ok())
                .collect();
            accounted.extend(rendered.unhideable);
            let expected: Vec<PromptKey> = accounted.into_iter().map(PromptKey::Cloze).collect();
            assert_eq!(prompt_keys(CardKind::Cloze, front), expected, "{front:?}");
        }
    }

    /// Prompts come from the text alone (owner's decision, 4 Dec 2026): a
    /// cloze the renderer can't hide still asks, and the editor warns.
    #[test]
    fn a_cloze_that_cannot_be_hidden_still_asks() {
        let front = "![{{c1::cat}}](cat.png) and {{c2::dog}}";
        assert_eq!(prompt_keys(CardKind::Cloze, front), [cloze(1), cloze(2)]);
        let rendered = kata_render::Renderer::new().render_field(front, true);
        assert_eq!(rendered.unhideable.into_iter().collect::<Vec<_>>(), [NonZeroU16::new(1).unwrap()]);
    }

    #[test]
    fn multibyte_text_around_clozes_is_fine() {
        assert_eq!(
            prompt_keys(CardKind::Cloze, "é{{c1::ü}}日本{{c2::🙂}}"),
            [PromptKey::cloze(1).unwrap(), PromptKey::cloze(2).unwrap()]
        );
    }
}
