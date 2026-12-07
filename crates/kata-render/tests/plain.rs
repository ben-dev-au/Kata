// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field as plain text, for answers typed or picked: Markdown removed.

use std::num::NonZeroU16;

use kata_render::{Plain, cloze_answers, plain_text};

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
    assert_eq!(cloze_answers(text, one), ["a", "b"]);
    assert_eq!(cloze_answers(text, two), ["**c**"]);
    assert_eq!(cloze_answers(text, three), Vec::<&str>::new());
}
