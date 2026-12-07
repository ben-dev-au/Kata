// SPDX-License-Identifier: AGPL-3.0-or-later
//! Clozes in prose and inline code.

mod common;
use common::{
    BUDGET, SENTINELS, Stopwatch, Tok, assert_balanced, assert_linear, assert_safe, cloze_text, tokens,
};
use kata_render::{Fallback, Renderer, cloze_numbers};
use std::collections::BTreeSet;

fn render(text: &str) -> String {
    checked(Renderer::new().render(text, true))
}

/// `html` after checking it is safe, balanced and free of sentinels.
fn checked(html: String) -> String {
    assert_safe(&html);
    assert_balanced(&html);
    assert!(!html.contains(SENTINELS), "sentinel left in {html:?}");
    html
}

fn data_cloze_numbers(html: &str) -> BTreeSet<u16> {
    tokens(html)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Start { attrs, .. } => {
                attrs.into_iter().find(|(k, _)| k == "data-cloze").map(|(_, v)| v.parse().unwrap())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn simple_cloze_is_a_marked_span() {
    let html = render("The {{c1::sun}} is hot.");
    assert_eq!(
        html,
        "<p>The <span class=\"kata-cloze\" data-cloze=\"1\" data-first=\"\">sun</span> is hot.</p>\n"
    );
}

#[test]
fn hint_moves_to_an_attribute() {
    let html = render("{{c2::Canberra::a capital}}");
    assert!(html.contains(r#"data-cloze="2" data-first="" data-hint="a capital">Canberra</span>"#), "{html}");
    assert!(!html.contains(">a capital<"), "{html}");
}

#[test]
fn hint_is_escaped() {
    let html = render(r#"{{c1::x::say "hi" & 1 < 2}}"#);
    let (inside, _) = cloze_text(&html, 1);
    assert_eq!(inside, "x");
    let hint = tokens(&html).into_iter().find_map(|t| match t {
        Tok::Start { attrs, .. } => attrs.into_iter().find(|(k, _)| k == "data-hint").map(|(_, v)| v),
        _ => None,
    });
    assert_eq!(hint.as_deref(), Some(r#"say "hi" & 1 < 2"#), "{html}");
}

#[test]
fn markup_in_a_hint_is_cleaned_first() {
    let html = render(r#"{{c1::x::"><img src=y onerror=alert(1)>}}"#);
    assert!(!html.contains("onerror"), "{html}");
}

#[test]
fn cloze_in_a_footnote_keeps_its_number() {
    let html = render("Text {{c1::one}}.[^n]\n\n[^n]: Note {{c2::two}}.\n\nMore {{c3::three}}.");
    for (number, word) in [(1, "one"), (2, "two"), (3, "three")] {
        let (inside, _) = cloze_text(&html, number);
        assert_eq!(inside, word, "{html}");
    }
}

#[test]
fn separator_inside_inline_code_is_part_of_the_answer() {
    let html = render("`{{c1::std::io::Read}}`");
    let (inside, outside) = cloze_text(&html, 1);
    assert_eq!(inside, "std::io::Read");
    assert_eq!(outside.trim(), "");
    assert!(!html.contains("data-hint"), "{html}");
}

/// Formatting, code and links in a hint become their text, so the hint stays
/// a hint (a hint is plain text, shown on its own).
#[test]
fn formatting_in_a_hint_becomes_its_text() {
    for (text, hint) in [
        ("{{c1::a::b **c**}}", "b c"),
        ("{{c1::a::*hint*}}", "hint"),
        ("{{c1::a::~~old~~ _new_}}", "old new"),
        ("{{c1::a::**bold *and em***}}", "bold and em"),
        ("{{c1::a::see `Vec<T>`}}", "see Vec&lt;T&gt;"),
        ("{{c1::a::[docs](https://e.org) here}}", "docs here"),
    ] {
        let html = render(text);
        assert!(html.contains(&format!(r#"data-hint="{hint}""#)), "{text}: {html}");
        let (inside, _) = cloze_text(&html, 1);
        assert_eq!(inside, "a", "{text}: {html}");
    }
}

/// Formatting that runs past a hint's end is left as it is, and the `::`
/// stays in the answer.
#[test]
fn formatting_past_a_hint_s_end_stays() {
    let html = render("*{{c1::a::b* c}}");
    assert!(!html.contains("data-hint"), "{html}");
    let html = render("{{c1::a::*b}} c*");
    assert!(!html.contains("data-hint"), "{html}");
}

/// Raw HTML in a hint is dropped and its text kept, as formatting is, so
/// the hint stays a hint (owner decision 16: the tag split the hint off, and
/// the whole of it became the answer).
#[test]
fn raw_html_in_a_hint_becomes_its_text() {
    for (text, answer, hint) in [
        ("{{c1::Paris::<b>capital</b> of France}}", "Paris", "capital of France"),
        ("{{c1::a::<span class=\"x\">b</span> c}}", "a", "b c"),
        ("{{c1::a::b<!-- note --> c}}", "a", "b c"),
        ("{{c1::a::*<b>bold</b>* d}}", "a", "bold d"),
    ] {
        let html = render(text);
        assert!(html.contains(&format!(r#"data-hint="{hint}""#)), "{text}: {html}");
        let (inside, _) = cloze_text(&html, 1);
        assert_eq!(inside, answer, "{text}: {html}");
        assert!(!html.contains("<b>") && !html.contains("<span class=\"x\""), "{text}: {html}");
    }
}

/// A line break or an image keeps a hint from standing, written as raw
/// HTML or as Markdown: a hint is one line of text.
#[test]
fn a_break_or_image_keeps_a_hint_from_standing() {
    for text in
        ["{{c1::a::x\\\ny}}", "{{c1::a::x<br>y}}", "{{c1::a::x ![i](u) y}}", "{{c1::a::x <img src=\"u\"> y}}"]
    {
        let html = render(text);
        assert!(!html.contains("data-hint"), "{text}: {html}");
    }
}

/// Raw HTML after a `::` that can't stand as a hint (a tag of the card's
/// own, formatting or a hard line break comes before the cloze's end) is
/// kept, as the `::` is.
#[test]
fn raw_html_in_a_broken_hint_stays() {
    for text in ["{{c1::a::<b>x</b> *y}} z*", "*{{c1::a::b* <i>c</i>}}", "{{c1::a::<b>x</b>\\\ny}}"] {
        let html = render(text);
        assert!(!html.contains("data-hint"), "{text}: {html}");
        assert!(html.contains("<b>x</b>") || html.contains("<i>c</i>"), "{text}: {html}");
    }
}

/// Maths after a `::` is never dropped: Kata's own maths markup is not the
/// card's raw HTML (found by review: `$y$` in a hint was deleted).
#[test]
fn maths_in_a_hint_is_kept() {
    for text in ["{{c1::a::$y$ z}}", "{{c1::a::z $y$}}", "{{c1::a::*$y$* z}}", "{{c1::a::$$y$$}}"] {
        let html = render(text);
        assert!(html.contains("kata-math") && !html.contains("data-hint"), "{text}: {html}");
    }
}

/// Nothing is dropped from a `::` the finishing pass won't take as a hint:
/// one inside the card's own `<code>`, or whose cloze opens where it can't
/// be seen (found by review: the tags went, and the hint failed anyway).
#[test]
fn tags_after_a_hidden_or_literal_hint_stay() {
    for text in [
        "<code>{{c1::a::<b>x</b> y}}</code>",
        "q <pre>{{c1::a::<b>x</b> y}}</pre>",
        "![{{c1::a](u)::<b>x</b>}}",
    ] {
        let html = render(text);
        assert!(html.contains("<b>x</b>"), "{text}: {html}");
    }
}

/// What a script or style in a hint holds is no text of the card's, so it
/// goes with its tags (found by review: the hint read `alert(1)`).
#[test]
fn script_in_a_hint_goes_whole() {
    let html = render("{{c1::a::<script>alert(1)</script>b <style>p{}</style>c}}");
    assert!(html.contains(r#"data-hint="b c""#), "{html}");
}

/// A `::` inside a style in a hint loses nothing: the hint is refused and
/// the rest of the field stays (found by review: the field after it went).
#[test]
fn a_marker_in_a_style_in_a_hint_loses_nothing() {
    for text in [
        "{{c1::x::<style>p::before{content:\"a\"}</style> y}}\n\nNext paragraph",
        "{{c1::a::<b>x</b> y <style>a::b</style>}} after\n\nNext paragraph",
    ] {
        let html = render(text);
        assert!(html.contains("Next paragraph"), "{text}: {html}");
    }
}

/// A hint the card's own code holds, however the code was opened, keeps
/// its tags (found by review: code carried across blocks lost them).
#[test]
fn a_hint_in_code_across_blocks_keeps_its_tags() {
    for text in [
        "p <code>x\n\ny {{c1::a::<b>x</b> z}}</code>",
        "q <pre>x\n\n{{c1::a::<b>x</b> z}}",
        "- <code>x\n  - {{c1::a::<b>x</b> z}}",
        "<code>\n\n{{c1::a::<b>x</b> z}}",
    ] {
        let html = render(text);
        assert!(html.contains("<b>x</b>"), "{text}: {html}");
    }
}

/// A cloze opened in inline code or maths still gets its hint (found by
/// review: lost).
#[test]
fn a_cloze_opened_in_code_keeps_its_hint() {
    let html = render("`{{c1::a`::*x* y}}");
    assert!(html.contains(r#"data-hint="x y""#), "{html}");
}

/// A tag the hint doesn't close stays where it is, so the formatting around
/// the cloze never changes (before, `</b>` went and the bold ran on).
#[test]
fn a_tag_closed_past_the_hint_stays() {
    let html = render("<b>z {{c1::a::x</b> y}} w");
    assert!(html.contains("a::x") && !html.contains("data-hint"), "{html}");
    assert!(html.contains("</b>") && html.find("</b>") < html.find(" w"), "{html}");
}

/// Whatever the sanitiser drops whole goes from a hint too, and formatting
/// beside it is still dropped (found by review: noscript shown, a
/// formatted script refused the hint).
#[test]
fn hidden_elements_go_from_a_hint() {
    for (text, hint) in [
        ("{{c1::a::<noscript>N</noscript> y}}", " y"),
        ("{{c1::a::<template>T</template> y}}", " y"),
        ("{{c1::a::<b>z</b><script>*x*</script> y}}", "z y"),
    ] {
        let html = render(text);
        assert!(html.contains(&format!(r#"data-hint="{hint}""#)), "{text}: {html}");
    }
}

/// Formatting after a `::` that can't stand as a hint keeps its look, as
/// the `::` stays (found while dropping tags from hints: it was flattened).
#[test]
fn formatting_in_a_broken_hint_stays() {
    let html = render("*{{c1::a::b* **c**}}");
    assert!(!html.contains("data-hint") && html.contains("<strong>c</strong>"), "{html}");
}

/// Raw HTML in the answer is kept.
#[test]
fn raw_html_in_an_answer_stays() {
    let html = render("{{c1::<b>Paris</b>::capital}}");
    assert!(html.contains("<b>Paris</b>"), "{html}");
    assert!(html.contains(r#"data-hint="capital""#), "{html}");
}

/// Formatting after a hint's cloze is untouched.
#[test]
fn formatting_after_a_hint_is_untouched() {
    let html = render("{{c1::a::b}} **c**");
    assert!(html.contains(r#"data-hint="b""#) && html.contains("<strong>c</strong>"), "{html}");
}

/// Each cloze hides exactly its answer, one-letter answers too (found by
/// review: those went unchecked), and leaves the rest showing.
#[test]
fn overlapping_markup_stays_well_formed() {
    let compact = |s: &str| s.split_whitespace().collect::<String>();
    for (text, hidden, shown) in [
        ("**{{c1::bold** more}}", "boldmore", ""),
        ("{{c1::para one\n\npara two}}", "paraoneparatwo", ""),
        ("- {{c1::one\n- two}}", "onetwo", ""),
        ("*a {{c1::b* c}}", "bc", "a"),
    ] {
        let html = render(text);
        let (inside, outside) = cloze_text(&html, 1);
        assert_eq!(compact(&inside), hidden, "{text}: {html}");
        assert_eq!(compact(&outside), shown, "{text}: {html}");
    }
}

#[test]
fn empty_answer_still_marks_its_place() {
    let html = render("Before {{c1::}} after");
    assert!(html.contains(r#"<span class="kata-cloze" data-cloze="1" data-first=""></span>"#), "{html}");
}

#[test]
fn every_occurrence_marks_its_first_run() {
    let html = render("{{c1::a}} and {{c1::b}}");
    assert_eq!(html.matches("data-first").count(), 2, "{html}");
}

#[test]
fn basic_cards_show_cloze_syntax() {
    let html = Renderer::new().render("{{c1::x}}", false);
    assert_eq!(html, "<p>{{c1::x}}</p>\n");
}

#[test]
fn forged_cloze_spans_are_removed() {
    let html = render(r#"<span class="kata-cloze" data-cloze="9">fake</span> {{c1::real}}"#);
    assert_eq!(data_cloze_numbers(&html), BTreeSet::from([1]), "{html}");
}

#[test]
fn clozes_in_attributes_leave_no_sentinels() {
    for text in
        ["[link]({{c1::https://example.com}})", "![{{c1::alt}}](a.png)", "<abbr title=\"{{c1::t}}\">x</abbr>"]
    {
        render(text);
    }
}

#[test]
fn rendered_clozes_match_prompts() {
    for text in [
        "{{c1::a}} {{c3::b}}",
        "{{c1::a {{c2::b}} c}}",
        "{{c1::never closed",
        "`{{c4::code}}` and {{c5::text::hint}}",
        "**{{c1::bold** more}}",
        "{{c1::fn f() { x }}}",
    ] {
        let html = render(text);
        let prompts: BTreeSet<u16> = cloze_numbers(text).into_iter().map(std::num::NonZero::get).collect();
        assert_eq!(data_cloze_numbers(&html), prompts, "{text:?} gave {html}");
    }
}

#[test]
fn thousand_clozes() {
    let text = (1..=1000)
        .map(|n| format!("Item {{{{c{n}::answer {n}::hint {n}}}}}."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let start = Stopwatch::now();
    drop(Renderer::new().render(&text, true));
    assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
    let html = render(&text);
    assert_eq!(data_cloze_numbers(&html).len(), 1000);
}

fn unhideable(text: &str) -> Vec<u16> {
    Renderer::new().render_field(text, true).unhideable.into_iter().map(std::num::NonZero::get).collect()
}

#[test]
fn clozes_that_cannot_be_hidden_are_reported() {
    for text in [
        "![{{c1::cat}}](cat.png)",
        "<!-- {{c1::x}} -->",
        "[t]({{c1::https://a.com}})",
        "{{c1::shown}} and ![{{c1::leaked}}](x.png)",
        "<style>{{c1::x}}</style>",
    ] {
        assert_eq!(unhideable(text), [1], "{text}");
    }
}

#[test]
fn hidden_clozes_are_not_reported() {
    for text in [
        "{{c1::a}} and {{c2::b}}",
        "`{{c1::code}}`",
        "$x = {{c1::2}}$",
        "Text.[^n]\n\n[^n]: {{c1::note}}",
        "plain",
    ] {
        assert_eq!(unhideable(text), Vec::<u16>::new(), "{text}");
    }
}

#[test]
fn render_field_html_matches_render() {
    let text = "The {{c1::sun}} is **hot**.";
    let renderer = Renderer::new();
    assert_eq!(renderer.render_field(text, true).html, renderer.render(text, true));
    assert!(renderer.render_field("![{{c1::a}}](x.png)", false).unhideable.is_empty());
}

/// For each start tag named `name`, whether it sits inside a cloze span.
fn tags_in_clozes(html: &str, name: &str) -> Vec<bool> {
    let mut stack: Vec<bool> = Vec::new();
    let mut found = Vec::new();
    for tok in tokens(html) {
        match tok {
            Tok::Start { name: tag, attrs } => {
                if tag == name {
                    found.push(stack.contains(&true));
                }
                if !["br", "hr", "img", "input", "wbr"].contains(&tag.as_str()) {
                    stack.push(attrs.iter().any(|(k, v)| k == "class" && v == "kata-cloze"));
                }
            }
            Tok::End { .. } => {
                stack.pop();
            }
            Tok::Text(_) => {}
        }
    }
    found
}

#[test]
fn elements_inside_a_cloze_are_hidden_with_it() {
    for (text, tag) in [
        ("{{c1::![Paris](paris.jpg)}}", "img"),
        (r#"{{c1::<img src="p.png">}}"#, "img"),
        ("{{c1::[Paris](https://en.wikipedia.org/wiki/Paris)}}", "a"),
        (r#"{{c1::<abbr title="Paris">P</abbr>}}"#, "abbr"),
        ("{{c1::\n- [x] done\n}}", "input"),
        ("{{c1::a  \nb}}", "br"),
        ("{{c1::spanning **two** words}}", "strong"),
    ] {
        let html = render(text);
        let found = tags_in_clozes(&html, tag);
        assert!(!found.is_empty() && found.iter().all(|&inside| inside), "{text}: {html}");
    }
}

#[test]
fn many_elements_inside_a_cloze_are_linear() {
    let field = |n| format!("{{{{c1::{}}}}}", "<em>x</em>".repeat(n));
    let renderer = Renderer::new();
    checked(assert_linear(field, 20_000, |text| renderer.render(text, true)));
}

/// Nesting this deep shows its raw HTML as text, quickly, so the cloze
/// holds text and `segment` never sees the nesting (its own growth on deep
/// nesting is timed in its unit tests).
#[test]
fn very_deep_elements_in_a_cloze_fall_back_quickly() {
    let (open, close) = ("<em>".repeat(20_000), "</em>".repeat(20_000));
    for field in [format!("{{{{c1::{open}x{close}}}}}"), format!("{{{{c1::{open}x}}}}{close}")] {
        let start = Stopwatch::now();
        let rendered = Renderer::new().render_field(&field, true);
        assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
        assert_eq!(rendered.fallback, Fallback::RawHtmlAsText);
        let html = checked(rendered.html);
        assert!(html.contains("kata-cloze") && html.contains("&lt;em&gt;"), "{}", &html[..200]);
    }
}

#[test]
fn a_web_address_as_the_answer_is_hidden_whole() {
    for text in [
        "Docs: {{c1::https://docs.example.org/guide}}",
        "{{c1::see https://x.example}}",
        "{{c1::https://x.example::a site}}",
    ] {
        let html = render(text);
        let found = tags_in_clozes(&html, "a");
        assert!(!found.is_empty() && found.iter().all(|&inside| inside), "{text}: {html}");
    }
    let html = render("Docs: {{c1::https://docs.example.org/guide}}");
    assert!(html.contains(r#"href="https://docs.example.org/guide""#), "{html}");
    let html = render("{{c1::https://x.example::a site}}");
    assert!(html.contains(r#"data-hint="a site""#), "{html}");
    assert!(html.contains(r#"href="https://x.example""#), "{html}");
}

/// Inside code, a hidden answer hides its line breaks and indentation too,
/// so the blank doesn't give away the answer's shape.
#[test]
fn a_multi_line_code_answer_hides_its_shape() {
    let html = render("```python\ndef f():\n{{c1::    a = 1\n\n    return a}}\n```");
    assert_eq!(cloze_text(&html, 1).0, "    a = 1\n\n    return a", "{html}");
}

/// Between table cells there is nowhere a span may go.
#[test]
fn no_span_lands_between_table_cells() {
    let html = render("<table><tr><td>{{c1::a</td> <td>b}}</td></tr></table>");
    assert!(!html.contains("</td><span") && !html.contains("<tr><span"), "{html}");
}

/// Display maths is a block, so the cloze around it is a block too.
#[test]
fn display_maths_in_a_cloze_is_wrapped_in_a_block() {
    let html = render("```math\n{{c1::E=mc^2}}\n```");
    assert!(
        html.starts_with(r#"<div class="kata-cloze" data-cloze="1" data-first=""><div class="kata-math""#),
        "{html}"
    );
    assert!(html.trim_end().ends_with("</div></div>"), "{html}");
}

/// A cloze doesn't change what Markdown links: `www.` addresses link inside
/// a cloze just as they do outside one.
#[test]
fn a_www_address_in_a_cloze_still_links() {
    for text in
        ["{{c1::www.example.org}}", "see {{c1::www.example.org/a}} now", "{{c1::www.example.org::a site}}"]
    {
        let html = render(text);
        let found = tags_in_clozes(&html, "a");
        assert!(!found.is_empty() && found.iter().all(|&inside| inside), "{text}: {html}");
        assert!(html.contains(r#"href="http://www.example.org"#), "{text}: {html}");
    }
    assert!(render("{{c1::www.example.org::a site}}").contains(r#"data-hint="a site""#));
}

#[test]
fn many_www_addresses_in_clozes_are_linear() {
    let input = |n| "{{c1::www.example.org}} ".repeat(n);
    let renderer = Renderer::new();
    checked(assert_linear(input, 20_000, |text| renderer.render(text, true)));
}

#[test]
fn a_www_hint_stays_a_hint() {
    let html = render("{{c1::answer::www.hint.org}}");
    assert!(html.contains(r#"data-hint="www.hint.org""#), "{html}");
    assert!(!html.contains("<a ") && !html.contains("::"), "{html}");
}

#[test]
fn every_www_answer_links() {
    for text in ["{{c1::www.}} {{c2::www.b.com}}", "{{c1::www.a.com}}{{c2::www.b.com}}"] {
        let html = render(text);
        assert!(html.contains(r#"href="http://www.b.com""#), "{text}: {html}");
    }
}

/// A line holding only a marker (`{{c1::` above a block, `}}` below it)
/// leaves no empty paragraph behind.
#[test]
fn a_marker_line_leaves_no_empty_paragraph() {
    let html = render("{{c1::\n\n- one\n- two\n\n}}");
    assert!(!html.contains("<p></p>"), "{html}");
    assert!(
        html.contains(r#"<li><span class="kata-cloze" data-cloze="1" data-first="">one</span></li>"#),
        "{html}"
    );
}

/// A plain-text hint holding an address stays a hint: addresses in a hint
/// are not linked.
#[test]
fn hints_with_addresses_stay_hints() {
    for (text, hint) in [
        ("{{c1::answer::(www.hint.org)}}", "(www.hint.org)"),
        ("{{c1::answer:: www.hint.org}}", " www.hint.org"),
        ("{{c1::answer::https://hint.org}}", "https://hint.org"),
    ] {
        let html = render(text);
        assert!(html.contains(&format!(r#"data-hint="{hint}""#)), "{text}: {html}");
        assert!(!html.contains("<a ") && !html.contains("::"), "{text}: {html}");
    }
}

/// Links never cross a cloze marker, so formatting and punctuation around
/// an address in a cloze behave as they do outside one.
#[test]
fn links_in_clozes_keep_their_surroundings() {
    let html = render("{{c1::**www.a.com**}}");
    assert!(html.contains(r#"<strong><a href="http://www.a.com""#), "{html}");
    assert!(!html.contains("**"), "{html}");
    let html = render("{{c1::(www.a.com)}}");
    assert!(html.contains(r#"href="http://www.a.com" "#) && html.contains(">)</span>"), "{html}");
    let html = render("see {{c1::https://x.example/a}}, then");
    assert!(html.contains(r#"href="https://x.example/a""#), "{html}");
}

/// Each link's text inside `html`, with its address.
fn links(html: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut open: Option<(String, String)> = None;
    for tok in tokens(html) {
        match tok {
            Tok::Start { name, attrs } if name == "a" => {
                let href = attrs.into_iter().find(|(k, _)| k == "href").map_or_else(String::new, |(_, v)| v);
                open = Some((href, String::new()));
            }
            Tok::Text(t) => {
                if let Some((_, shown)) = &mut open {
                    shown.push_str(&t);
                }
            }
            Tok::End { name } if name == "a" => found.extend(open.take()),
            _ => {}
        }
    }
    found
}

/// Only bare addresses become links. Escaped link syntax stays text, so a
/// link never shows one address and goes to another. (comrak links
/// `www.a.com\](...)` after `[`; the sanitiser drops that bad address,
/// leaving an `<a>` with no `href`, which is plain text to a browser: not
/// a link, not focusable, going nowhere. That outcome is the intended one.)
#[test]
fn escaped_link_syntax_stays_text() {
    for text in [
        r"\[a\](http://x.com)",
        r"\[www.a.com\](http://other.example)",
        r"\[x\](//other.example/@)",
        "&#91;a&#93;(http://x.com)",
        r"{{c1::\[www.a.com\](http://other.example)}}",
        r"{{c1::x}} \[a\](http://x.com)",
    ] {
        let html = render(text);
        // An `<a>` with no address is inert text, not a link: skip it.
        for (href, shown) in links(&html).into_iter().filter(|(href, _)| !href.is_empty()) {
            let plain =
                href.strip_prefix("http://").or_else(|| href.strip_prefix("mailto:")).unwrap_or(&href);
            assert!(plain == shown || href == shown, "{text}: link to {href} shows {shown:?}: {html}");
        }
    }
}

/// An address holding Markdown characters is linked whole, as comrak links
/// it, in a field with clozes or without.
#[test]
fn addresses_with_markdown_characters_link_whole() {
    for (text, href) in [
        ("https://a.com/a*b*c", "https://a.com/a*b*c"),
        ("www.a.com/~user~x", "http://www.a.com/~user~x"),
        ("https://a.com/?q=$x$", "https://a.com/?q=$x$"),
        // comrak leaves a closing `_` out of the address, as GitHub does.
        ("https://x.com/_u_", "https://x.com/_u"),
        ("https://a.com/`x`", "https://a.com/%60x%60"),
        ("{{c1::x}} https://a.com/a*b*c", "https://a.com/a*b*c"),
        ("{{c1::x}} www.a.com/~user~x", "http://www.a.com/~user~x"),
    ] {
        let html = render(text);
        assert!(html.contains(&format!(r#"href="{href}""#)), "{text}: {html}");
        assert!(
            !html.contains("<em>") && !html.contains("<del>") && !html.contains("<code>"),
            "{text}: {html}"
        );
    }
    for text in ["see<www.a.com>", "x<www.a.com", "$x$www.a.com"] {
        let html = render(text);
        assert!(!html.contains("<a"), "{text}: {html}");
    }
}

/// An address on the hint's second line keeps the hint whole.
#[test]
fn an_address_after_a_line_break_in_a_hint_stays_in_the_hint() {
    let html = render("{{c1::a::b\nwww.a.com}}");
    assert!(html.contains("data-hint=\"b\nwww.a.com\""), "{html}");
    assert!(!html.contains("<a "), "{html}");
}

/// An address straight after a cloze links, as it would after a space.
#[test]
fn an_address_straight_after_a_cloze_links() {
    let html = render("{{c1::x}}www.a.com");
    assert!(html.contains(r#"href="http://www.a.com""#), "{html}");
}

/// Addresses end at their cloze in every kind of block, and with any line
/// ending.
#[test]
fn links_end_at_clozes_in_every_block() {
    for text in [
        "- {{c1::**www.a.com**}}",
        "> see {{c1::(www.a.com)}}",
        "| a |\n|---|\n| {{c1::**www.a.com**}} |",
        "x[^1]\n\n[^1]: {{c1::(www.a.com)}}",
        "one\r\ntwo {{c1::(www.a.com)}}\r\n",
        "one\rtwo {{c1::(https://a.com/b)}}",
        "1. x\n\n   > {{c1::**https://a.com/b**}}",
    ] {
        let html = render(text);
        // Footnotes add their own links, to `#` targets.
        let found: Vec<_> = links(&html).into_iter().filter(|(href, _)| !href.starts_with('#')).collect();
        assert_eq!(found.len(), 1, "{text:?}: {html}");
        let (href, shown) = &found[0];
        assert!(["http://www.a.com", "https://a.com/b"].contains(&href.as_str()), "{text:?}: {html}");
        assert!(!shown.contains(['*', ')']), "{text:?}: {html}");
        assert!(!html.contains('\t') && !html.contains("**"), "{text:?}: {html}");
    }
}

/// A card's own tabs stay. Where a tab already sits before a marker, the
/// address still ends at the cloze, keeping what comes before the marker.
#[test]
fn tabs_in_a_card_stay() {
    let html = render("a\tb {{c1::**www.a.com**}}");
    assert!(html.contains("a\tb") && html.contains(r#"<strong><a href="http://www.a.com""#), "{html}");
    let html = render("{{c1::https://a.com/b\t}} and `x\t{{c2::y}}`");
    assert!(html.contains(r#"href="https://a.com/b""#) && html.contains("x\t"), "{html}");
}

/// Measured by growth, not a fixed time: alone it took 3.2 s of a 5 s
/// budget in a debug build, and failed beside other tests (found by
/// review).
#[test]
fn many_addresses_ending_at_clozes_are_linear() {
    let input = |n| "{{c1::(https://a.com/x)}} ".repeat(n);
    let renderer = Renderer::new();
    let html = checked(assert_linear(input, 20_000, |text| renderer.render(text, true)));
    assert!(!html.contains("x)\""), "an address kept its bracket");
}

/// Found by review round 4: cases where an address still ran into its cloze,
/// or where the break changed something else.
#[test]
fn addresses_end_at_clozes_whatever_else_the_card_holds() {
    // A card's own tab before a marker.
    for text in ["-\t{{c1::**www.a.com**}}", "a\t{{c2::y}} {{c1::**www.a.com**}}"] {
        let html = render(text);
        assert!(html.contains(r#"<strong><a href="http://www.a.com""#), "{text:?}: {html}");
    }
    assert!(render("a\t{{c2::y}} {{c1::**www.a.com**}}").contains("a\t"));
    // An escape after the address that comrak drops.
    let html = render("a\n|-|\n{{c1::**www.a.com**}}\\|x");
    assert!(html.contains(r#"<strong><a href="http://www.a.com""#), "{html}");
    // An address that was inside another's text until that one was ended.
    let html = render("see www.a.com{{c1::y}}(**www.b.com**{{c2::z}})");
    assert!(html.contains(r#"<strong><a href="http://www.b.com""#), "{html}");
    // A tab written as an entity stays.
    for text in ["a&#9;{{c1::x}} {{c2::(www.a.com)}}", "a&Tab;{{c1::x}} {{c2::(www.a.com)}}"] {
        assert!(render(text).contains("a\t"), "{text}");
    }
}

/// A hint ends at its cloze's close even when the close sits in code or
/// maths, so an address after the cloze still links.
#[test]
fn a_hint_ends_at_a_close_in_code_or_maths() {
    for text in ["{{c1::a::`b}}` www.c.org", "{{c1::a::b $x}}$ www.c.org"] {
        let html = render(text);
        assert!(html.contains(r#"href="http://www.c.org""#), "{text}: {html}");
    }
}

/// An address written with an escape or an entity isn't linked after a
/// cloze, as comrak doesn't link it after a space.
#[test]
fn escaped_addresses_after_a_cloze_stay_text() {
    for text in [r"{{c1::x}}www\.a.com", "{{c1::x}}&#119;ww.a.com", r"{{c1::www\.a.com}}"] {
        let html = render(text);
        assert!(!html.contains("<a "), "{text}: {html}");
    }
}

/// An address written plainly once doesn't make an escaped copy of it
/// elsewhere link too (found by review).
#[test]
fn a_plain_address_never_links_an_escaped_one() {
    for (text, links) in [
        (r"{{c1::x}}www.a.com {{c2::y}}www\.a.com", 1),
        (r"{{c1::x}}www.a.com.org {{c2::y}}www\.a.com", 1),
        (r"`{{c1::x}}www.a.com` {{c2::y}}www\.a.com", 0),
    ] {
        let html = render(text);
        assert_eq!(html.matches("<a ").count(), links, "{html}");
    }
}

/// The `data-hint` attribute of the first cloze, if it has one.
fn hint_of(html: &str) -> Option<String> {
    tokens(html).into_iter().find_map(|t| match t {
        Tok::Start { attrs, .. } => attrs.into_iter().find(|(k, _)| k == "data-hint").map(|(_, v)| v),
        _ => None,
    })
}

/// A footnote reference in a hint keeps the hint from standing, so the note
/// keeps its reference (found by review: the reference went and its note's
/// back link pointed nowhere).
#[test]
fn a_footnote_reference_keeps_a_hint_from_standing() {
    let html = render("a {{c1::b::x[^1] y}} c\n\n[^1]: note");
    assert_eq!(hint_of(&html), None, "{html}");
    assert!(html.contains(r##"<a href="#kata-fn-1" id="kata-fnref-1""##), "{html}");
    for target in [r#"<a id="t">x</a>"#, r#"<sup id="t">x</sup>"#] {
        let html = render(&format!("{{{{c1::a::{target} y}}}} [go](#t)"));
        assert_eq!(hint_of(&html), None, "{target}: {html}");
    }
}

/// Only an `id` attribute counts, not the text ` id="` in another one's
/// value; and maths is found by its class whatever comes before it (found
/// by review).
#[test]
fn attributes_are_read_by_name() {
    assert_eq!(hint_of(&render(r#"{{c1::a::[x](u "b id=") y}}"#)).as_deref(), Some("x y"));
    let html = render(r#"{{c1::a::x <span lang="q class=" class="kata-math">m</span> y}}"#);
    assert_eq!(hint_of(&html), None, "{html}");
}

/// Block HTML ends a paragraph, so it keeps a hint there from standing;
/// where there is no paragraph (a tight list item, a heading, a table cell)
/// it becomes its text. An element with no end tag never does.
#[test]
fn block_html_in_a_hint_stands_only_where_no_paragraph_ends() {
    for block in ["<div>x</div>", "<pre>x</pre>", "<table><tr><td>x</td></tr></table>"] {
        assert_eq!(hint_of(&render(&format!("{{{{c1::a::{block} y}}}}"))), None, "{block}");
    }
    for field in [
        "- {{c1::a::x <pre>p</pre> y}}",
        "# {{c1::a::x <div>p</div> y}}",
        "| h |\n|---|\n| {{c1::a::x <div>p</div> y}} |",
    ] {
        assert_eq!(hint_of(&render(field)).as_deref(), Some("x p y"), "{field}");
    }
    for field in ["- {{c1::a::x <hr> y}}", "{{c1::a::x <input type=checkbox> y}}"] {
        assert_eq!(hint_of(&render(field)), None, "{field}");
    }
}

/// What the sanitiser unwraps shows as text in a hint as it does anywhere,
/// and what it removes whole is gone from the hint too.
#[test]
fn a_hint_shows_what_the_sanitiser_leaves() {
    for tag in ["iframe", "noembed", "noframes"] {
        let html = render(&format!("{{{{c1::a::<{tag}><b>t</b></{tag}> y}}}}"));
        assert_eq!(hint_of(&html).as_deref(), Some("<b>t</b> y"), "{tag}: {html}");
    }
    for tag in ["textarea", "title"] {
        let html = render(&format!("{{{{c1::a::<{tag}>t</{tag}> y}}}}"));
        assert_eq!(hint_of(&html).as_deref(), Some(" y"), "{tag}: {html}");
    }
}

/// A hint that stands changes nothing else in the field: without its
/// `data-hint`, the field renders as it does with no hint at all.
#[test]
fn a_standing_hint_leaves_the_rest_of_the_field_alone() {
    let hints = [
        "<br>x</b>",
        "![i](a.png)x*",
        "x\\\ny*",
        "<input type=checkbox> x</b>",
        "",
        "x",
        "*x*",
        "**x",
        "x*",
        "<b>x</b>",
        "<b>x",
        "x</b>",
        "<a href=\"u\">x</a>",
        "[l](u)",
        "x\ny",
        "`c`",
        "$m$",
        "  \nx",
        "<span>x</span>",
        "a[^1]",
    ];
    // Around the hint, what could pair with its tags or share its notes.
    let around = ["", "x", "<b>x", "x</b>", "**x", "x*", "a[^1]"];
    let note = "\n\n[^1]: n";
    let mut stood = 0;
    for before in around {
        for hint in hints {
            for after in around {
                let with = render(&format!("{before}{{{{c1::ans::{hint}}}}}{after}{note}"));
                let Some(value) = hint_of(&with) else { continue };
                stood += 1;
                let escaped = value
                    .replace('&', "&amp;")
                    .replace('\u{a0}', "&nbsp;")
                    .replace('"', "&quot;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                let attr = format!(r#" data-hint="{escaped}""#);
                let without = render(&format!("{before}{{{{c1::ans}}}}{after}{note}"));
                assert_eq!(with.replacen(&attr, "", 1), without, "{before:?} {hint:?} {after:?}");
            }
        }
    }
    assert!(stood > 300, "only {stood} hints stood");
}

/// An element with no end tag keeps a hint from standing even when a tag
/// opened before the hint closes inside it, so nothing is lost and the
/// card stays balanced (found by review: the break or image went, and the
/// emphasis was left open over the rest of the card).
#[test]
fn an_element_with_no_end_tag_keeps_a_hint_from_standing() {
    for field in [
        "*z {{c1::a::x\\\ny* w}}",
        "<b>z {{c1::a::x<br>y</b> w}}",
        "**z {{c1::a::x ![i](a.png) y** w}}",
        "<em>z {{c1::a::x <input type=checkbox> y</em> w}}",
    ] {
        let html = render(field);
        assert_eq!(hint_of(&html), None, "{field}: {html}");
    }
}

/// A written link whose text ends its address keeps its whole address: only
/// a bare address comrak linked is cut at a marker (found by review: the
/// address lost everything after the cloze's start).
#[test]
fn written_links_keep_their_whole_address() {
    let html = render("[abc{{c1::x}}](https://example.org/abc{{c1::x}})");
    let found = links(&html);
    assert_eq!(found.len(), 1, "{html}");
    assert_eq!(found[0].0, "https://example.org/abcx", "{html}");
    let (inside, _) = cloze_text(&html, 1);
    assert_eq!(inside, "x", "{html}");
}

/// Even a written link whose text is its whole address: its brackets make
/// it no bare address.
#[test]
fn written_links_shown_as_their_address_keep_it() {
    let html = render("[www.a{{c1::b}}.org](www.a{{c1::b}}.org)");
    let found = links(&html);
    assert_eq!(found.len(), 1, "{html}");
    assert!(found[0].0.ends_with("www.ab.org"), "{html}");
}

/// A close and an opener lost with removed markup leave two clozes of one
/// number, each half gone: they are not joined into one that hides the text
/// between them (found by review), and the editor hears of it.
#[test]
fn halves_of_two_clozes_are_never_joined() {
    let text = "{{c1::first<!-- }} --> Outside <!-- {{c1:: -->second}}";
    let rendered = Renderer::new().render_field(text, true);
    let html = checked(rendered.html);
    let (_, outside) = cloze_text(&html, 1);
    assert!(outside.contains("Outside"), "{html}");
    assert!(rendered.unhideable.iter().any(|n| n.get() == 1), "{html}");
}

/// Markdown moves a footnote's text to the card's end. A cloze opened in
/// the body and closed in a footnote would hide everything between, so it
/// is reported instead (found by review); one wholly in a footnote stays.
#[test]
fn a_cloze_split_by_a_moved_footnote_hides_nothing_else() {
    let text = "See [^n].\n\n{{c1::start\n\n[^n]: answer}}\n\nUnrelated.";
    let rendered = Renderer::new().render_field(text, true);
    let html = checked(rendered.html);
    let (_, outside) = cloze_text(&html, 1);
    assert!(outside.contains("Unrelated."), "{html}");
    assert!(rendered.unhideable.iter().any(|n| n.get() == 1), "{html}");

    let html = render("See [^n].\n\n[^n]: the {{c1::answer}} here\n\nAfter.");
    let (inside, outside) = cloze_text(&html, 1);
    assert_eq!(inside, "answer", "{html}");
    assert!(outside.contains("After.") && outside.contains("here"), "{html}");
}

#[test]
fn the_editor_and_the_core_agree_on_cloze_numbers() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/editor/cloze-cases.json");
    let table: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = table["cases"].as_array().unwrap();
    assert!(cases.len() >= 20);
    for case in cases {
        let text = case["text"].as_str().unwrap();
        let expected: Vec<u16> = case["numbers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| u16::try_from(n.as_u64().unwrap()).unwrap())
            .collect();
        let found: Vec<u16> = cloze_numbers(text).into_iter().map(std::num::NonZeroU16::get).collect();
        assert_eq!(found, expected, "{text:?}");
    }
}
