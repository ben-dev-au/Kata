// SPDX-License-Identifier: AGPL-3.0-or-later
//! A prompt's plain answer, and whether a typed answer matches it.

use kata_core::answer::{ANSWER_CHARS, Accents, Answer, answer_of, typed_matches};
use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use proptest::prelude::*;

fn text(t: &str) -> Answer {
    Answer { text: t.into(), code: false }
}

fn code(t: &str) -> Answer {
    Answer { text: t.into(), code: true }
}

fn cloze(n: u16) -> PromptKey {
    PromptKey::cloze(n).unwrap()
}

#[test]
fn the_answer_is_the_other_side() {
    assert_eq!(
        answer_of(CardKind::Basic, PromptKey::Front, "Capital of France?", "Paris"),
        Some(text("Paris"))
    );
    assert_eq!(answer_of(CardKind::Typed, PromptKey::Front, "Q", "A"), Some(text("A")));
    assert_eq!(answer_of(CardKind::MultipleChoice, PromptKey::Front, "Q", "A"), Some(text("A")));
    assert_eq!(answer_of(CardKind::Reversed, PromptKey::Front, "chat", "cat"), Some(text("cat")));
    assert_eq!(answer_of(CardKind::Reversed, PromptKey::Back, "chat", "cat"), Some(text("chat")));
    // A prompt the card doesn't ask has no answer.
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Back, "Q", "A"), None);
    assert_eq!(answer_of(CardKind::Basic, cloze(1), "Q", "A"), None);
}

#[test]
fn a_cloze_in_code_or_maths_keeps_its_double_colons() {
    // Shown whole on the card, so typed whole too.
    assert_eq!(
        answer_of(CardKind::Cloze, cloze(1), "`{{c1::std::io::Read}}`", ""),
        Some(text("std::io::Read"))
    );
    assert_eq!(answer_of(CardKind::Cloze, cloze(1), "$${{c1::a::b}}$$", ""), Some(text("a::b")));
}

#[test]
fn a_cloze_answer_is_its_hidden_text() {
    let front = "The capital of France is {{c2::Paris::city}}.";
    assert_eq!(answer_of(CardKind::Cloze, cloze(2), front, ""), Some(text("Paris")));
    assert_eq!(answer_of(CardKind::Cloze, cloze(1), front, ""), None);
    // The same number twice: both, in order.
    assert_eq!(
        answer_of(CardKind::Cloze, cloze(1), "{{c1::red}} and {{c1::blue}}", ""),
        Some(text("red \u{2026} blue"))
    );
    assert_eq!(answer_of(CardKind::Cloze, PromptKey::Front, front, ""), None);
}

/// Inside its line a cloze's text opens no list or quote, whatever it
/// starts with: what the card shows is what is typed.
#[test]
fn a_cloze_that_starts_like_markdown_is_answered_as_it_shows() {
    for shown in [">140 mmHg", "+", "-", "#", "1.", "1945.", "1) one", "- a", "* a", "---"] {
        let front = format!("It is {{{{c1::{shown}}}}} here");
        let answer = answer_of(CardKind::Cloze, cloze(1), &front, "").expect(shown);
        assert_eq!(answer.text, shown);
        assert!(typed_matches(&answer, shown, Accents::Count));
    }
    let spaced = answer_of(CardKind::Cloze, cloze(1), "It is {{c1::    - a}} here", "").unwrap();
    assert_eq!((spaced.text.as_str(), spaced.code), ("- a", false), "no code block inside a line");
    for code in ["    def __init__(self):", "\treturn a*b*c", "    std::vector<int> v;"] {
        let front = format!("```python\n{{{{c1::{code}}}}}\n```");
        assert_eq!(answer_of(CardKind::Cloze, cloze(1), &front, "").expect(code).text, code.trim_start());
    }
}

