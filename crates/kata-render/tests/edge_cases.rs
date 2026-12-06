// SPDX-License-Identifier: AGPL-3.0-or-later
//! Odd, huge and pathological input.

mod common;
use common::{BUDGET, SENTINELS, Stopwatch, assert_linear, assert_safe};
use kata_render::{RENDER_VERSION, Renderer};
use std::fmt::Write as _;

fn timed(input: &str) -> String {
    let renderer = Renderer::new();
    let start = Stopwatch::now();
    let html = renderer.render(input, true);
    let took = start.elapsed();
    assert!(took < BUDGET, "took {took:?}");
    assert_safe(&html);
    html
}

/// Each version of the HTML, oldest first, with a fingerprint of every
/// golden card's HTML. When the HTML changes for any reason (Kata's code,
/// or an upgrade of comrak, ammonia, syntect or two-face), raise
/// `RENDER_VERSION` and add a line, so stored renders from before are
/// redone. Never edit a line: that would pin new HTML to a version stored
/// renders already carry, and the test can't see it, so review must.
const RENDERED_BY: &[(u32, u64)] = &[(3, 2_603_104_342_878_764_546), (4, 9_666_501_283_209_978_578)];

#[test]
fn changed_html_raises_the_version() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut cards: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    cards.sort();
    let renderer = Renderer::new();
    // FNV-1a: stable across Rust versions and platforms, unlike the
    // standard library's hasher.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for path in cards {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let html = renderer.render(&std::fs::read_to_string(&path).unwrap(), name.starts_with("cloze"));
        for byte in name.bytes().chain(html.bytes()) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    assert!(
        RENDERED_BY.windows(2).all(|w| w[1].0 == w[0].0 + 1 && w[1].1 != w[0].1),
        "each line of RENDERED_BY raises the version by one, for HTML that changed"
    );
    assert_eq!(
        RENDERED_BY.last(),
        Some(&(RENDER_VERSION, hash)),
        "the HTML changed: raise RENDER_VERSION and add a line to RENDERED_BY"
    );
}

#[test]
fn renderer_can_be_shared_across_threads() {
    fn shareable<T: Send + Sync>() {}
    shareable::<Renderer>();
}

#[test]
fn unicode_is_kept() {
    let input = "Café 🦀👩‍🔬 שלום עולם مرحبا e\u{301}";
    let html = Renderer::new().render(input, false);
    assert!(html.contains(input), "{html}");
}

#[test]
fn nul_is_removed_safely() {
    let html = Renderer::new().render("before\0after", false);
    assert!(html.contains("before") && html.contains("after"), "{html}");
    assert!(!html.contains('\0'), "{html:?}");
}

#[test]
fn render_is_deterministic() {
    let input = "# T\n\n- a\n- **b**\n\n| x | y |\n|---|---|\n| 1 | 2 |\n\n[^1]\n\n[^1]: note";
    let r = Renderer::new();
    assert_eq!(r.render(input, false), r.render(input, false));
    assert_eq!(r.render(input, false), Renderer::new().render(input, false));
}

#[test]
fn fresh_renderers_give_identical_bytes() {
    // Each renderer seeds its hash maps differently, so any output that
    // depends on hash order shows up as a difference here.
    let input = "- [x] done\n- [ ] to do\n\n<input type=text> <input>\n\n[^1]\n\n[^1]: note";
    let first = Renderer::new().render(input, false);
    for _ in 0..50 {
        assert_eq!(Renderer::new().render(input, false), first);
    }
}

#[test]
fn deep_quotes_do_not_overflow() {
    let html = timed(&format!("{}deep", "> ".repeat(10_000)));
    assert!(html.contains("deep"));
}

#[test]
fn deep_lists_do_not_overflow() {
    // A list item can start with another list, so this nests 10,000 deep.
    let html = timed(&format!("{}item", "- ".repeat(10_000)));
    assert!(html.contains("item"));
}

