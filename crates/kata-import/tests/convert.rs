// SPDX-License-Identifier: AGPL-3.0-or-later
//! Field HTML to Markdown. `convert-cases.json` holds the prototype's own
//! output for the modern fixture's first 18 notes and for made-up HTML
//! that reaches every branch; the Rust converter must give the same.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::time::{Duration, Instant};

use kata_import::convert::{Changes, ConvertOptions, INLINE_IMAGE_BYTES, guess_language, to_markdown};
use serde_json::Value;

fn convert(html: &str) -> kata_import::convert::Converted {
    let media = BTreeSet::from(["heart.png".to_string()]);
    to_markdown(html, &ConvertOptions { media: &media, code_field: false, language_hint: None })
}

/// The prototype's flags as this crate's counts.
fn expected_changes(flags: &Value) -> Changes {
    let n = |k: &str| u32::try_from(flags.get(k).and_then(Value::as_u64).unwrap_or(0)).unwrap();
    let languages = n("codeLang");
    Changes {
        code_blocks: n("code"),
        code_stated: languages - n("codeDeck") - n("codeGuess"),
        code_from_deck: n("codeDeck"),
        code_guessed: n("codeGuess"),
        maths: n("math"),
        colour: n("colour"),
        kept_html: n("kept"),
        sounds: n("sound"),
        removed: n("removed"),
        images: n("images"),
        missing: flags["missing"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m.as_str().unwrap().to_string())
            .collect(),
        ..Changes::default()
    }
}