/// Code, maths and blocks of HTML show their signs as they are written, so
/// that is what is typed.
#[test]
fn a_cloze_in_code_is_answered_as_it_is_written() {
    for (front, shown) in [
        ("```python\n{{c1::return a*b*c}}\n```", "return a*b*c"),
        ("```\n{{c1::    - a*b*c}}\n```", "- a*b*c"),
        ("~~~\n{{c1::# *note*}}\n~~~", "# *note*"),
        ("```\nx = {{c1::__init__}}\n```", "__init__"),
        ("- a:\n\n  ```\n  {{c1::a*b*c}}\n  ```", "a*b*c"),
        ("> ```\n> {{c1::`a` | [b](c)}}\n> ```", "`a` | [b](c)"),
        ("a:\n\n    {{c1::a*b*c}}", "a*b*c"),
        ("Use `{{c1::a*b*c}}` here", "a*b*c"),
        ("`{{c1::&amp;}}` and `{{c2::x}}`", "&amp;"),
        ("$x = {{c1::a*b*c}}$", "a*b*c"),
        // Maths shows a sign written after a backslash as the sign.
        (r"Water is ${{c1::50\%}}$ of it", "50%"),
        (r"$S = {{c1::\{1,2\} }}$", "{1,2}"),
        (r"$$P = {{c1::\$5}}$$", "$5"),
        (r"$x = {{c1::\|v\|}}$", "|v|"),
        ("```math\nx = {{c1::50\\%}}\n```", "50%"),
        (r"$x = {{c1::a \\% \frac{1}{2}}}$", r"a \\% \frac{1}{2}"),
        (r"`printf {{c1::50\%}}`", r"50\%"),
        ("$$\n{{c1::a_1*b_2*c}}\n$$", "a_1*b_2*c"),
        ("<pre>\n{{c1::<b>a*b*c</b> &amp; d}}\n</pre>", "a*b*c & d"),
    ] {
        let answer = answer_of(CardKind::Cloze, cloze(1), front, "").expect(front);
        assert_eq!(answer, text(shown), "{front:?}");
        assert!(typed_matches(&answer, shown, Accents::Count));
    }
}