#[test]
fn deep_raw_html_does_not_overflow() {
    timed(&format!("{}x{}", "<div>".repeat(10_000), "</div>".repeat(10_000)));
}

/// Images nested in alt text, each holding raw HTML, render in linear time
/// (found by review: 2 s for 252 KB, walking up from each). Sized so the
/// walk up from each fails the budget in a debug build too.
#[test]
fn nested_images_holding_html_render_quickly() {
    timed(&format!("{}x{}", "![<b>".repeat(56_000), "](u)".repeat(56_000)));
}

/// Links nested in images in a cloze's hint render in linear time (found by
/// review: 2 s for 364 KB, walking up from each). Sized so the walk up from
/// each fails the budget in a debug build too.
#[test]
fn nested_formatting_in_a_hint_renders_quickly() {
    timed(&format!("{{{{c1::a::{}x{}}}}}", "![[y](v) ".repeat(50_000), "](u)".repeat(50_000)));
}

/// Emphasis nested deep in a cloze's hint is flattened once, from the
/// outside, not again inside each level (found by review: 41 s for 256 KB
/// when each level rebuilt its own text).
#[test]
fn deep_emphasis_in_a_hint_renders_quickly() {
    let n = 43_000;
    timed(&format!("{{{{c1::a::{}x{}}}}}", "*a ".repeat(n), " a*".repeat(n)));
}

#[test]
fn one_megabyte_renders() {
    let block = "## Heading\n\nSome **bold** and *italic* text with `code`, a [link](https://example.com) and {{c1::a cloze}}.\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n";
    let input = block.repeat(1_048_576 / block.len() + 1);
    let html = timed(&input);
    assert!(html.len() > input.len() / 2);
}

/// Each address after a marker is parsed alone, not with the rest of the
/// field, so a long field of addresses without spaces stays linear.
#[test]
fn www_answers_without_spaces_are_fast() {
    let mut text = String::new();
    for i in 0..4_000 {
        let _ = write!(text, "{{{{c1::www.a{i}.com<}}}}");
    }
    let html = timed(&text);
    assert_eq!(html.matches("<a ").count(), 4_000, "every address links");
}

/// Every address is its own small parse, so a field of thousands stays fast.
#[test]
fn many_addresses_are_fast() {
    let mut text = String::new();
    for i in 0..16_000 {
        let _ = write!(text, "www.a{i}.com x@y{i}.org ");
    }
    let html = timed(&text);
    assert_eq!(html.matches("<a ").count(), 32_000);
}

/// Deep nesting stays fast, with or without clozes (found by review: 3 to
/// 9 seconds).
#[test]
fn deep_nesting_is_fast() {
    let r = Renderer::new();
    for text in [
        "*a ".repeat(40_000) + "x" + &" a*".repeat(40_000),
        ">".repeat(40_000) + &" *a*".repeat(40_000),
        ">".repeat(40_000) + " {{c1::x}}",
        "~~a ".repeat(20_000) + "x" + &" a~~".repeat(20_000),
    ] {
        for clozes in [false, true] {
            let start = Stopwatch::now();
            let _ = r.render(&text, clozes);
            assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
        }
    }
}

/// Quotes nest at most 100 deep, as comrak nests lists; deeper levels join
/// the 100th.
#[test]
fn quotes_nest_at_most_100_deep() {
    let html = Renderer::new().render(&(">".repeat(120) + " deep"), false);
    assert_eq!(html.matches("<blockquote>").count(), 100, "{html}");
    assert!(html.contains("deep"));
    let html = Renderer::new().render(&(">".repeat(5) + " shallow"), false);
    assert_eq!(html.matches("<blockquote>").count(), 5);
}

