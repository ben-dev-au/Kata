// SPDX-License-Identifier: AGPL-3.0-or-later
//! The kind of card a source's fields make: the one the source has, or the
//! one the person chose, with its sides filled to suit.

use std::num::NonZeroU16;

use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_core::prompts::prompt_keys;
use kata_render::{
    ClozeAnswer, Piece, Reads, all_cloze_answers, answer_alone, as_html, blank_clozes, fill_clozes,
    html_text, is_html, opens_html, pieces, plain_text, trimmed_lines,
};

use super::SkipWhy;
use super::check::How;
use super::place::Askers;
use crate::convert::code::fence;
use crate::convert::escape::escape;

/// A card's kind and sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shape {
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub extra: String,
}

impl Shape {
    /// The card `self` makes when the kind chosen for it is `asked`. A cloze
    /// needs a cloze in its front, so one asked of a card without is no
    /// change; a reversed or typed card needs a back. A cloze card made
    /// another kind asks with its blanks, and answers with the whole text
    /// (or, typed, with what was hidden).
    pub fn asked(self, asked: Option<CardKind>) -> Result<Shape, SkipWhy> {
        if self.front.is_empty() {
            return Err(SkipWhy::EmptyFront);
        }
        // Without its boxes over its picture, it would ask nothing.
        if self.kind == CardKind::Picture {
            return Ok(self);
        }
        let has_cloze = !prompt_keys(CardKind::Cloze, &self.front).is_empty();
        match (self.kind, asked) {
            (CardKind::Cloze, None | Some(CardKind::Cloze)) if !has_cloze => Err(SkipWhy::NoCloze),
            (CardKind::Cloze, None | Some(CardKind::Cloze)) => Ok(Shape { kind: CardKind::Cloze, ..self }),
            (_, Some(CardKind::Cloze)) if has_cloze => Ok(Shape { kind: CardKind::Cloze, ..self }),
            (_, None | Some(CardKind::Cloze)) => Ok(self),
            (CardKind::Cloze, Some(kind)) if has_cloze => Ok(self.uncloze(kind)),
            (_, Some(CardKind::Reversed | CardKind::Typed)) if self.back.is_empty() => {
                Ok(Shape { kind: CardKind::Basic, ..self })
            }
            (_, Some(kind)) => Ok(Shape { kind, ..self }),
        }
    }

    /// A cloze that hides nothing, given an answer, is a question.
    pub fn answered(self, how: &How) -> Shape {
        let hides = self.kind != CardKind::Cloze || !prompt_keys(CardKind::Cloze, &self.front).is_empty();
        let is_given = how.fill.back.is_some() && !self.back.trim().is_empty();
        if hides || !is_given { self } else { Shape { kind: CardKind::Basic, ..self } }
    }

    fn uncloze(self, kind: CardKind) -> Shape {
        let answer = if kind == CardKind::Typed {
            let answers = all_cloze_answers(&self.front);
            let shows = |answer: &ClozeAnswer<'_>| match answer.reads {
                Reads::AsWritten => !answer.text.trim().is_empty(),
                Reads::Markdown => !is_blank(&answer.text),
                Reads::Html => !is_blank_html(&answer.text),
            };
            join_answers(&answers.into_values().flatten().filter(shows).collect::<Vec<_>>())
        } else {
            fill_clozes(&self.front).into_owned()
        };
        let front = blank_clozes(&self.front, false).into_owned();
        if !is_blank(&answer) {
            return Shape { kind, front, back: answer, extra: join_two(self.back, self.extra) };
        }
        // One that hides only a blank answers with the back it has, if any.
        let kind = if self.back.is_empty() { CardKind::Basic } else { kind };
        Shape { kind, front, ..self }
    }
}

/// Whether `markdown` shows only space, a hard one written as `&nbsp;` among it.
/// Without its semicolon, that is a word.
fn is_blank(markdown: &str) -> bool {
    is_blank_html(markdown) && plain_text(&answer_alone(markdown)).text.is_empty()
}

fn is_blank_html(text: &str) -> bool {
    !text.contains('<') && html_text(text).trim().is_empty()
}