#[test]
fn the_prototypes_cases_convert() {
    let file: Value = serde_json::from_str(include_str!("convert-cases.json")).unwrap();
    let media: BTreeSet<String> =
        file["media"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect();
    let cases = file["cases"].as_array().unwrap();
    assert!(cases.len() >= 42, "the cases file lost cases");
    let mut wrong = Vec::new();
    for (i, case) in cases.iter().enumerate() {
        let hint = case["language_hint"].as_str().filter(|h| !h.is_empty());
        let options = ConvertOptions {
            media: &media,
            code_field: case["code_field"].as_bool().unwrap(),
            language_hint: hint,
        };
        let got = to_markdown(case["html"].as_str().unwrap(), &options);
        let want = case["markdown"].as_str().unwrap();
        let mut changes = got.changes.clone();
        changes.links = 0;
        changes.linked.clear();
        if got.markdown != want || changes != expected_changes(&case["changes"]) {
            wrong.push(format!(
                "case {i} ({} {}):\n  html {:?}\n  want {want:?}\n  got  {:?}\n  want {:?}\n  got  {:?}",
                case["type"],
                case["field"],
                case["html"],
                got.markdown,
                expected_changes(&case["changes"]),
                changes
            ));
        }
    }
    assert!(wrong.is_empty(), "{} of {} cases differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

#[test]
fn the_plans_named_cases_are_among_them() {
    let file = include_str!("convert-cases.json");
    for needle in [
        "yield i * i",
        "if xs[i] = 0:",
        "{{c1::sorted}}(words, key={{c2::len}})",
        "$O(n \\\\log n)$",
        "$$\\\\sum_{i=1}^{n} i = {{c1::\\\\frac{n(n+1)}{2} }}$$",
    ] {
        assert!(file.contains(needle), "{needle}");
    }
}

#[test]
fn a_script_never_survives() {
    let got = convert(
        "<p>hi<script>alert(1)</script><img src=\"heart.png\" onerror=\"alert(2)\"></p>\
         <table><tr><td rowspan=\"2\" onclick=\"alert(3)\">a<script>alert(4)</script></td></tr></table>\
         <svg><script>alert(5)</script></svg><style>p { color: red }</style>",
    );
    for gone in ["alert", "script", "onerror", "onclick", "style", "svg"] {
        assert!(!got.markdown.contains(gone), "{gone} in {:?}", got.markdown);
    }
    assert!(got.markdown.contains("hi"));
    assert!(got.markdown.contains("rowspan"), "the table is kept as HTML: {:?}", got.markdown);
}

/// A 1x1 PNG.
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

#[test]
fn an_inline_image_becomes_bytes() {
    let got = convert(&format!(
        "<img src=\"data:image/png;base64,{PNG}\" alt=\"dot\"> and <img src=\"heart.png\">"
    ));
    assert_eq!(got.inline_images.len(), 1);
    assert!(got.inline_images[0].starts_with(b"\x89PNG"));
    assert_eq!(got.markdown, "![dot](inline:0) and ![](heart.png)");
    assert_eq!(got.changes.images, 2);
    assert_eq!(got.changes.missing, Vec::<String>::new());
}

#[test]
fn an_inline_image_over_20_mb_is_counted_not_kept() {
    let body = "A".repeat(INLINE_IMAGE_BYTES / 3 * 4 + 8);
    let got = convert(&format!("before <img src=\"data:image/png;base64,{body}\"> after"));
    assert_eq!(got.inline_images, Vec::<Vec<u8>>::new());
    assert_eq!(got.changes.inline_too_large, 1);
    // As any element left out: the text either side keeps its own spaces.
    assert_eq!(got.markdown, "before  after");
}

#[test]
fn a_sound_is_removed_and_counted() {
    let got = convert("Hola [sound:hola.mp3] and [sound:gracias.mp3]");
    assert_eq!(got.markdown, "Hola and");
    assert_eq!(got.changes.sounds, 2);
    assert_eq!(got.changes.missing, Vec::<String>::new());
}

#[test]
fn a_missing_image_is_listed() {
    let got = convert(
        "<img src=\"heart.png\"> <img src=\"gone%20away.png\"> <img src=\"https://example.com/a.png\">",
    );
    assert_eq!(got.changes.missing, ["gone away.png"]);
    assert_eq!(got.changes.linked, ["heart.png"], "the package's own image, to be stored");
    assert_eq!(got.changes.images, 3);
    assert!(got.markdown.contains("![](gone%20away.png)"));
}

#[test]
fn a_deep_field_never_overflows() {
    for open in ["<div>", "<span>", "<ul><li>", "<blockquote>"] {
        let got = convert(&format!("{}deep", open.repeat(5_000)));
        assert!(got.markdown.contains("deep"), "{open}");
    }
}

#[test]
fn links_are_counted() {
    let got = convert("<a href=\"https://example.com\">site</a> <a href=\"javascript:x()\">no</a>");
    assert_eq!(got.changes.links, 1);
    assert_eq!(got.markdown, "[site](https://example.com) no");
}

#[test]
fn a_field_too_costly_to_parse_is_read_as_text() {
    // Thousands of tags nested: each new one searches all those still open.
    let got = convert(&format!("{}deep", "<div>".repeat(13_000)));
    assert_eq!(got.changes.read_as_text, 1);
    assert_eq!(got.markdown, "deep");
    // Thousands of attributes on one tag: each is compared with those before it.
    let names: Vec<String> = (0..2_000).map(|i| format!("a{i}")).collect();
    let got = convert(&format!("<b {}>*hi*</b>", names.join(" ")));
    assert_eq!(got.changes.read_as_text, 1);
    assert_eq!(got.markdown, "\\*hi\\*");
}

#[test]
fn a_large_ordinary_field_is_still_parsed() {
    let html = "<div>Some <b>bold</b> and <span style=\"color: red\">red</span> text</div>".repeat(3_500);
    let got = convert(&html);
    assert_eq!(got.changes.read_as_text, 0);
    assert!(got.markdown.starts_with("Some **bold** and **red** text\nSome"));
}

/// Fields whose reading once grew with the square of their size each took
/// over ten seconds here; read in one pass, they take milliseconds.
const QUICK: Duration = Duration::from_secs(2);

#[test]
fn many_blank_lines_are_guessed_quickly() {
    let code = format!("x{}x", "\n".repeat(50_000));
    let started = Instant::now();
    assert_eq!(guess_language(&code), None);
    assert!(started.elapsed() < QUICK, "{:?}", started.elapsed());
    // Statements indented, and after blank lines, still count.
    assert_eq!(guess_language("if x:\n\n    import os\n\n    def f(self): pass\n"), Some("python"));
}

#[test]
fn a_tag_with_many_attributes_after_a_comment_is_read_as_text() {
    let names: String = (0..2_000).fold(String::new(), |mut s, i| {
        write!(s, " a{i}").unwrap();
        s
    });
    for html in [
        // A quote in a comment, in a script, or after `=` and a space, or an
        // end tag: none may hide a tag's attributes from the count.
        format!("<!-- <a b=\" --><p{names}>x</p><!-- \" -->"),
        format!("<script>'<a b=\"'</script><p{names}>x</p>\""),
        format!("<p x= \">\"{names}>x</p>"),
        format!("<p>x</p{names}>"),
    ] {
        assert_eq!(convert(&html).changes.read_as_text, 1, "{}", &html[..30]);
    }
    // Quoted values are still skipped whole.
    let words = "word ".repeat(2_000);
    let got = convert(&format!("<img alt=\"{words}\" src=\"heart.png\">"));
    assert_eq!(got.changes.read_as_text, 0);
}

#[test]
fn a_long_style_is_read_quickly() {
    let html = format!("<span style=\"{}color: red\">x</span>", "margin:0;".repeat(15_000));
    let started = Instant::now();
    let got = convert(&html);
    assert!(started.elapsed() < QUICK, "{:?}", started.elapsed());
    assert_eq!(got.changes.colour, 1);
    assert_eq!(got.markdown, "**x**");
}

#[test]
fn a_ragged_wide_table_stays_html() {
    // One wide row would pad every other row to its width.
    let html = format!(
        "<table><tr>{}</tr>{}</table>",
        "<td>x</td>".repeat(3_000),
        "<tr><td>y</td></tr>".repeat(3_000)
    );
    let got = convert(&html);
    assert_eq!(got.changes.kept_html, 1);
    assert!(got.markdown.len() < 2 * html.len(), "{}", got.markdown.len());
    // A row short a cell or two is still Markdown.
    let got = convert("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>");
    assert_eq!(got.changes.kept_html, 0);
    assert_eq!(got.markdown, "| a | b |\n| --- | --- |\n| c |  |");
}

fn convert_code(html: &str, code_field: bool, hint: Option<&str>) -> kata_import::convert::Converted {
    let media = BTreeSet::from(["heart.png".to_string()]);
    to_markdown(html, &ConvertOptions { media: &media, code_field, language_hint: hint })
}

#[test]
fn a_fence_outlasts_backtick_runs_in_the_code() {
    assert_eq!(convert("<pre>a\n````\nb</pre>").markdown, "`````\na\n````\nb\n`````");
    assert_eq!(convert("<pre>a ` b</pre>").markdown, "```\na ` b\n```");
}

#[test]
fn inline_code_outlasts_its_backtick_runs() {
    assert_eq!(convert("<code>a``b</code>").markdown, "``` a``b ```");
    assert_eq!(convert("<code>a`b</code>").markdown, "`` a`b ``");
    assert_eq!(convert("<code>ab</code>").markdown, "`ab`");
}

#[test]
fn tidying_leaves_code_blocks_alone() {
    // Two blank lines between functions, and a space at a line's end.
    let code = "def a():\n    pass\n\n\ndef b():   \n    pass";
    assert_eq!(convert(&format!("<pre>{code}</pre>")).markdown, format!("```python\n{code}\n```"));
    let got = convert(&format!("<blockquote><pre>{code}</pre></blockquote>"));
    assert!(got.markdown.contains(">     pass\n> \n> \n> def b():   \n"), "{:?}", got.markdown);
}

#[test]
fn an_image_inside_inline_code_is_kept_after_it() {
    for html in [
        "<code>a<img src=\"heart.png\"></code>",
        "<code>a<img src=\"data:image/png;base64,aGVsbG8=\"></code>",
        "<span style=\"font-family: monospace\">a<img src=\"heart.png\"></span>",
    ] {
        let got = convert(html);
        let link = if html.contains("data:") { "inline:0" } else { "heart.png" };
        assert_eq!(got.markdown, format!("`a` ![]({link})"), "{html}");
        assert_eq!(got.changes.images, 1, "{html}");
        assert_eq!(got.changes.linked.len() + got.inline_images.len(), 1, "{html}");
    }
}

#[test]
fn a_div_attribute_holding_a_greater_than_is_skipped_whole() {
    let got = convert_code("<div title=\"a > b\">line</div><div class='x>y'>two</div>", true, None);
    assert_eq!(got.markdown, "```\nline\ntwo\n```");
    let got = convert_code("<span title=\"a>b\">x = 1</span>", true, None);
    assert_eq!(got.markdown, "```\nx = 1\n```");
}

#[test]
fn a_language_prefix_counts_only_at_a_class_start() {
    let got = convert_code("<pre class=\"notlanguage-python\">x = 1</pre>", false, Some("rust"));
    assert_eq!(got.markdown, "```rust\nx = 1\n```");
    assert_eq!((got.changes.code_stated, got.changes.code_from_deck), (0, 1));
    let got = convert_code("<pre class=\"hljs language-python\">x = 1</pre>", false, Some("rust"));
    assert_eq!(got.markdown, "```python\nx = 1\n```");
}

#[test]
fn data_lang_names_the_language() {
    let got = convert_code("<pre data-lang=\"python\">x = 1</pre>", false, Some("rust"));
    assert_eq!(got.markdown, "```python\nx = 1\n```");
    assert_eq!(got.changes.code_stated, 1);
}

#[test]
fn a_code_field_keeps_its_stated_language() {
    let got = convert_code("<code class=\"language-python\">print(1)</code>", true, Some("rust"));
    assert_eq!(got.markdown, "```python\nprint(1)\n```");
    assert_eq!((got.changes.code_stated, got.changes.code_from_deck), (1, 0));
    // With none stated, the deck's language still counts.
    let got = convert_code("print(1)", true, Some("rust"));
    assert_eq!(got.markdown, "```rust\nprint(1)\n```");
    assert_eq!(got.changes.code_from_deck, 1);
}

#[test]
fn bracketed_text_stays_text() {
    assert_eq!(convert("[Chapter 1](/notes)").markdown, "\\[Chapter 1](/notes)");
    // A link the HTML makes is still a link.
    assert_eq!(convert("<a href=\"https://e.com\">[1]</a>").markdown, "[\\[1\\]](https://e.com)");
}

#[test]
fn private_use_text_never_becomes_a_formula() {
    for html in ["&#xe000;0&#xe001; and \\(x\\)", "\u{e000}0\u{e001} and \\(x\\)"] {
        let got = convert(html);
        assert_eq!(got.markdown, "\u{e000}0\u{e001} and $x$", "{html}");
        assert_eq!(got.changes.maths, 1);
    }
    // Characters the converter keeps for itself, written into a field, are
    // read as unknown characters.
    for html in ["&#xFDD0;0&#64977; and \\(x\\)", "\u{fdd0}0\u{fdd1} and \\(x\\)"] {
        let got = convert(html);
        assert_eq!(got.markdown, "\u{fffd}0\u{fffd} and $x$", "{html}");
        assert_eq!(got.changes.maths, 1);
    }
}

#[test]
fn a_less_than_in_maths_is_kept() {
    assert_eq!(convert("\\(a < b > d\\)").markdown, "$a < b > d$");
    assert_eq!(convert("\\(1 <2\\)").markdown, "$1 <2$");
    assert_eq!(convert("\\(x<sup>2</sup>\\)").markdown, "$x2$");
}

#[test]
fn maths_in_code_stays_as_written() {
    let got = convert("<pre>re.match(r\"\\(\\d+\\)\", s)</pre>and \\(x\\)");
    assert!(got.markdown.contains("\nre.match(r\"\\(\\d+\\)\", s)\n```"), "{:?}", got.markdown);
    assert!(got.markdown.ends_with("\n\nand $x$"), "{:?}", got.markdown);
    assert_eq!(got.changes.maths, 1);
    let got = convert_code("re.match(r\"\\(\\d+\\)\", s)", true, None);
    assert_eq!(got.markdown, "```\nre.match(r\"\\(\\d+\\)\", s)\n```");
    assert_eq!(got.changes.maths, 0);
    assert_eq!(convert("<code>\\(a &lt; b\\)</code>").markdown, "`\\(a < b\\)`");
    // Anki plays a sound wherever it is written, so it goes from code too.
    let got = convert("<pre>x[sound:a.mp3]</pre>");
    assert_eq!((got.markdown.as_str(), got.changes.sounds), ("```\nx\n```", 1));
}

#[test]
fn a_package_image_named_like_an_inline_one_keeps_its_own_link() {
    let media = BTreeSet::from(["inline:0".to_string()]);
    let options = ConvertOptions { media: &media, code_field: false, language_hint: None };
    let got = to_markdown("<img src=\"inline:0\"> <img src=\"data:image/png;base64,aGVsbG8=\">", &options);
    assert_eq!(got.markdown, "![](inline%3A0) ![](inline:0)");
    assert_eq!(got.changes.linked, ["inline:0"]);
}

#[test]
fn table_footer_rows_are_kept() {
    let got = convert(
        "<table><thead><tr><th>Item</th><th>Cost</th></tr></thead><tbody><tr><td>a</td><td>1</td></tr></tbody>\
         <tfoot><tr><td>Total</td><td>1</td></tr></tfoot></table>",
    );
    assert_eq!(got.markdown, "| Item | Cost |\n| --- | --- |\n| a | 1 |\n| Total | 1 |");
}

#[test]
fn a_percent_encoded_inline_image_decodes_to_its_bytes() {
    let got = convert("<img src=\"data:image/png,%89PNG%0D%0A%1A%0A\">");
    assert_eq!(got.inline_images, [b"\x89PNG\r\n\x1a\n".to_vec()]);
    // A `%` that starts no escape stays as written.
    let got = convert("<img src=\"data:image/svg+xml,<svg width='100%'/>\">");
    assert_eq!(got.inline_images, [b"<svg width='100%'/>".to_vec()]);
}

#[test]
fn code_inside_a_list_item_keeps_its_lines() {
    let code = "def a():\n    return 1";
    let got = convert(&format!("<ul><li>Example<pre>{code}</pre></li><li>next</li></ul>"));
    assert_eq!(got.markdown, "- Example\n  ```python\n  def a():\n      return 1\n  ```\n- next");
    // Under a numbered item, the code sits under the item's text.
    let got = convert(&format!("<ol><li><pre>{code}</pre></li></ol>"));
    assert_eq!(got.markdown, "1. ```python\n   def a():\n       return 1\n   ```");
}

#[test]
fn a_sign_after_a_percent_is_no_escape() {
    let got = convert("<img src=\"a%+1.png\">");
    assert_eq!(got.changes.missing, ["a%+1.png"]);
}

#[test]
fn a_table_inside_a_list_item_keeps_its_rows() {
    let table = "<table><tr><th>a</th><th>b</th></tr><tr><td>1</td><td>2</td></tr></table>";
    let got = convert(&format!("<ul><li>Sizes{table}after</li><li>next</li></ul>"));
    assert_eq!(got.markdown, "- Sizes\n\n  | a | b |\n  | --- | --- |\n  | 1 | 2 |\n\n  after\n- next");
    let got = convert(&format!("<ol><li>{table}</li></ol>"));
    assert_eq!(got.markdown, "1. | a | b |\n   | --- | --- |\n   | 1 | 2 |");
}

#[test]
fn code_or_a_table_inside_bold_or_a_link_never_opens_a_fence() {
    let table = "<table><tr><td>a</td><td>b</td></tr><tr><td>1</td><td>2</td></tr></table>";
    for wrap in ["b", "u", "a href=\"https://x.org\"", "font color=\"red\""] {
        let name = wrap.split(' ').next().unwrap();
        for inner in ["<pre>x = 1\ny = 2</pre>", table] {
            let got = convert(&format!("<{wrap}>{inner}</{name}><div>After text</div>")).markdown;
            // The block keeps its shape, with no formatting round it, and
            // what follows it is text again.
            let shape =
                if inner == table { "| a | b |\n| --- | --- |\n| 1 | 2 |" } else { "```\nx = 1\ny = 2\n```" };
            assert_eq!(got, format!("{shape}\n\nAfter text"), "{wrap} {inner}");
        }
    }
}

#[test]
fn code_and_tables_inside_plain_wrappers_keep_their_shape() {
    for wrap in ["span", "font face=\"Arial\"", "span style=\"font-family: Arial\"", "center", "label"] {
        let name = wrap.split(' ').next().unwrap();
        let got = convert(&format!("<{wrap}><pre>line1\n    line2</pre></{name}>")).markdown;
        assert_eq!(got, "```\nline1\n    line2\n```", "{wrap}");
        let got = convert(&format!(
            "<{wrap}><table><tr><td>a</td><td>b</td></tr><tr><td>1</td><td>2</td></tr></table></{name}>"
        ))
        .markdown;
        assert_eq!(got, "| a | b |\n| --- | --- |\n| 1 | 2 |", "{wrap}");
    }
    let got = convert("<ul><li><b><pre>a\n  b</pre></b></li></ul>").markdown;
    assert_eq!(got, "- ```\n  a\n    b\n  ```");
}

#[test]
fn formatting_around_text_blocks_wraps_each_paragraph() {
    assert_eq!(convert("<b><div>word</div></b>").markdown, "**word**");
    assert_eq!(convert("<b><p>one</p><p>two</p></b>").markdown, "**one**\n\n**two**");
    assert_eq!(convert("<b>Title<div></div></b>").markdown, "**Title**");
    assert_eq!(convert("<a href=\"https://x.org\"><div>Click</div></a>").markdown, "[Click](https://x.org)");
    let got = convert("<font color=\"red\"><div>important</div></font>").markdown;
    assert!(got.contains("important") && got != "important", "{got:?}");
}

#[test]
fn text_after_a_block_inside_formatting_stays_out_of_it() {
    let table = "<table><tr><td>a</td><td>b</td></tr><tr><td>1</td><td>2</td></tr></table>";
    let got = convert(&format!("<div>text<span>{table}</span>more</div>")).markdown;
    assert!(got.contains("| 1 | 2 |\n\nmore"), "{got:?}");
    assert_eq!(convert("<i>x<blockquote>q</blockquote>y</i>").markdown, "x\n\n> q\n\ny");
    assert_eq!(convert("<b>x<ul><li>a</li></ul>y</b>").markdown, "x\n\n- a\n\ny");
}

#[test]
fn formatting_on_text_that_starts_like_a_table_or_fence_is_kept() {
    assert_eq!(convert("<i>|x| = 3</i>").markdown, "*|x| = 3*");
    assert_eq!(convert("<b>|x|</b>").markdown, "**|x|**");
    assert_eq!(convert("<b>~~~</b>").markdown, "**\\~\\~\\~**");
    // A run of tildes is escaped whole, so what follows never strikes through.
    assert_eq!(convert("<b>a</b>~~~b~~").markdown, "**a**\\~\\~\\~b\\~\\~");
}

#[test]
fn lines_that_only_look_like_markdown_stay_text() {
    assert_eq!(convert("<div>a</div><div>---</div>").markdown, "a\n\\---");
    assert_eq!(convert("<div>a</div><div>===</div>").markdown, "a\n\\===");
    assert_eq!(convert("<div>~~~</div><div>b</div>").markdown, "\\~\\~\\~\nb");
    assert_eq!(convert("<div>~~~ python</div><div>b</div>").markdown, "\\~\\~\\~ python\nb");
    assert_eq!(convert("a &amp;lt; b &amp;#60; c").markdown, "a \\&lt; b \\&#60; c");
    assert_eq!(convert("Tom &amp; Jerry &amp;co").markdown, "Tom & Jerry &co");
}

#[test]
fn code_inside_a_div_inside_bold_never_opens_a_fence() {
    // Fence and table lines stand alone, with no marker on them, and
    // nothing of either is lost.
    for (html, markdown) in [
        ("<b><div><pre>x = 1</pre></div></b><div>After text</div>", "```\nx = 1\n```\n\nAfter text"),
        (
            "<a href=\"https://x.org\"><div><table><tr><td>a</td><td>b</td></tr></table></div></a><div>After text</div>",
            "| a | b |\n| --- | --- |\n\nAfter text",
        ),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
}

#[test]
fn breaks_at_the_edge_of_formatting_are_kept() {
    assert_eq!(convert("<b>Word<br><br></b>definition").markdown, "**Word**\n\ndefinition");
    assert_eq!(convert("Intro<b><br><br>Key point</b>").markdown, "Intro\n\n**Key point**");
    assert_eq!(convert("<b>a</b><b><br><br></b><b>b</b>").markdown, "**a**\n\n**b**");
    assert_eq!(
        convert("<a href=\"https://x.org\">Cat<br><br></a>more").markdown,
        "[Cat](https://x.org)\n\nmore"
    );
}

#[test]
fn a_line_holding_a_list_quote_or_table_stands_apart_from_the_next() {
    let got =
        convert("<div><font color=#00f><ul><li>one</li><li>two</li></ul></font></div><div>Note after</div>")
            .markdown;
    assert!(got.ends_with("- two\n\nNote after"), "{got:?}");
    let got = convert("<div><i><blockquote>quoted</blockquote></i></div><div>author</div>").markdown;
    assert_eq!(got, "> quoted\n\nauthor");
    let got = convert("<div>text</div><div><span><hr></span></div>").markdown;
    assert_eq!(got, "text\n\n---");
}

#[test]
fn underscores_and_tildes_never_format_text() {
    assert_eq!(convert("__init__").markdown, "\\_\\_init\\_\\_");
    assert_eq!(convert("self.__dict__").markdown, "self.\\_\\_dict\\_\\_");
    assert_eq!(convert("snake_case_name").markdown, "snake_case_name");
    assert_eq!(convert("5~10 or 20~30").markdown, "5\\~10 or 20\\~30");
    assert_eq!(convert("3~5").markdown, "3\\~5");
}

#[test]
fn web_addresses_anywhere_are_links_written_whole() {
    for (html, markdown) in [
        (
            "https://en.wikipedia.org/wiki/C_(programming_language)",
            "<https://en.wikipedia.org/wiki/C_(programming_language)>",
        ),
        ("https://example.com/_private/x", "<https://example.com/_private/x>"),
        ("see https://x.org/~alice/~bob now", "see <https://x.org/~alice/~bob> now"),
        ("{{c1::https://x.org/~user}}", "{{c1::<https://x.org/~user>}}"),
        ("{{c1::https://x.org/a_b::hint}}", "{{c1::<https://x.org/a_b>::hint}}"),
        ("\"https://x.org/~user\"", "\"<https://x.org/~user>\""),
        ("URL:https://x.org/__init__", "URL:<https://x.org/__init__>"),
        ("see https://x.org/a_b.", "see <https://x.org/a_b>."),
        ("(see https://x.org/a_b)", "(see <https://x.org/a_b>)"),
        ("<span>x</span>https://x.org/__init__", "x<https://x.org/__init__>"),
        ("www.x.org/_a_ here", "[www.x.org/\\_a\\_](<http://www.x.org/_a_>) here"),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
    // Not a web address: escaped as text.
    assert_eq!(convert("www._x_ is").markdown, "www.\\_x\\_ is");
    assert_eq!(convert("https://_x_ y").markdown, "https://\\_x\\_ y");
}

#[test]
fn text_inside_a_link_is_escaped_in_full() {
    let got =
        convert(r#"<a href="https://d.org/x#object.__init__">https://d.org/x#object.__init__</a>"#).markdown;
    assert_eq!(got, "[https://d.org/x#object.\\_\\_init\\_\\_](https://d.org/x#object.__init__)");
    let got = convert(r#"<a href="https://x.org">https://x.org/~a/b~</a>"#).markdown;
    assert_eq!(got, "[https://x.org/\\~a/b\\~](https://x.org)");
    let got = convert(r#"<a href="https://x.org">see www.x.org/_a_ here</a>"#).markdown;
    assert_eq!(got, "[see www.x.org/\\_a\\_ here](https://x.org)");
    let got = convert(r#"<a href="https://x.org/_a_"></a>"#).markdown;
    assert_eq!(got, "[https://x.org/\\_a\\_](https://x.org/_a_)");
}

#[test]
fn tildes_in_separate_runs_of_text_never_strike_through() {
    assert_eq!(convert("3~5日<br>10~20日").markdown, "3\\~5日\n10\\~20日");
    assert_eq!(convert("5~10 <b>kg</b> 20~30").markdown, "5\\~10 **kg** 20\\~30");
}

#[test]
fn a_blank_line_of_no_break_spaces_inside_formatting_splits_it() {
    assert_eq!(convert("<b>a<br>&nbsp;<br>b</b>").markdown, "**a**\n\n**b**");
    assert_eq!(convert("<i>x<br>&nbsp;<br>y</i>").markdown, "*x*\n\n*y*");
}

#[test]
fn square_brackets_beside_or_inside_links_stay_text() {
    for (html, markdown) in [
        ("[www.x.org]", "\\[[www.x.org](<http://www.x.org>)]"),
        ("see [https://x.org]", "see \\[<https://x.org>]"),
        ("www.x.org/[a]", "[www.x.org/\\[a\\]](<http://www.x.org/[a]>)"),
        (r#"<a href="https://w.org/X#cite_note-1">[1]</a>"#, "[\\[1\\]](https://w.org/X#cite_note-1)"),
        (r#"<img alt="see [a] b" src="heart.png">"#, "![see \\[a\\] b](heart.png)"),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
}

#[test]
fn a_dollar_or_backslash_ending_an_address_keeps_its_link() {
    assert_eq!(convert("www.x.org/a$").markdown, "[www.x.org/a\\$](<http://www.x.org/a$>)");
    assert_eq!(convert("www.x.org/a\\").markdown, "[www.x.org/a\\\\](<http://www.x.org/a\\\\>)");
    assert_eq!(convert("a$<b>b$</b>").markdown, "a\\$**b\\$**");
}

#[test]
fn only_a_cloze_ends_an_address_at_its_colons_or_braces() {
    assert_eq!(convert("https://metacpan.org/pod/Foo::Bar").markdown, "<https://metacpan.org/pod/Foo::Bar>");
    assert_eq!(convert("https://api.x.com/users/{id}").markdown, "<https://api.x.com/users/{id}>");
    assert_eq!(convert("{{c1::https://x.org/a::hint}}").markdown, "{{c1::<https://x.org/a>::hint}}");
}

#[test]
fn deeply_nested_text_inside_a_link_is_never_a_second_link() {
    let html = format!(
        "<a href=\"https://y.org\">{}https://x.org/a_b{}</a>",
        "<span>".repeat(205),
        "</span>".repeat(205)
    );
    assert_eq!(convert(&html).markdown, "[https://x.org/a_b](https://y.org)");
}

#[test]
fn an_address_in_a_cloze_stops_at_its_end_wherever_the_cloze_opened() {
    for (html, markdown) in [
        ("{{c1::answer<br>https://x.org/a}}", "{{c1::answer\n<https://x.org/a>}}"),
        ("{{c1::<b>x</b> https://x.org/a::hint}}", "{{c1::**x** <https://x.org/a>::hint}}"),
        ("{{c1::<b>x</b> www.x.org/a::hint}}", "{{c1::**x** [www.x.org/a](<http://www.x.org/a>)::hint}}"),
        // A template's braces are no cloze.
        ("{{name}} https://x.org/{id}", "{{name}} <https://x.org/{id}>"),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
}

#[test]
fn bold_or_italic_ending_in_punctuation_beside_a_letter_still_closes() {
    for (html, markdown) in [
        ("<b>Note:</b>text", "<b>Note:</b>text"),
        ("<b>注意：</b>文字", "<b>注意：</b>文字"),
        ("<i>e.g.</i>x", "<i>e.g.</i>x"),
        ("a<b>$5</b>", "a<b>\\$5</b>"),
        ("<b>Note:</b> text", "**Note:** text"),
        ("<b><i>x</i></b>y", "***x***y"),
        ("<b>a</b>b", "**a**b"),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
}

#[test]
fn many_formatted_siblings_convert_quickly() {
    let html = "<b>a:</b>x".repeat(40_000);
    let started = std::time::Instant::now();
    let got = convert(&html);
    assert!(
        got.markdown.starts_with("<b>a:</b>x<b>a:</b>x"),
        "{}",
        &got.markdown[..40.min(got.markdown.len())]
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
}

#[test]
fn many_empty_inline_elements_convert_quickly() {
    for html in [format!("{}x", "<i></i>".repeat(20_000)), format!("{}x", "<span></span>".repeat(20_000))] {
        let started = std::time::Instant::now();
        assert_eq!(convert(&html).markdown, "x");
        assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
    }
}

#[test]
fn colour_or_style_ending_in_punctuation_beside_a_letter_still_closes() {
    for (html, markdown) in [
        (r#"<font color="red">Note:</font>text"#, "<b>Note:</b>text"),
        (r#"<span style="font-weight:bold">Note:</span>text"#, "<b>Note:</b>text"),
        (r#"<span style="font-style:italic">Note:</span>text"#, "<i>Note:</i>text"),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
}

#[test]
fn formatting_side_by_side_keeps_its_markers_apart() {
    for (html, markdown) in [
        ("<i>a</i><i>b</i>", "*a*<i>b</i>"),
        ("<b>a</b><b>b</b>", "**a**<b>b</b>"),
        ("<b>a</b> <b>b</b>", "**a** **b**"),
        ("<b>a</b><i>b</i>", "**a**<i>b</i>"),
    ] {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
}

#[test]
fn invisible_or_hidden_neighbours_never_leave_markers_showing() {
    for (html, markdown) in
        [("<b>a:</b>&#8203;b", "<b>a:</b>\u{200b}b"), ("<b>a:</b><style>.x{}</style>b", "<b>a:</b>b")]
    {
        assert_eq!(convert(html).markdown, markdown, "{html}");
    }
    assert_eq!(convert("&#123;&#123;c1::https://x.org}}").markdown, "{{c1::<https://x.org>}}");
}

#[test]
fn deep_nesting_beside_formatting_converts_quickly() {
    let mut html = "x".to_string();
    for _ in 0..190 {
        html = format!("<span>{html}{}</span>", "<i></i>".repeat(30));
    }
    html += &"<b>".repeat(190);
    html.push('y');
    html += &"</b>".repeat(190);
    let started = std::time::Instant::now();
    let got = convert(&html).markdown;
    assert!(got.starts_with('x') && got.contains('y'), "{got:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
}

#[test]
fn an_image_that_writes_nothing_leaves_formatting_side_by_side() {
    let got = convert(r#"<b>a</b><img src="data:image/png;base64,!!!!"><b>b</b>"#).markdown;
    assert_eq!(got, "**a**<b>b</b>");
}

#[test]
fn formatting_with_very_deep_nesting_inside_still_keeps_markers_apart() {
    let html = format!("<b>{}a{}</b><b>c</b>", "<span>".repeat(200), "</span>".repeat(200));
    assert_eq!(convert(&html).markdown, "**a**<b>c</b>");
}

#[test]
fn images_in_a_table_kept_as_html_are_stored_and_listed() {
    let got = convert(&format!(
        "<table><tr><td colspan=\"2\"><img src=\"heart.png\" alt=\"a heart\"> <img src=\"gone.png\"> \
         <img src=\"data:image/png;base64,{PNG}\"></td></tr></table>"
    ));
    assert_eq!(got.changes.kept_html, 1, "{}", got.markdown);
    assert_eq!(got.changes.linked, ["heart.png"]);
    assert_eq!(got.changes.missing, ["gone.png"]);
    assert_eq!(got.inline_images.len(), 1);
    assert!(got.markdown.contains("src=\"heart.png\""), "{}", got.markdown);
    assert!(got.markdown.contains("src=\"inline:0\""), "{}", got.markdown);
    assert!(!got.markdown.contains("data:"), "{}", got.markdown);
}

#[test]
fn many_empty_links_in_formatting_convert_quickly() {
    let html = r#"<b><a href="https://x.org"></a></b>"#.repeat(4_000);
    let started = std::time::Instant::now();
    let got = convert(&html).markdown;
    assert!(got.starts_with("**[https://x.org](https://x.org)**"), "{}", &got[..80]);
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
}

#[test]
fn an_ordered_list_keeps_its_starting_number() {
    assert_eq!(convert(r#"<ol start="3"><li>three</li><li>four</li></ol>"#).markdown, "3. three\n4. four");
}

#[test]
fn a_table_kept_as_html_stays_inside_its_list_item() {
    let table = r#"<table><tr><td colspan="2">x</td></tr></table>"#;
    for html in [
        format!("<ol><li>text{table}</li><li>next</li></ol>"),
        format!("<ol><li>{table}</li><li>next</li></ol>"),
    ] {
        let md = convert(&html).markdown;
        // Each later line sits past the `1. ` marker, so the list goes on.
        assert!(
            md.lines().skip(1).all(|l| l.is_empty() || l.starts_with("   ") || l.starts_with("2. ")),
            "{md}"
        );
        assert!(md.ends_with("\n2. next"), "{md}");
    }
}

#[test]
fn an_ordered_list_may_start_at_nought() {
    assert_eq!(convert(r#"<ol start="0"><li>a</li><li>b</li></ol>"#).markdown, "0. a\n1. b");
}

#[test]
fn an_address_outside_a_cloze_runs_past_a_double_colon() {
    assert_eq!(convert("{{c1::x}}<br>https://a.org/x::y").markdown, "{{c1::x}}\n<https://a.org/x::y>");
    // Inside one, the cloze's own parts still end it, split by tags or not.
    assert_eq!(convert("{{c1::https://a.org::hint}}").markdown, "{{c1::<https://a.org>::hint}}");
    assert_eq!(
        convert("{{c1::<b>https://a.org</b>}} https://b.org::c").markdown,
        "{{c1::**<https://a.org>**}} <https://b.org::c>"
    );
}

#[test]
fn maths_inside_maths_is_written_whole() {
    let md = convert(r"\(a \[b\] c\)").markdown;
    assert!(!md.contains(['\u{fdd0}', '\u{fdd1}', '\u{fdd2}']), "{md:?}");
    assert_eq!(md, r"$a \[b\] c$");
}

#[test]
fn code_holding_maths_is_fenced_for_the_maths_as_written() {
    // Markdown drops the space inside each pair of backticks.
    assert_eq!(convert(r"<code>\(a`b`c\)</code>").markdown, r"`` \(a`b`c\) ``");
}

#[test]
fn an_address_just_before_a_cloze_ends_where_the_cloze_begins() {
    assert_eq!(
        convert("https://example.test{{c1::answer}}").markdown,
        "<https://example.test>{{c1::answer}}"
    );
    // A brace that opens no cloze is still part of the address.
    assert_eq!(convert("https://example.test/{x}").markdown, "<https://example.test/{x}>");
}

#[test]
fn code_inside_inline_formatting_keeps_its_trailing_spaces() {
    assert_eq!(convert("<span><pre>a  \nb</pre></span>").markdown, "```\na  \nb\n```");
}

#[test]
fn a_link_round_a_heading_stays_a_link() {
    assert_eq!(
        convert(r#"<a href="https://example.org"><h2>Title</h2></a>"#).markdown,
        "## [Title](https://example.org)"
    );
}

#[test]
fn pictures_and_words_among_code_are_kept() {
    let media = BTreeSet::from(["cell.png".to_string()]);
    let options = ConvertOptions { media: &media, code_field: false, language_hint: None };
    let read = |html: &str| {
        let out = to_markdown(html, &options);
        (out.markdown, out.changes.linked)
    };
    let linked = vec!["cell.png".to_string()];
    assert_eq!(
        read("<pre>a = 1<img src=\"cell.png\"></pre>"),
        ("```\na = 1\n```\n\n![](cell.png)".to_string(), linked.clone())
    );
    let mono = "<div style=\"font-family: Menlo\">a = 1<br><img src=\"cell.png\"></div>";
    let (markdown, found) = read(mono);
    assert!(markdown.contains("a = 1") && markdown.contains("![](cell.png)"), "{markdown}");
    assert_eq!(found, linked);
    assert_eq!(
        read("<div class=\"highlight\">Key point: <b>heaps</b><pre>a = 1</pre>and more</div>").0,
        "Key point: **heaps**\n\n```\na = 1\n```\n\nand more"
    );
}

#[test]
fn code_keeps_its_lines_and_its_pictures() {
    let media = BTreeSet::from(["cell.png".to_string()]);
    let read = |html: &str, code_field: bool| {
        let read = to_markdown(html, &ConvertOptions { media: &media, code_field, language_hint: None });
        (read.markdown, read.changes.linked)
    };
    let mono = "style=\"font-family: Menlo, monospace\"";
    let img = "<img src=\"cell.png\">";
    for (html, shown) in [
        (format!("see <code>a = 1{img}</code> end"), "see `a = 1` ![](cell.png) end"),
        (format!("<font face=\"Courier New\">{img}</font>"), "![](cell.png)"),
        (format!("<span {mono}>a = 1<br>b = 2{img}</span>"), "```\na = 1\nb = 2\n```\n\n![](cell.png)"),
        (format!("<div {mono}># add<br>f(a){img}</div>"), "```\n# add\nf(a)\n```\n\n![](cell.png)"),
        (format!("<ul><li><pre>a = 1{img}</pre></li></ul>"), "- ```\n  a = 1\n  ```\n\n  ![](cell.png)"),
        (
            format!("<table><tr><td><code>a<br>b</code>{img}</td></tr></table>"),
            "| `a`<br>`b`![](cell.png) |\n| --- |",
        ),
        (
            format!("<div class=\"highlight\"><pre>a</pre><pre>b{img}</pre></div>"),
            "```\na\n```\n\n```\nb\n```\n\n![](cell.png)",
        ),
    ] {
        assert_eq!(read(&html, false), (shown.to_string(), vec!["cell.png".to_string()]), "{html}");
    }
    let quoted = read(&format!("<blockquote><pre>a{img}</pre></blockquote>"), false).0;
    assert_eq!(quoted, "> ```\n> a\n> ```\n>\n> ![](cell.png)");
    let field = read(&format!("a = 1<br>{img}"), true);
    assert_eq!(field, ("```\na = 1\n```\n\n![](cell.png)".to_string(), vec!["cell.png".to_string()]));
    assert_eq!(read("<pre><div>a = 1</div><div>b = 2</div></pre>", false).0, "```\na = 1\nb = 2\n```");
}

/// Text that opens a list, a heading or a quote in Markdown is still the
/// text that was typed: `>5` doesn't become `5`, nor `1945.` a blank.
#[test]
fn a_line_that_starts_like_markdown_shows_as_it_was_typed() {
    for (html, shown) in [
        ("+", "+"),
        ("-", "-"),
        ("#", "#"),
        ("&gt;", ">"),
        ("&gt;5 mm", ">5 mm"),
        ("&gt;=", ">="),
        ("&gt;&gt; x", ">> x"),
        ("## x", "## x"),
        ("1.", "1."),
        ("1945.", "1945."),
        ("1945)", "1945)"),
        ("1) one<br>2) two", "1) one\n2) two"),
        ("a<br>#<br>&gt;5", "a\n#\n>5"),
        ("+<br>a", "+\na"),
        ("<div>+</div><div>-</div>", "+\n-"),
        ("<ul><li>+</li></ul>", "+"),
        ("<b>&gt;5</b>", ">5"),
    ] {
        let markdown = convert(html).markdown;
        assert_eq!(kata_render::plain_text(&markdown).text, shown, "{html}: {markdown}");
    }
    // What Markdown leaves alone is written plainly.
    for text in ["+1", "#1", "1.5", "A+", "####### x", "a > b", "7 (seven)"] {
        assert_eq!(convert(text).markdown, text);
    }
}

/// A list inside a numbered item stays inside it, with its own numbers, and
/// so does the item's next paragraph.
/// Markdown lets neither open right after words: they'd join them, or
/// underline them into a heading.
#[test]
fn a_nested_list_that_starts_empty_or_later_stays_a_list() {
    for (html, markdown) in [
        ("<ol><li>a<ul><li><br></li><li>b</li></ul></li></ol>", "1. a\n\n   -\n   - b"),
        ("<ul><li>a<ul><li></li><li>b</li></ul></li></ul>", "- a\n\n  -\n  - b"),
        ("<ol><li>a<ol><li></li><li>b</li></ol></li></ol>", "1. a\n\n   1.\n   2. b"),
        ("<ol><li>a<ol start=2><li>b</li><li>c</li></ol></li></ol>", "1. a\n\n   2. b\n   3. c"),
        ("<ol><li><ol start=2><li>b</li></ol></li></ol>", "1.\n   2. b"),
    ] {
        let read = convert(html).markdown;
        let shown = kata_render::Renderer::new().render(&read, false);
        assert_eq!(shown.matches("<li>").count(), html.matches("<li>").count(), "{read:?} {shown}");
        assert!(!shown.contains("<h"), "{shown}");
        assert_eq!(read, markdown);
    }
    let table = "<table><tr><td rowspan=2>x</td><td>y</td></tr><tr><td>z</td></tr></table>";
    let read = convert(&format!("<ol><li>a{table}<ol><li>b</li></ol></li></ol>")).markdown;
    let shown = kata_render::Renderer::new().render(&read, false);
    assert_eq!(shown.matches("<li>").count(), 2, "{read:?} {shown}");
}

#[test]
fn a_list_inside_a_numbered_item_stays_inside() {
    for (html, markdown) in [
        ("<ol><li>a<ol><li>b</li></ol></li><li>c</li></ol>", "1. a\n   1. b\n2. c"),
        ("<ol><li>a<ul><li>b</li></ul></li></ol>", "1. a\n   - b"),
        ("<ol start=10><li>a<ol><li>b</li></ol></li></ol>", "10. a\n    1. b"),
        ("<ul><li>a<ol><li>b<br><br>&gt;5 mm</li></ol></li></ul>", "- a\n  1. b\n\n     \\>5 mm"),
    ] {
        let read = convert(html).markdown;
        assert_eq!(read, markdown);
        let shown = kata_render::Renderer::new().render(&read, false);
        assert_eq!(shown.matches("<li>").count(), html.matches("<li>").count(), "{shown}");
        assert!(shown.contains("</li>\n</ol>\n</li>") || shown.contains("</li>\n</ul>\n</li>"), "{shown}");
        assert!(!shown.contains("<pre>"), "{shown}");
    }
}