/// Raw HTML that would make the sanitiser's HTML parser work hard renders
/// as text: thousands of tags nested deep, or formatting the parser would
/// reopen in every paragraph (input grows by the square). Ordinary raw
/// HTML stays HTML.
#[test]
fn heavy_raw_html_shows_as_text() {
    let r = Renderer::new();
    let mut reopened = String::new();
    for i in 0..1000 {
        let _ = write!(reopened, "<b x={i}>");
    }
    reopened.push_str(&"<p>x</p>".repeat(2000));
    for text in ["<div>".repeat(40_000), reopened] {
        let start = Stopwatch::now();
        let html = r.render(&text, false);
        assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
        assert!(html.len() < 8 * text.len(), "grew from {} to {} bytes", text.len(), html.len());
        assert!(html.contains("&lt;"), "not shown as text");
    }
    let table = "<table>".to_string() + &"<tr><td><b>a</b></td><td>b</td></tr>".repeat(300) + "</table>";
    let html = r.render(&table, false);
    assert!(html.contains("<b>a</b>") && !html.contains("&lt;"));
}

/// Each end tag and each block makes the parser walk the open tags, so
/// deep nesting followed by many of either is heavy too (found by review:
/// up to 3 seconds).
#[test]
fn deep_raw_html_before_many_tags_or_blocks_is_fast() {
    let r = Renderer::new();
    // The parser compares each new formatting tag with all formatting open.
    let mut formatting = String::new();
    for i in 0..20_000 {
        let _ = write!(formatting, "<b x={i}>");
    }
    for text in [
        formatting,
        "<span>".repeat(5000) + &"</x>".repeat(100_000),
        "<div>".repeat(5000) + &"x\n\n".repeat(80_000),
        "<blockquote>".repeat(5000) + &"\n- x".repeat(80_000),
    ] {
        let start = Stopwatch::now();
        let _ = r.render(&text, false);
        assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
    }
}

/// Raw HTML as Anki writes it stays HTML, however long: what is heavy is
/// depth and formatting left open, not the number of tags.
#[test]
fn long_ordinary_raw_html_stays_html() {
    let r = Renderer::new();
    for text in [
        r##"<div><b>term</b>: <font color="#ff0000">def</font><br></div>"##.repeat(400),
        "<table>".to_string() + &"<tr><td><b>1</b></td><td><i>x</i></td></tr>".repeat(400) + "</table>",
        "<div></div>".repeat(20_000),
        // Paragraphs and list items left open close at the next one.
        "<p>x".repeat(20_000),
        "<ul>".to_string() + &"<li>x".repeat(20_000) + "</ul>",
        // Formatting nested deep but closed (found by review: shown as text).
        "<div><p>Some <a href=\"x\"><b><i><code>code</code></i></b></a> text and <em><strong>bold</strong></em></p></div>\n"
            .repeat(8000),
        // Sloppy but common: the parser keeps three like formatting
        // elements at most, and a table cell closes what it holds.
        "<p><font color=\"red\">word</p>\n".repeat(400),
        "<table>".to_string() + &"<tr><td><b>x</td><td>y</td></tr>".repeat(300) + "</table>",
        "<table>".to_string() + &"<tr><td><b class=n>x</td><td><a href=u>y</a></td></tr>\n".repeat(5000) + "</table>",
        // Font left open in every paragraph: reopened after each, but the
        // parser keeps three like it at most (found by review: shown as text).
        "<p><font face=\"Arial\">para</p>\n".repeat(2000),
        // Tags in a comment, void and self-closed elements, custom names.
        "<!-- ".to_string() + &"<b>".repeat(600) + " -->\n\n" + &"x\n\n".repeat(300),
        "<image src=a.png>".repeat(8000),
        "<svg>".to_string() + &"<path d=\"M0\"/>".repeat(20_000) + "</svg>",
        "<a-b>x</a-b>".repeat(20_000),
    ] {
        let html = r.render(&text, false);
        assert!(!html.contains("&lt;"), "shown as text: {}", &html[..200.min(html.len())]);
    }
}

