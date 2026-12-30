// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field as plain text, for answers typed or picked: Markdown removed.

use std::num::NonZeroU16;

use kata_render::{Plain, Renderer, cloze_answers, plain_text, shown_text};

/// The text of each answer to cloze `number`.
fn hidden(text: &str, number: NonZeroU16) -> Vec<String> {
    cloze_answers(text, number).into_iter().map(|answer| answer.text.into_owned()).collect()
}

fn plain(text: &str) -> String {
    plain_text(text).text
}

#[test]
fn emphasis_links_and_entities_become_their_text() {
    assert_eq!(plain("**bold** and _soft_"), "bold and soft");
    assert_eq!(plain("[a](https://example.com)"), "a");
    assert_eq!(plain("<https://example.com>"), "https://example.com");
    assert_eq!(plain("Fish &amp; chips"), "Fish & chips");
    assert_eq!(plain("~~old~~ new"), "old new");
    assert_eq!(plain("$x^2$"), "x^2");
    assert_eq!(plain("<b>raw</b>"), "raw");
}

#[test]
fn an_answer_that_is_all_code_is_marked_as_code() {
    assert_eq!(plain_text("`Vec<T>`"), Plain { text: "Vec<T>".into(), code: true });
    assert_eq!(plain_text("  `x`  "), Plain { text: "x".into(), code: true });
    assert_eq!(plain_text("a `b` c"), Plain { text: "a b c".into(), code: false });
    assert_eq!(plain_text("`a` `b`"), Plain { text: "a b".into(), code: false });
}

#[test]
fn lines_and_paragraphs_stay_apart() {
    assert_eq!(plain("one\ntwo"), "one\ntwo");
    assert_eq!(plain("one\n\ntwo"), "one\ntwo");
    assert_eq!(plain("- a\n- b"), "a\nb");
}

#[test]
fn an_image_has_no_text() {
    assert_eq!(plain("![a heart](heart.png)"), "");
}

#[test]
fn plain_text_is_trimmed() {
    assert_eq!(plain("  Paris  "), "Paris");
    assert_eq!(plain(""), "");
}

#[test]
fn a_cloze_answer_is_each_hidden_text_of_its_number() {
    let one = NonZeroU16::new(1).unwrap();
    let two = NonZeroU16::new(2).unwrap();
    let three = NonZeroU16::new(3).unwrap();
    let text = "{{c1::a}} x {{c1::b::a hint}} {{c2::**c**}}";
    assert_eq!(hidden(text, one), ["a", "b"]);
    assert_eq!(hidden(text, two), ["**c**"]);
    assert_eq!(hidden(text, three), Vec::<String>::new());
}

#[test]
fn a_double_colon_in_code_or_maths_is_part_of_the_answer() {
    // The card shows these whole, so the answer is the whole too.
    let one = NonZeroU16::new(1).unwrap();
    assert_eq!(hidden("`{{c1::std::io::Read}}`", one), ["std::io::Read"]);
    assert_eq!(hidden("$${{c1::a::b}}$$", one), ["a::b"]);
    assert_eq!(hidden("```rust\nuse {{c1::std::io::Read}};\n```", one), ["std::io::Read"]);
    // In prose the last one still starts a hint.
    assert_eq!(hidden("{{c1::std::io::Read}}", one), ["std::io"]);
    assert_eq!(hidden("`a` {{c1::b::a hint}} and `{{c1::c::d}}`", one), ["b", "c::d"]);
}

#[test]
fn a_cloze_answer_keeps_its_hint_exactly_when_the_card_shows_one() {
    // The card is the judge: where it shows no hint, the `::` and what
    // follows are part of what it shows, so they are part of the answer.
    let one = NonZeroU16::new(1).unwrap();
    let renderer = Renderer::new();
    let cases = [
        ("{{c1::a::b}}", "a"),
        ("**{{c1::a::b}}**", "a"),
        ("{{c1::a::*b*}}", "a"),
        ("`{{c1::a::b}}`", "a::b"),
        ("$${{c1::a::b}}$$", "a::b"),
        ("{{c1::<code>a::b</code>}}", "<code>a::b</code>"),
        ("<pre>\n{{c1::a::b}}\n</pre>", "a::b"),
        (">     {{c1::a::b}}", "a::b"),
        (" \t{{c1::a::b}}", "a::b"),
        ("- x\n\n      {{c1::a::b}}", "a::b"),
        ("~~~\n{{c1::a::b}}\n~~~", "a::b"),
        ("{{c1::a::$x$}}", "a::$x$"),
        ("{{c1::a::b  \nc}}", "a::b  \nc"),
        ("{{c1::a::b<br>c}}", "a::b<br>c"),
    ];
    for (field, answer) in cases {
        let card = renderer.render(field, true);
        assert_eq!(card.contains("data-hint"), !answer.contains("::"), "{field:?} shows {card}");
        assert_eq!(hidden(field, one), [answer], "{field:?}");
    }
}

#[test]
fn a_field_shown_another_way_judges_its_hint_the_way_it_is_shown() {
    // Raw HTML too heavy to keep is shown as text, so `<code>` is no longer
    // code there and the hint stands.
    let one = NonZeroU16::new(1).unwrap();
    let field = format!("{{{{c1::<code>a::b</code>}}}}\n\n{}", "<div>".repeat(20_000));
    let card = Renderer::new().render(&field, true);
    assert!(card.contains("data-hint"), "the card shows a hint");
    assert_eq!(hidden(&field, one), ["<code>a"]);
}

#[test]
fn text_nested_very_deep_is_read() {
    assert_eq!(plain(&format!("{} a", ">".repeat(100_000))), "a");
    assert_eq!(plain(&format!("{0}a{0}", "*".repeat(100_000))), "a");
}

#[test]
fn the_text_of_an_html_block_is_shown_though_it_is_no_answer() {
    let text = "one\n\n<div>two</div>\n\n![three](x.png)";
    assert_eq!(plain(text), "one");
    assert_eq!(shown_text(text, |html| html.replace("<div>", "").replace("</div>", "")), "one\ntwo");
}