/// The answers of a card as one text that shows each as its card does.
fn join_answers(answers: &[ClozeAnswer<'_>]) -> String {
    let made: Vec<_> = answers.iter().map(outside).collect();
    // A block of code stands apart from the answers beside it.
    if made.iter().any(|answer| answer.contains('\n') && answer.lines().any(is_fence)) {
        return made.join("\n\n");
    }
    let line = made.join(", ");
    if !opens_html(&line) {
        return line;
    }
    // All of the line is in the block of HTML its first answer opens, where
    // only the signs of HTML count.
    let in_html = |markdown: fn(&str) -> String| {
        let written = |answer: &ClozeAnswer<'_>| match answer.reads {
            Reads::AsWritten => answer.text.trim().replace('&', "&amp;").replace('<', "&lt;"),
            Reads::Html => answer.text.trim().to_owned(),
            Reads::Markdown => markdown(answer.text.trim()),
        };
        answers.iter().map(written).collect::<Vec<_>>().join(", ")
    };
    let line = in_html(as_html);
    // Where the block ends early, what follows is read as Markdown after all.
    if is_html(&line) { line } else { in_html(str::to_owned) }
}

/// Whether `line` opens or closes a block of code. Code inside a line may start
/// with three marks too, but has its closing ones on that line.
fn is_fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("~~~") || line.starts_with("```") && !line.trim_start_matches('`').contains('`')
}

/// A cloze's answer as Markdown that shows it outside its card as inside it:
/// one from code with its signs escaped, or as a block when it has lines, and
/// one from a block of HTML as that HTML.
fn outside(answer: &ClozeAnswer<'_>) -> String {
    match answer.reads {
        Reads::Markdown => answer_alone(&answer.text).into_owned(),
        Reads::AsWritten if answer.text.trim().contains('\n') => {
            fence(answer.text.trim_matches(['\n', '\r']), "")
        }
        Reads::Html if answer.text.contains('<') => answer_alone(&answer.text).into_owned(),
        // Words with no tag would be read as Markdown outside their block.
        Reads::Html => {
            let show = |piece| match piece {
                Piece::Words(words) => escape(&html_text(words)),
                Piece::Maths { dollars, maths } => {
                    // On one line, as a sign that starts a line may open a list.
                    let maths = format!("{dollars}{}{dollars}", html_text(maths).replace('\n', " "));
                    // A dollar written as HTML in it would end it early.
                    if matches!(pieces(&maths)[..], [Piece::Maths { .. }]) { maths } else { escape(&maths) }
                }
            };
            pieces(&trimmed_lines(&answer.text)).into_iter().map(show).collect::<String>().trim().to_owned()
        }
        Reads::AsWritten => escape(answer.text.trim()),
    }
}

/// The prompt that a source card, the `ord`th its type makes, answers on a
/// Kata card of `kind`. `askers` are the ones that ask what its sides do, and
/// `by_part` whether each of its type's cards asks one part of the note.
pub(super) fn prompt_for(kind: CardKind, ord: u32, askers: Askers, by_part: bool) -> Option<PromptKey> {
    match (kind, ord) {
        (CardKind::Cloze | CardKind::Picture, n) if by_part => n
            .checked_add(1)
            .and_then(|n| u16::try_from(n).ok())
            .and_then(NonZeroU16::new)
            .map(PromptKey::Cloze),
        // A question made a cloze asks with its first blank.
        (CardKind::Cloze, n) => (n == askers.front).then_some(PromptKey::Cloze(NonZeroU16::MIN)),
        (_, n) if n == askers.front => Some(PromptKey::Front),
        (CardKind::Reversed, n) if Some(n) == askers.back => Some(PromptKey::Back),
        _ => None,
    }
}