/// The parser's real rules decide how heavy raw HTML is, not tag names
/// alone: it ignores an end tag whose name doesn't match (`</x-b>` for
/// `<x-a>`), or one with an `object` or a table cell open above it, and
/// reopens formatting left open in every block (found by review: up to 18
/// seconds).
#[test]
fn end_tags_the_parser_ignores_are_fast() {
    let mut reopened = "<p>".to_string();
    for i in 0..2000 {
        let _ = write!(reopened, "<b x={i}><object></b></object>");
    }
    reopened += &("</p>".to_string() + &"<div>x</div>".repeat(2000));
    for text in [
        "<x-a></x-b>".repeat(50_000),
        "<span><object></span></object>".repeat(20_000) + &"</x>".repeat(20_000),
        reopened,
    ] {
        timed(&text);
    }
}

/// Inline tags in a table go before the table, and the sanitiser's tree
/// searches for the table's place each time.
#[test]
fn many_tags_moved_before_a_table_are_fast() {
    timed(&("<table>".to_string() + &"<i></i>".repeat(100_000)));
}

/// The parser joins text across tags it ignores into one text, which the
/// sanitiser's writer is slow on when it is full of `&` (found by review:
/// 3.4 seconds).
#[test]
fn text_the_parser_joins_is_fast() {
    for text in ["&</q>".repeat(400_000), "\u{a9}</q>".repeat(200_000), "&nbsp;</q>".repeat(150_000)] {
        timed(&text);
    }
}

/// A long code block and long prose full of quotes stay formatted: a quote
/// costs the writer nothing in text (found by review: shown as text).
#[test]
fn long_code_and_quoted_prose_stay_formatted() {
    let r = Renderer::new();
    let code = "```\n".to_string() + &"{\"key\": \"value\", \"n\": 1},\n".repeat(4500) + "```\n";
    assert!(r.render(&code, false).starts_with("<pre"), "code shown as text");
    let prose = "He said \"yes\" and \"no\" then \"maybe\". ".repeat(2500);
    assert!(r.render(&prose, false).starts_with("<p>He said \"yes\""), "prose shown as text");
}

/// The sanitiser's writer searches the rest of a text or attribute for the
/// next `<`, `>` or quote at every `&` and every character from U+0080 to
/// U+00BF, so a long stretch full of them is heavy (found by review: 2.3 s).
#[test]
fn text_full_of_ampersands_is_fast() {
    let r = Renderer::new();
    for text in [
        "&amp;x ".repeat(200_000),
        "&nbsp;".repeat(200_000),
        "°".repeat(500_000),
        "[x](u \"".to_string() + &"&amp;".repeat(200_000) + "\")",
        "<div title=\"".to_string() + &"&amp;".repeat(200_000) + "\"></div>",
    ] {
        let start = Stopwatch::now();
        let html = r.render(&text, true);
        assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
        assert_safe(&html);
    }
}

/// Text with ordinary ampersands renders as usual.
#[test]
fn ordinary_ampersands_render_as_usual() {
    let r = Renderer::new();
    let text = "R&D and Q&A, 5 &lt; 6, caf\u{e9} at 20\u{b0}C\n\n".repeat(2_000);
    let html = r.render(&text, false);
    assert!(html.starts_with("<p>R&amp;D and Q&amp;A, 5 &lt; 6"), "{}", &html[..100]);
}

/// A small field never becomes megabytes of stored HTML (found by review: a
/// 12 KB table grew 840 times).
#[test]
fn output_stays_in_proportion() {
    let r = Renderer::new();
    let mut attributes = String::new();
    for i in 0..500 {
        let _ = write!(attributes, "<b x={i}>");
    }
    for text in [
        "|x".repeat(1000) + "|\n" + &"|-".repeat(1000) + "|\n" + &"x\n".repeat(1000),
        attributes + &"<p>x</p>".repeat(1490),
    ] {
        let html = r.render(&text, false);
        assert!(html.len() <= 1_000_000.max(64 * text.len()), "{} bytes from {}", html.len(), text.len());
    }
}

/// The parser checks each attribute of a tag against all those before it
/// (found by review: 39 seconds for one tag).
#[test]
fn a_tag_with_many_attributes_is_fast() {
    let mut tag = "<div>\n<span".to_string();
    for i in 0..100_000 {
        let _ = write!(tag, " a{i}");
    }
    tag += ">x</span>";
    timed(&tag);
}