/// A list, a picture or lines in a block of HTML are no short answer: their
/// words never run together into one.
#[test]
fn a_cloze_with_lines_in_html_is_not_asked() {
    for hidden in [
        "<ul><li>heat</li><li>stir</li></ul>",
        "heat<br>stir",
        "<p>heat</p><p>stir</p>",
        r#"<img src="a.png">"#,
        "$a<br>b$",
        "<script>$x$</script>",
        "<style>all of it",
        "<svg>heat<br/>stir",
    ] {
        let front = format!("<table><tr><td>{{{{c1::{hidden}}}}}</td></tr></table>");
        assert_eq!(answer_of(CardKind::Cloze, cloze(1), &front, ""), None, "{hidden:?}");
    }
    let bold = "<table><tr><td>{{c1::<b>heat</b> &amp; stir}}</td></tr></table>";
    assert_eq!(answer_of(CardKind::Cloze, cloze(1), bold, ""), Some(text("heat & stir")));
    // Maths is typed without its dollars, there as anywhere.
    let maths = "<table><tr><td>{{c1::$x^2$}}</td></tr></table>";
    assert_eq!(answer_of(CardKind::Cloze, cloze(1), maths, ""), Some(text("x^2")));
    // Among words the card shows its dollars, as it does those of a price or a variable.
    for (hidden, shown) in [
        (r"the area is $\pi r^2$, or $5 &amp; up", r"the area is $\pi r^2$, or $5 & up"),
        ("&#36;HOME:&#36;", "$HOME:$"),
        // All maths, whatever is in it.
        ("$$\nx^2\n$$", "x^2"),
        ("$]0,1[$", "]0,1["),
        ("$a<b$", "a<b"),
        ("<b>$x^2$</b>", "x^2"),
        (r#"<a href="https://a.org">$x$</a>"#, "x"),
        ("$x^2$&nbsp;", "x^2"),
        ("$x^2$<br>", "x^2"),
        ("$x$ $y$", "$x$ $y$"),
        ("$x$ if $x<y$ holds", "$x$ if $x<y$ holds"),
        ("<code>$A</code>:<code>$B</code>", "$A:$B"),
        ("$a &lt; b$", "a < b"),
        ("https://a.org/odata?$filter=a&$top=5", "https://a.org/odata?$filter=a&$top=5"),
        ("<code>$HOME:$PATH</code>", "$HOME:$PATH"),
        ("USD ($), AUD (A$)", "USD ($), AUD (A$)"),
        // A tag in maths is one, but a sign beside a letter opens none.
        ("<div>$<b>x</b>$</div>", "x"),
        ("$<font color=\"red\">x</font> < y$ here", "$x < y$ here"),
        ("$a<b>c$", "a<b>c"),
        ("$x<b>y</b>z$ or $<i>$", "$xyz$ or $$"),
        // What the card leaves out is no part of it, whatever it holds.
        ("<script>wrong</script>right", "right"),
        ("<script>if (a<b) { c }</script>right", "right"),
        ("<style>$x$</style>right", "right"),
        ("<title>a</title><textarea><b>b</textarea><noscript><i>c</i></noscript>right", "right"),
        ("<template>a<template>b</template>c</template>right", "right"),
        ("<template><script></template></script>a</template>right", "right"),
        // In a drawing a tag may close itself.
        ("<svg><style/><title/></svg>right", "right"),
        ("<svg><svg/><style/></svg>right", "right"),
        ("<svg/><style/>x</style>right", "right"),
        ("<svg><g><style>a</style></g></svg><style/>x</style>right", "right"),
        ("<template></style>a</template>right</script></template>", "right"),
    ] {
        let front = format!("<table><tr><td>{{{{c1::{hidden}}}}}</td></tr></table>");
        assert_eq!(answer_of(CardKind::Cloze, cloze(1), &front, ""), Some(text(shown)));
    }
}

/// Beside code, a cloze in prose is still read as Markdown, whatever spaces
/// it starts with.
#[test]
fn a_cloze_in_prose_is_no_code() {
    for (front, shown) in [
        ("`a*b` is {{c1::**five**}}", "five"),
        ("It is {{c1::    **five**}} here", "five"),
        ("It is {{c1::\t[five](url)}} here", "five"),
        ("```\nx\n```\n{{c1::- *a*}}", "- a"),
        ("<code>{{c1::*a*}}</code>", "a"),
    ] {
        assert_eq!(answer_of(CardKind::Cloze, cloze(1), front, ""), Some(text(shown)), "{front:?}");
    }
    // One number in both.
    let both = "{{c1::*a*}} is `{{c1::*b*}}`";
    assert_eq!(answer_of(CardKind::Cloze, cloze(1), both, ""), Some(text("a \u{2026} *b*")));
}

#[test]
fn long_or_many_lined_answers_have_none() {
    let sixty = "a".repeat(ANSWER_CHARS);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", &sixty), Some(text(&sixty)));
    let long = "a".repeat(ANSWER_CHARS + 1);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", &long), None);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "one\ntwo"), None);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "![a heart](heart.png)"), None);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "   "), None);
    // Nothing left to type once a full stop is let off.
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "."), None);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", " **.** "), None);
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "`.`"), Some(code(".")));
    // Markup doesn't count towards the length.
    let linked = format!("[{sixty}](https://example.com/a/long/address)");
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", &linked), Some(text(&sixty)));
}

#[test]
fn markdown_is_removed() {
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "**bold**"), Some(text("bold")));
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "[a](url)"), Some(text("a")));
    assert_eq!(answer_of(CardKind::Basic, PromptKey::Front, "Q", "`Vec<T>`"), Some(code("Vec<T>")));
    assert_eq!(answer_of(CardKind::Cloze, cloze(1), "Use {{c1::`Vec<T>`}}", ""), Some(code("Vec<T>")));
}