pub(super) fn join_two(a: String, b: String) -> String {
    match (a.is_empty(), b.is_empty()) {
        (_, true) => a,
        (true, false) => b,
        (false, false) => format!("{a}\n\n{b}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(kind: CardKind, front: &str, back: &str, extra: &str) -> Shape {
        Shape { kind, front: front.into(), back: back.into(), extra: extra.into() }
    }

    #[test]
    fn a_kind_is_taken_only_by_a_card_that_can_be_it() {
        use CardKind::{Basic, Cloze, Reversed, Typed};
        let pair = shape(Basic, "uno", "one", "");
        assert_eq!(pair.clone().asked(Some(Reversed)).unwrap().kind, Reversed);
        assert_eq!(pair.clone().asked(Some(Typed)).unwrap().kind, Typed);
        assert_eq!(pair.clone().asked(Some(Cloze)).unwrap(), pair, "no cloze in it");
        let lone = shape(Basic, "uno", "", "note");
        assert_eq!(lone.clone().asked(Some(Reversed)).unwrap(), lone, "nothing to ask back");
        assert_eq!(lone.clone().asked(Some(Typed)).unwrap(), lone, "nothing to type");
        let hidden = shape(Basic, "{{c1::uno}} is one", "number", "note");
        assert_eq!(hidden.asked(Some(Cloze)).unwrap(), shape(Cloze, "{{c1::uno}} is one", "number", "note"));
    }

    #[test]
    fn a_cloze_made_another_kind_asks_with_its_blanks() {
        let cloze = || shape(CardKind::Cloze, "{{c2::Ada}} wrote {{c1::notes::what}}", "", "1843");
        for kind in [CardKind::Basic, CardKind::Reversed] {
            let got = cloze().asked(Some(kind)).unwrap();
            assert_eq!(got, shape(kind, "[…] wrote […]", "Ada wrote notes", "1843"));
        }
        let typed = cloze().asked(Some(CardKind::Typed)).unwrap();
        assert_eq!(typed, shape(CardKind::Typed, "[…] wrote […]", "notes, Ada", "1843"));
    }

    #[test]
    fn an_answer_that_starts_with_a_sign_keeps_it_outside_its_cloze() {
        let made = |front: &str, kind| shape(CardKind::Cloze, front, "", "").asked(Some(kind)).unwrap().back;
        assert_eq!(made("High is {{c1::>140}} or {{c2::+ 2}}", CardKind::Typed), "\\>140, \\+ 2");
        assert_eq!(made("{{c1::>140}} is high", CardKind::Basic), "\\>140 is high");
        assert_eq!(made("High is {{c1::    - 5}}", CardKind::Typed), "\\- 5");
        assert_eq!(made("High:\n{{c1::>140}}", CardKind::Basic), "High:\n\\>140");
        assert_eq!(made("{{c1::1945}}. It ended", CardKind::Basic), "1945\\. It ended");
        assert_eq!(made("- {{c1::one}}\n- two", CardKind::Basic), "- one\n- two", "its own list stays one");
    }

    #[test]
    fn an_answer_from_maths_shows_the_signs_its_card_shows() {
        let made = shape(CardKind::Cloze, r"It is ${{c1::50\%}}$", "", "").asked(Some(CardKind::Typed));
        assert_eq!(made.unwrap().back, "50%");
    }

    #[test]
    fn an_answer_from_code_shows_as_it_was_written_outside_it() {
        let made =
            |front: &str| shape(CardKind::Cloze, front, "", "").asked(Some(CardKind::Typed)).unwrap().back;
        assert_eq!(made("```\n{{c1::return a*b*c}}\n```"), r"return a\*b\*c");
        assert_eq!(made("```\n{{c1::    - a*b*c}}\n```"), r"\- a\*b\*c");
        assert_eq!(made("`{{c1::snake_case}}` is {{c2::*one*}}"), "snake_case, *one*");
        // An indent from code or from prose makes no code of the answers after it.
        assert_eq!(made("```\n{{c1::    return x}}\n```\n{{c2::**y**}}"), "return x, **y**");
        assert_eq!(made("It is {{c1::    **x**}} or {{c2::**y**}}"), "**x**, **y**");
        // Several lines keep their shape, and stand apart from other answers.
        let lines = "```\n{{c1::def f():\n    return a*b*c}}\nf() == {{c2::2*x*y}}\n```";
        assert_eq!(made(lines), "```\ndef f():\n    return a*b*c\n```\n\n2\\*x\\*y");
    }

    #[test]
    fn an_answer_from_a_block_of_html_keeps_its_pictures_lists_and_lines() {
        let made = |answer: &str| {
            let front = format!("<table><tr><td colspan=\"2\">{{{{c1::{answer}}}}}</td></tr></table>");
            shape(CardKind::Cloze, &front, "", "").asked(Some(CardKind::Typed)).unwrap().back
        };
        for html in [
            r#"<img src="heart.png">"#,
            "Paris<br>(<b>Seine</b>)",
            "<ul><li>heat</li><li>stir</li></ul>",
            "one\ntwo",
        ] {
            assert_eq!(made(html), html);
        }
        // Words alone show there sign for sign, as they do in code.
        assert_eq!(made("a*b*c"), r"a\*b\*c");
        assert_eq!(made("- 5"), r"\- 5");
        assert_eq!(made("*one* &amp; two"), r"\*one\* & two");
        assert_eq!(made("a &lt; b\n- 5"), "a \\< b\n\\- 5");
        assert_eq!(made("$x^2$"), "$x^2$", "maths stays maths");
        assert_eq!(made("$5 or $6"), r"\$5 or \$6");
        assert_eq!(made("&#36;x&#36; is $x$"), r"\$x$ is $x$", "a dollar written as HTML is a dollar");
        assert_eq!(made("$$ x^2 $$ here"), "$$ x^2 $$ here");
        // Maths among words stays maths, and only the words are escaped.
        assert_eq!(made(r"the *area* is $\pi r^2$"), r"the \*area\* is $\pi r^2$");
        assert_eq!(made(r"$\frac{1}{2}$ kg &amp; $b_1$, $5"), r"$\frac{1}{2}$ kg & $b_1$, \$5");
        assert_eq!(made("$$x$$ &lt; 5"), r"$$x$$ \< 5");
        assert_eq!(made("$a &lt; b$"), "$a < b$");
        assert_eq!(made("so $a\n- b$"), "so $a - b$", "no line of it opens a list");
        assert_eq!(made("`$(a)` or `$(b)`"), r"\`\$(a)\` or \`\$(b)\`", "code typed as Markdown is");
        // An address is one, whatever dollars are in it.
        assert_eq!(made("see https://a.org/o?$f=a&$t=5 or $x$"), "see <https://a.org/o?$f=a&$t=5> or $x$");
        // Beside a tag, all of it is as it was written.
        for html in ["<b>Area</b> if $a < b$", r"<code>echo \$HOME</code>"] {
            assert_eq!(made(html), html);
        }
    }

    /// Every short text of the signs that matter: the back shows its words as
    /// they are and its maths as maths, whatever stands beside what.
    #[test]
    fn a_back_shows_every_dollar_of_a_block_of_html_as_words_or_maths() {
        const SIGNS: [&str; 8] = ["$", "&#36;", "x", "5", " ", "\\", "`", "("];
        const LONG: u32 = 6;
        for n in 0..SIGNS.len().pow(LONG) {
            let shown: String = (0..LONG).map(|at| SIGNS[n / SIGNS.len().pow(at) % SIGNS.len()]).collect();
            let answer = ClozeAnswer { text: format!("x {shown} x").into(), reads: Reads::Html };
            let show = |piece| match piece {
                Piece::Words(words) => html_text(words),
                Piece::Maths { dollars, maths } => {
                    let whole = format!("{dollars}{}{dollars}", html_text(maths));
                    match pieces(&whole)[..] {
                        [Piece::Maths { maths, .. }] => maths.to_owned(),
                        _ => whole,
                    }
                }
            };
            let expected: String = pieces(&answer.text).into_iter().map(show).collect();
            assert_eq!(kata_render::plain_text(&outside(&answer)).text, expected, "{shown:?}");
        }
    }

    #[test]
    fn an_address_in_code_keeps_its_entities_as_written() {
        let made =
            |front: &str| shape(CardKind::Cloze, front, "", "").asked(Some(CardKind::Typed)).unwrap().back;
        for shown in [
            "https://a.org/?a=1&amp;b=2",
            "https://a.org/?a=1&copy;b=2",
            "www.a.org/?a=1&amp;b=2",
            r#"<a href="https://a.org/?a=1&amp;b=2">"#,
        ] {
            assert_eq!(kata_render::plain_text(&made(&format!("`{{{{c1::{shown}}}}}`"))).text, shown);
        }
        assert_eq!(made("`{{c1::https://a.org/?a=1&b=2}}`"), "<https://a.org/?a=1&b=2>");
    }

    #[test]
    fn a_cloze_hiding_a_blank_answers_with_the_back_it_is_given() {
        for blank in [" ", "&nbsp;", "&#160;", "\u{a0}"] {
            for front in [
                format!("x {{{{c1::{blank}}}}} y"),
                format!("<table><tr><td>{{{{c1::{blank}}}}} is</td></tr></table>"),
            ] {
                let made = |back: &str| {
                    let made =
                        shape(CardKind::Cloze, &front, back, "note").asked(Some(CardKind::Typed)).unwrap();
                    (made.kind, made.back, made.extra)
                };
                assert_eq!(made("mine"), (CardKind::Typed, "mine".into(), "note".into()), "{front}");
                assert_eq!(
                    made(""),
                    (CardKind::Basic, String::new(), "note".into()),
                    "nothing to type: {front}"
                );
            }
        }
        let two = shape(CardKind::Cloze, "x {{c1:: }} y {{c2::two}}", "", "").asked(Some(CardKind::Typed));
        assert_eq!(two.unwrap().back, "two");
        // Markdown needs an entity's semicolon, as HTML doesn't.
        for (front, back) in [
            ("x {{c1::&nbsp}} y", "&nbsp"),
            ("x {{c1::&#32}} y", "&#32"),
            ("<table><tr><td>{{c1::&amp;nbsp}}</td></tr></table>", "&nbsp"),
            ("x {{c1::![](a.png)}} y", "![](a.png)"),
        ] {
            let made = shape(CardKind::Cloze, front, "", "").asked(Some(CardKind::Typed)).unwrap();
            assert_eq!((made.kind, made.back.as_str()), (CardKind::Typed, back), "{front}");
        }
        // HTML needs none.
        let front = "<table><tr><td>{{c1::&nbsp}} and {{c2::two}}</td></tr></table>";
        let two = shape(CardKind::Cloze, front, "", "").asked(Some(CardKind::Typed));
        assert_eq!(two.unwrap().back, "two");
        // In code it is what the card asks for.
        let code = shape(CardKind::Cloze, "`{{c1::&nbsp;}}`", "", "").asked(Some(CardKind::Typed));
        assert_eq!(code.unwrap().back, r"\&nbsp;");
    }

    #[test]
    fn an_answer_beside_a_block_of_html_shows_as_it_did_in_its_card() {
        let made = |first: &str, second: &str| {
            let cells = format!("<td>{{{{c1::{first}}}}}</td><td>{{{{c2::{second}}}}}</td>");
            let front = format!("<table><tr>{cells}</tr></table>\n\n`{{{{c3::a*b < c}}}}`");
            shape(CardKind::Cloze, &front, "", "").asked(Some(CardKind::Typed)).unwrap().back
        };
        // What follows a block on its line is in it, and Markdown isn't read there.
        for block in
            ["<ul><li>heat</li></ul>", "<pre>a</pre>", "<DIV>a</DIV>", "<center>a</center>", "</li><li>a"]
        {
            assert_eq!(made(block, "x*y*z"), format!("{block}, x*y*z, a*b &lt; c"));
            assert_eq!(made(block, "https://a.org/x_y"), format!("{block}, https://a.org/x_y, a*b &lt; c"));
        }
        // Anywhere else on a line, HTML opens no block.
        for inline in ["<b>heat</b>", "one<br>two", r#"<img src="a.png">"#] {
            assert_eq!(made(inline, "x*y*z"), format!(r"{inline}, x\*y\*z, a\*b \< c"));
        }
        assert_eq!(made("Paris", "<div>Rome</div>"), r"Paris, <div>Rome</div>, a\*b \< c");
    }

    #[test]
    fn markdown_after_a_block_of_html_shows_as_it_did_in_its_card() {
        let made = |blank: &str, second: &str| {
            let front = format!(
                "{blank}<table><tr><td>{{{{c2::<div>one</div>}}}}</td></tr></table>\n\n{{{{c3::{second}}}}}"
            );
            shape(CardKind::Cloze, &front, "", "").asked(Some(CardKind::Typed)).unwrap().back
        };
        for blank in ["", "{{c1:: }}\n\n"] {
            for (second, shown) in [
                ("**two**", "<strong>two</strong>"),
                ("`a<b`", "<code>a&lt;b</code>"),
                ("a & b", "a &amp; b"),
                ("two", "two"),
                ("<b>two</b>", "<b>two</b>"),
                // As in its line, where no sign opens a list or a rule.
                ("- *two*", "- <em>two</em>"),
                ("___", "___"),
                // A picture's name is as the importer looks for it.
                ("<abbr title='it&#x27;s'>x</abbr> *a*", "<abbr title='it&#x27;s'>x</abbr> <em>a</em>"),
                ("it's ![](b's.png)", r#"it's <img src="b's.png" alt="" />"#),
                ("`a::b` & c", "<code>a::b</code> &amp; c"),
            ] {
                assert_eq!(made(blank, second), format!("<div>one</div>, {shown}"));
            }
        }
    }

    /// Lines of Markdown may open a block of their own or end that of the HTML, so
    /// they stay as they are.
    #[test]
    fn lines_beside_a_block_of_html_are_kept_as_written() {
        let made = |first: &str, second: &str| {
            let front =
                format!("<table><tr><td>{{{{c1::{first}}}}}</td></tr></table>\n\nx {{{{c2::{second}}}}}");
            shape(CardKind::Cloze, &front, "", "").asked(Some(CardKind::Typed)).unwrap().back
        };
        for lines in
            ["so\n\n> ```\n> b*c = 2\n> ```", "x:\n\n    a*b*c\n\n    d*e*f", "one \\*a\\*\nx\\*y\\*z"]
        {
            assert_eq!(made("<div>one</div>", lines), format!("<div>one</div>, {lines}"));
        }
        // A block that ends within its answer leaves the rest to be read as Markdown.
        assert_eq!(made("<pre>a</pre>\nb", r"x\*y\*z"), "<pre>a</pre>\nb, x\\*y\\*z");
        assert_eq!(made("<pre>a</pre>", r"x\*y\*z"), "<pre>a</pre>, x*y*z");
    }

    #[test]
    fn only_a_block_of_code_stands_apart_from_the_answers_beside_it() {
        let made = |first: &str| {
            let front = format!("{{{{c1::{first}}}}}\n\nor {{{{c2::two}}}}");
            shape(CardKind::Cloze, &front, "", "").asked(Some(CardKind::Typed)).unwrap().back
        };
        assert_eq!(made("```\nlet a;\n```"), "```\nlet a;\n```\n\ntwo");
        assert_eq!(made("```rust\nlet a;\n```"), "```rust\nlet a;\n```\n\ntwo");
        // Three marks open code inside a line too, where a mark follows on it.
        assert_eq!(made("```a``b``` here"), "```a``b``` here, two");
        assert_eq!(made("```"), "```, two", "marks alone are no block");
        // Wherever in the answer it is, and whichever marks it has.
        assert_eq!(made("\n```\nlet a;\n```\n"), "\n```\nlet a;\n```\n\n\ntwo");
        assert_eq!(made("so:\n```\nlet a;\n```"), "so:\n```\nlet a;\n```\n\ntwo");
        assert_eq!(made("~~~\nlet a;\n~~~"), "~~~\nlet a;\n~~~\n\ntwo");
    }

    #[test]
    fn a_cloze_type_with_no_cloze_comes_in_only_as_another_kind() {
        let none = || shape(CardKind::Cloze, "plain", "", "note");
        assert_eq!(none().asked(None), Err(SkipWhy::NoCloze));
        assert_eq!(none().asked(Some(CardKind::Cloze)), Err(SkipWhy::NoCloze));
        assert_eq!(none().asked(Some(CardKind::Basic)).unwrap().kind, CardKind::Basic);
        assert_eq!(shape(CardKind::Basic, "", "b", "").asked(None), Err(SkipWhy::EmptyFront));
    }

    #[test]
    fn answers_follow_the_kind_a_card_becomes() {
        let cloze = PromptKey::cloze(3).unwrap();
        let second = Askers::only(1);
        assert_eq!(prompt_for(CardKind::Cloze, 2, second, true), Some(cloze));
        assert_eq!(prompt_for(CardKind::Basic, 1, second, true), Some(PromptKey::Front));
        assert_eq!(prompt_for(CardKind::Basic, 2, second, true), None);
        assert_eq!(prompt_for(CardKind::Reversed, 1, Askers::FIRST, false), Some(PromptKey::Back));
        assert_eq!(prompt_for(CardKind::Basic, 1, Askers::FIRST, false), None);
        assert_eq!(prompt_for(CardKind::Cloze, u32::MAX, Askers::FIRST, true), None);
    }
}