/// Before opening formatting, the parser compares it with each formatting
/// tag in play of its name, attributes and all (found by review: 17 s).
#[test]
fn formatting_with_many_attributes_is_fast() {
    let mut attributes = String::new();
    for i in 0..200 {
        let _ = write!(attributes, " a{i}");
    }
    let mut nested = "<div>\n".to_string();
    for i in 0..1000 {
        let _ = write!(nested, "<b{attributes} x={i}>");
    }
    timed(&nested);
}

/// The sanitiser looks through every element above each `selectedcontent`
/// (found by review: 124 seconds).
#[test]
fn selectedcontent_nested_deep_is_fast() {
    timed(&("<div>\n".to_string() + &"<span><selectedcontent>".repeat(30_000)));
}

/// Each formatting end tag makes the parser search the formatting in play
/// for its name, even formatting the tree no longer shows as open (found
/// by review: 2.3 seconds). The formatting opened first is light on its
/// own; only the end tags' searches make the field heavy.
#[test]
fn end_tags_searching_open_formatting_are_fast() {
    // Text this long is slow to render at all in a debug build; release
    // builds measure the searches.
    let ends = if cfg!(debug_assertions) { 30_000 } else { 150_000 };
    // Of many names, so making them is cheap; none is a `u`.
    let names = ["a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt"];
    // In a debug build, more opened so the end tags flip the field with
    // room to spare.
    let opened = if cfg!(debug_assertions) { 2_600 } else { 1_700 };
    let mut open = "<div>\n<p>".to_string();
    for i in 0..opened {
        let _ = write!(open, "<{} x={i}>", names[i % names.len()]);
    }
    let light = Renderer::new().render(&(open.clone() + "</p>"), false);
    assert!(!light.contains("&lt;p&gt;"), "the opening alone shown as text");
    let html = timed(&(open + "</p><p>" + &"</u>".repeat(ends)));
    assert!(html.contains("&lt;/u&gt;"), "the end tags weren't charged");
}

/// Raw HTML shown as text leaves maths as maths (found by review: shown as
/// escaped markup).
#[test]
fn maths_stays_maths_when_raw_html_shows_as_text() {
    let mut text = "Euler: $e^{i\\pi}+1=0$\n\n".to_string();
    for i in 0..3000 {
        let _ = write!(text, "<b x={i}>");
    }
    let html = Renderer::new().render(&text, false);
    assert!(html.contains("&lt;b x="), "raw HTML not shown as text");
    assert!(
        html.contains("<span class=\"kata-math\" data-math-style=\"inline\">"),
        "maths lost: {}",
        &html[..200]
    );
}

/// Raw HTML shown as text costs the card none of its highlighting (found by
/// review: the first render's highlighting was taken from the allowance).
#[test]
fn raw_html_shown_as_text_keeps_the_card_s_highlighting() {
    let code = "```python\n".to_string() + &"def f(x):\n    return x + 1\n".repeat(900) + "```\n\n";
    let mut heavy = code.clone();
    for i in 0..3000 {
        let _ = write!(heavy, "<b x={i}>");
    }
    let r = Renderer::new();
    let spans = |html: String| html.matches("<span").count();
    let alone = spans(r.render(&code, false));
    assert!(alone > 2000, "only {alone} spans");
    assert_eq!(spans(r.render(&heavy, false)), alone);
}

/// Attributes merged into the root one tag at a time are fast (found by
/// review: the sanitiser's tree copies every name already there, so 20,000
/// took 8 s, and 9,900 took 2 s yet stayed HTML).
#[test]
fn attributes_merged_into_the_root_are_fast() {
    let sizes: &[usize] = if cfg!(debug_assertions) { &[3_000, 8_000] } else { &[9_000, 20_000] };
    for &n in sizes {
        let mut text = "<div>\n".to_string();
        for i in 0..n {
            let _ = write!(text, "<html a{i}>");
        }
        // Charged as it costs, so heavy past the budget whatever the
        // machine's speed.
        assert!(timed(&text).contains("&lt;html a"), "{n} merges not shown as text");
    }
}