#[test]
fn capitals_spaces_and_a_full_stop_do_not_matter() {
    let paris = text("Paris");
    for given in ["Paris", "paris", "PARIS", "  paris ", "Paris.", "paris. "] {
        assert!(typed_matches(&paris, given, Accents::Count), "{given:?}");
    }
    assert!(typed_matches(&text("New York"), "new   york", Accents::Count));
    assert!(!typed_matches(&paris, "Pari", Accents::Count));
    assert!(!typed_matches(&paris, "Paris..", Accents::Count));
}

#[test]
fn curly_and_straight_quotes_match() {
    assert!(typed_matches(&text("it's"), "it\u{2019}s", Accents::Count));
    assert!(typed_matches(&text("it\u{2019}s"), "it's", Accents::Count));
    assert!(typed_matches(&text("\"quoted\""), "\u{201C}quoted\u{201D}", Accents::Count));
}

#[test]
fn accents_matter() {
    assert!(!typed_matches(&text("caf\u{E9}"), "cafe", Accents::Count));
    assert!(typed_matches(&text("caf\u{E9}"), "CAF\u{C9}", Accents::Count));
    // Composed or not, the same letter.
    assert!(typed_matches(&text("caf\u{E9}"), "cafe\u{301}", Accents::Count));
}

#[test]
fn accents_can_be_ignored() {
    assert!(typed_matches(&text("caf\u{E9}"), "cafe", Accents::Ignore));
    assert!(typed_matches(&text("cafe"), "caf\u{E9}", Accents::Ignore));
    // Kana voicing is part of the letter, as search keeps it.
    assert!(!typed_matches(&text("\u{304C}"), "\u{304B}", Accents::Ignore));
}

#[test]
fn code_ignores_the_accents_switch() {
    assert!(!typed_matches(&code("caf\u{E9}"), "cafe", Accents::Ignore));
}

#[test]
fn code_must_match_exactly() {
    let vec = code("Vec<T>");
    assert!(typed_matches(&vec, "Vec<T>", Accents::Count));
    assert!(typed_matches(&vec, "  Vec<T> ", Accents::Count));
    assert!(typed_matches(&vec, "`Vec<T>`", Accents::Count));
    assert!(!typed_matches(&vec, "vec<t>", Accents::Count));
    assert!(!typed_matches(&vec, "Vec<T>.", Accents::Count));
    assert!(!typed_matches(&vec, "Vec< T>", Accents::Count));
}

#[test]
fn an_empty_answer_never_matches() {
    for accents in [Accents::Count, Accents::Ignore] {
        assert!(!typed_matches(&text("Paris"), "", accents));
        assert!(!typed_matches(&text("Paris"), "   ", accents));
        assert!(!typed_matches(&text("."), ".", accents));
        assert!(!typed_matches(&text(""), "", accents));
        assert!(!typed_matches(&code(""), "", accents));
    }
}

#[test]
fn emoji_and_other_scripts_match_themselves() {
    assert!(typed_matches(&text("\u{1F642}"), "\u{1F642}", Accents::Count));
    assert!(typed_matches(&text("\u{65E5}\u{672C}"), "\u{65E5}\u{672C}", Accents::Ignore));
    assert!(typed_matches(
        &text("\u{3A3}\u{3BF}\u{3C6}\u{3AF}\u{3B1}"),
        "\u{3C3}\u{3BF}\u{3C6}\u{3AF}\u{3B1}",
        Accents::Count
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn every_answer_matches_itself(back in "\\PC{0,80}", accents in prop_oneof![Just(Accents::Count), Just(Accents::Ignore)]) {
        if let Some(answer) = answer_of(CardKind::Basic, PromptKey::Front, "Q", &back) {
            prop_assert!(answer.text.chars().count() <= ANSWER_CHARS);
            prop_assert!(!answer.text.contains('\n'));
            prop_assert!(typed_matches(&answer, &answer.text, accents), "{:?}", answer);
        }
    }
}
