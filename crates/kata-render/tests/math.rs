// SPDX-License-Identifier: AGPL-3.0-or-later
//! Maths: kept as TeX in marked elements for the frontend to typeset.

mod common;
use common::{SENTINELS, Tok, assert_balanced, assert_linear, assert_safe, cloze_text, tokens};
use kata_render::Renderer;

fn render(text: &str, clozes: bool) -> String {
    let html = Renderer::new().render(text, clozes);
    assert_safe(&html);
    assert_balanced(&html);
    assert!(!html.contains(SENTINELS), "sentinel left in {html:?}");
    html
}

/// Each maths element: (tag, style, TeX).
fn maths(html: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut open: Option<(String, String, String)> = None;
    for tok in tokens(html) {
        match tok {
            Tok::Start { name, attrs } => {
                let class = attrs.iter().find(|(k, _)| k == "class").map(|(_, v)| v.as_str());
                if class == Some("kata-math") {
                    let style = attrs.iter().find(|(k, _)| k == "data-math-style").map(|(_, v)| v.clone());
                    open = Some((name, style.unwrap_or_default(), String::new()));
                }
            }
            Tok::Text(t) => {
                if let Some((_, _, tex)) = open.as_mut() {
                    tex.push_str(&t);
                }
            }
            Tok::End { name } => {
                if open.as_ref().is_some_and(|(n, _, _)| *n == name) {
                    out.extend(open.take());
                }
            }
        }
    }
    out
}

#[test]
fn inline_dollars_are_marked() {
    let found = maths(&render("Energy is $E = mc^2$.", false));
    assert_eq!(found, [("span".into(), "inline".into(), "E = mc^2".into())]);
}

#[test]
fn every_kind_of_maths_has_one_form() {
    let html = render("$a$ and $$b$$ and $`c`$\n\n```math\nd\n```", false);
    let found = maths(&html);
    let styles: Vec<_> = found.iter().map(|(_, s, t)| (s.as_str(), t.trim())).collect();
    assert_eq!(styles, [("inline", "a"), ("display", "b"), ("inline", "c"), ("display", "d")], "{html}");
    assert!(!html.contains("<code"), "maths is not code: {html}");
}

#[test]
fn tex_is_escaped_text() {
    let html = render(r"$a < b \& c > d$ and $<script>alert(1)</script>$", false);
    let found = maths(&html);
    assert_eq!(found[0].2, r"a < b \& c > d");
    assert_eq!(found[1].2, "<script>alert(1)</script>");
}

#[test]
fn prices_are_not_maths() {
    let html = render("It costs $5 and $10.", false);
    assert!(maths(&html).is_empty(), "{html}");
    assert!(html.contains("$5 and $10"), "{html}");
}

#[test]
fn bad_tex_does_not_fail() {
    let html = render(r"Broken: $\frac{1$ and the card still shows.", false);
    assert!(html.contains("the card still shows"), "{html}");
    assert_eq!(maths(&html)[0].2, r"\frac{1");
}

#[test]
fn forged_maths_attributes_are_dropped() {
    let html = render(
        r#"<span class="kata-math" data-math-style="evil">x</span> <div data-math-style="inline">y</div>"#,
        false,
    );
    assert!(!html.contains("evil"), "{html}");
    assert!(!html.contains("<div data-math-style"), "{html}");
}

#[test]
fn cloze_inside_maths_hides_the_whole_formula() {
    let html = render("Euler: $e^{i\\pi} + {{c1::1}} = 0$.", true);
    let (inside, outside) = cloze_text(&html, 1);
    assert_eq!(inside, r"e^{i\pi} + 1 = 0", "{html}");
    assert_eq!(outside.trim(), "Euler: .");
    assert_eq!(maths(&html)[0].2, r"e^{i\pi} + 1 = 0", "the TeX is clean: {html}");
}

#[test]
fn maths_inside_a_cloze_is_one_unit() {
    let html = render("It is {{c1::$2x$ exactly}}.", true);
    let (inside, _) = cloze_text(&html, 1);
    assert_eq!(inside, "2x exactly");
    assert!(
        html.contains(r#"<span class="kata-cloze" data-cloze="1" data-first=""><span class="kata-math""#),
        "{html}"
    );
}

#[test]
fn two_clozes_in_one_formula_both_hide_it() {
    let html = render("${{c1::a}} + {{c2::b}}$", true);
    assert_eq!(maths(&html).len(), 1, "{html}");
    let (one, _) = cloze_text(&html, 1);
    let (two, _) = cloze_text(&html, 2);
    assert_eq!(one.trim(), "a + b");
    assert_eq!(two.trim(), "a + b");
}

#[test]
fn separator_in_maths_is_part_of_the_tex() {
    let html = render("${{c1::a::b}}$", true);
    assert_eq!(maths(&html)[0].2, "a::b", "{html}");
    assert!(!html.contains("data-hint"), "{html}");
}

/// Many hints in one formula grow linearly. Timed larger than the rest,
/// as its fixed share hides a rescan per hint at 4,000 (found by review).
#[test]
fn hints_in_maths_are_linear() {
    let renderer = Renderer::new();
    let input = |n| format!("${}$", "{{c1::a::b}}+".repeat(n));
    let html = assert_linear(input, 16_000, |text| renderer.render(text, true));
    assert_safe(&html);
    assert_balanced(&html);
    assert!(!html.contains(SENTINELS), "sentinel left");
}

/// Maths in clozes grows linearly in these arrangements: many formulas,
/// many in one cloze, many clozes each holding one, and many clozes in one
/// formula (found by review: no growth test reached the maths writer).
#[test]
fn maths_in_clozes_is_linear() {
    let inputs: [fn(usize) -> String; 4] = [
        |n| "$x$ ".repeat(n),
        |n| format!("{{{{c1::{}}}}}", "$x$ ".repeat(n)),
        |n| "{{c1::$x$}} ".repeat(n),
        |n| format!("${}$", "{{c1::a}}+".repeat(n)),
    ];
    for input in inputs {
        let renderer = Renderer::new();
        let html = assert_linear(input, 4_000, |text| renderer.render(text, true));
        assert_safe(&html);
        assert_balanced(&html);
        assert!(!html.contains(SENTINELS), "sentinel left");
    }
}