/// The parser's searches of the formatting it keeps in play are charged
/// whatever its markers do (found by review: a stray `</td>`, open
/// `object`s, and cells closed by a table's end each hid them).
#[test]
fn formatting_searches_past_markers_are_fast() {
    let (stray, objects, cells) =
        if cfg!(debug_assertions) { (5_000, 50_000, 60_000) } else { (10_000, 50_000, 100_000) };
    let mut stale = "<div>\n<table><tr>".to_string() + &"<td>".repeat(stray) + "</table>";
    for i in 0..stray {
        let _ = write!(stale, "<b x={i}><math><mi><div></td>");
    }
    let open = "<div>\n".to_string() + &"<object>".repeat(objects) + &"<b></b>".repeat(objects);
    let closed =
        "<div>\n<table><tr>".to_string() + &"<td>".repeat(cells) + "</table>" + &"<b></b>".repeat(cells);
    for text in [stale, open, closed] {
        timed(&text);
    }
}

/// A field shown as plain text gives its highlighting back to the card
/// (found by review: only one shown with its raw HTML as text did).
#[test]
fn a_field_shown_as_plain_text_keeps_the_card_s_highlighting() {
    let code = "```python\n".to_string() + &"def f(x):\n    return x + 1\n".repeat(900) + "```\n\n";
    let heavy = code.clone() + &"&".repeat(200_000);
    let r = Renderer::new();
    let spans = |html: String| html.matches("<span").count();
    let alone = spans(r.card().render(&code, false));
    let mut card = r.card();
    assert!(!card.render(&heavy, false).contains("<span"), "not shown as plain text");
    assert_eq!(spans(card.render(&code, false)), alone);
}

/// Raw HTML in an image's alt text, shown as text, is escaped once (found
/// by review: `&lt;` showed as written).
#[test]
fn alt_text_shown_as_text_is_escaped_once() {
    let mut text = "![alt <b>x</b> & y](a.png)\n\n".to_string();
    for i in 0..3000 {
        let _ = write!(text, "<b x={i}>");
    }
    let html = Renderer::new().render(&text, false);
    assert!(html.contains("&lt;b x="), "raw HTML not shown as text");
    assert!(html.contains("alt=\"alt &lt;b&gt;x&lt;/b&gt; &amp; y\""), "{}", &html[..200]);
}

/// Text full of `<` that never closes a tag stays HTML (found by review:
/// the count of attribute comparisons grew with the cube of its length).
#[test]
fn many_unclosed_angle_brackets_stay_html() {
    let text = "<div>\n".to_string() + &"x<y and ".repeat(1000) + "</div>";
    let html = Renderer::new().render(&text, false);
    assert!(!html.contains("&lt;div&gt;"), "shown as text: {}", &html[..200]);
}

/// Formatting reopened in each paragraph copies its attributes each time,
/// and each copy is cleaned (found by review: 1.9 seconds).
#[test]
fn formatting_reopened_with_many_attributes_is_fast() {
    let mut attributes = String::new();
    for i in 0..3000 {
        let _ = write!(attributes, " q{i}");
    }
    timed(&(format!("<div>\n<p><b{attributes}>x</p>") + &"<p>y</p>".repeat(14_000)));
}

/// Formatting left open at a paragraph's end is reopened in every paragraph
/// after it, in one search of the list however much it reopens (found by
/// review: charged once for each element reopened, so shown as text).
#[test]
fn formatting_reopened_in_every_paragraph_stays_html() {
    let mut text = "<div>\n<p>".to_string();
    for i in 0..200 {
        let _ = write!(text, "<b x={i}>");
    }
    text += &("</p>".to_string() + &"<p><i>y</i></p>".repeat(700));
    let html = Renderer::new().render(&text, false);
    assert!(html.contains("<i>y</i>"), "shown as text: {}", &html[..200]);
}

/// Each copy of reopened formatting carries its attributes' values, which
/// the probe and the sanitiser both go through (found by review: 13 s).
#[test]
fn long_attribute_values_on_reopened_formatting_are_fast() {
    let long = "x".repeat(100_000);
    timed(&(format!("<div>\n<p><b title=\"{long}\">x</p>") + &"<p>y</p>".repeat(20_000)));
    timed(&(format!("<div>\n<p><a href=\"https://e.com/{long}\">x</p>") + &"<p>y</p>".repeat(10_000)));
}

/// Attributes merged into the root again, under names it already has, add
/// nothing to it (found by review: shown as text).
#[test]
fn attributes_merged_again_stay_html() {
    let text =
        "<div>\n".to_string() + &"<html lang=en xmlns:o=a xmlns:w=b xmlns:m=c xmlns=d><p>x</p>".repeat(6000);
    let html = Renderer::new().render(&text, false);
    assert!(html.contains("<p>x</p>"), "shown as text: {}", &html[..200]);
}

/// These passes grow linearly, in the shapes that reach them: many
/// lines of highlighted code (some short enough to stay inside the
/// highlighting allowance) and plain code, many quotes past the depth cap,
/// hints across elements, addresses right after cloze markers (in one
/// paragraph and in many), and clozes in link addresses and in tags (found
/// by a check slowing each loop in turn: these passed the suite).
#[test]
fn passes_found_by_slowing_loops_grow_linearly() {
    let inputs: [fn(usize) -> String; 9] = [
        |n| format!("```rust\n{}```", "let a = b + 1;\n".repeat(n)),
        // Short lines stay inside the highlighting allowance at every size.
        |n| format!("```rust\n{}```", "a\n".repeat(n)),
        |n| format!("```\n{}```", "x y z\n".repeat(n)),
        // Half of each quote's depth is past the limit and flattened.
        |n| format!("{} x\n\n", ">".repeat(200)).repeat(n / 32),
        |n| "{{c1::a::x *y* z}} ".repeat(n),
        |n| "{{c1::www.a.com}} ".repeat(n),
        // One paragraph each, so each is a text node of its own.
        |n| "{{c1::www.a.com}}\n\n".repeat(n),
        |n| "[a](http://a.com/{{c1::b}}) ".repeat(n),
        |n| "<img alt=\"{{c1::a}}\" src=\"a.png\"> ".repeat(n),
    ];
    for (shape, input) in inputs.into_iter().enumerate() {
        let renderer = Renderer::new();
        let html = assert_linear(input, 4_000, |text| renderer.render(text, true));
        assert_safe(&html);
        assert!(!html.contains(SENTINELS), "shape {shape}: sentinel left");
    }
}

/// The passes a review found by rescanning inside them, which the loop
/// check couldn't slow: clozes of many numbers, clozes in an image title
/// and a link address, hints, and empty clozes. More are in
/// `branches_found_by_review_grow_linearly`.
#[test]
fn passes_found_by_review_grow_linearly() {
    let inputs: [fn(usize) -> String; 5] = [
        // Numbers from 1001, so the sizes stay eight times apart.
        |n| {
            use std::fmt::Write as _;
            (1..=n).fold(String::new(), |mut s, i| {
                let _ = write!(s, "{{{{c{}::x}}}} ", 1000 + i);
                s
            })
        },
        |n| format!("![a](x.png \"{}\")", "{{c1::a}} ".repeat(n)),
        |n| format!("[a](http://a.com/{})", "{{c1::b}}".repeat(n)),
        |n| "{{c1::a::b}} ".repeat(n),
        |n| "{{c1::}} ".repeat(n),
    ];
    let renderer = Renderer::new();
    for (shape, input) in inputs.into_iter().enumerate() {
        let html = assert_linear(input, 4_000, |text| renderer.render(text, true));
        assert_safe(&html);
        assert!(!html.contains(SENTINELS), "shape {shape}: sentinel left");
    }
}

/// An input of size `n`.
type Shape = fn(usize) -> String;

/// Branches a second review reached by rescanning inside them, each timed
/// at the size where a rescan shows above the fixed cost: plain clozes, raw
/// HTML in image
/// text, addresses chained in one word past the reparse cap, braces that
/// aren't clozes, hints that can't become `data-hint`, a cloze whose close
/// is lost in an image title, maths and plain code blocks (alone and in a
/// cloze), indented code, character references, and lists in a cloze.
#[test]
fn branches_found_by_review_grow_linearly() {
    let inputs: [(Shape, usize); 15] = [
        (|n| "{{c1::x}} ".repeat(n), 16_000),
        (|n| "![<b>](u) ".repeat(n), 16_000),
        (|n| format!("{} ", "https://a.com/{{c1::x}}".repeat(8)).repeat(n / 8), 16_000),
        (|n| "a {b} ".repeat(n), 4_000),
        (|n| "{{c1::a::b<br>c}} ".repeat(n), 16_000),
        (|n| "`{{c1::a::b}}` ".repeat(n), 16_000),
        (|n| "{{c1::a ![x](u \"b}}\") ".repeat(n), 16_000),
        (|n| "```math\nx\n```\n\n".repeat(n), 4_000),
        (|n| "{{c1::\n```math\nx\n```\n}}\n\n".repeat(n), 4_000),
        (|n| "```\nx\n```\n\n".repeat(n), 4_000),
        (|n| "{{c1::\n```\nx\n```\n}}\n\n".repeat(n), 4_000),
        (|n| "    x\n\na\n\n".repeat(n), 4_000),
        (|n| "&#38;\n\n".repeat(n), 32_000),
        (|n| format!("{{{{c1::\n{}}}}}", "- a\n".repeat(n)), 4_000),
        (|n| format!("{{{{c1::\n{}}}}}", "a\n\n".repeat(n)), 4_000),
    ];
    let renderer = Renderer::new();
    for (shape, (input, n)) in inputs.into_iter().enumerate() {
        let html = assert_linear(input, n, |text| renderer.render(text, true));
        assert_safe(&html);
        assert!(!html.contains(SENTINELS), "shape {shape}: sentinel left");
    }
}

/// A link to a heading in the card follows the id prefix the sanitiser puts
/// on ids, even with spaces around the address, which a browser ignores.
#[test]
fn padded_in_page_links_follow_the_id_prefix() {
    for text in [r##"<a href="#answer">x</a>"##, r#"<a href=" #answer ">x</a>"#] {
        let html = Renderer::new().render(text, false);
        assert!(html.contains(r##"href="#kata-answer""##), "{text}: {html}");
    }
}

/// A task's checkbox is named by its text, so a screen reader says what is
/// done, not just "checkbox" (found by review). A list nested in the task
/// stays outside the label, which holds only inline content.
#[test]
fn task_checkboxes_are_named_by_their_text() {
    let renderer = Renderer::new();
    let html = renderer.render("- [x] Umbrella\n- [ ] Map\n  - city", false);
    assert!(
        html.contains(r#"<li><label><input checked="" disabled="" type="checkbox"> Umbrella</label></li>"#),
        "{html}"
    );
    assert!(html.contains(r#"<li><label><input disabled="" type="checkbox"> Map</label>"#), "{html}");
    assert!(
        html.contains("<li>city</li>") && !html.contains("<ul>\n<li>city</li>\n</ul>\n</label>"),
        "{html}"
    );
    let html = renderer.render("- [x] a\n\n- [ ] b", false);
    assert!(
        html.contains(r#"<p><label><input checked="" disabled="" type="checkbox"> a</label></p>"#),
        "{html}"
    );
    // Raw HTML shown as text leaves the labels as they are.
    let html = renderer.render(&format!("- [x] a\n\n{}", "<b>".repeat(30_000)), false);
    assert!(
        html.contains(r#"<label><input checked="" disabled="" type="checkbox"> a</label>"#),
        "{html:.300}"
    );
}
