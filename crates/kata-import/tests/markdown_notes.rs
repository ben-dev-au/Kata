// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes written in Markdown: an Anki note type whose template turns
//! Markdown into a page keeps Markdown in its fields, wrapped in the HTML
//! Anki's editor adds. It comes in as the Markdown it is.

mod common;

use std::collections::{BTreeSet, HashMap};

use common::{LEGACY_SCHEMA, basic_package, legacy_with, read_bytes};
use kata_import::convert::{Changes, ConvertOptions, markdown_as_written};
use kata_import::plan::{self, Again, ImportPlan};
use kata_import::{Limits, Package};

const NOW: i64 = 1_803_945_600_000;

fn converted(html: &str) -> (String, Changes) {
    let media = BTreeSet::from(["cell.png".to_string()]);
    let options = ConvertOptions { media: &media, code_field: false, language_hint: None };
    markdown_as_written(html, &options, &mut Vec::new())
}

fn written(html: &str) -> String {
    converted(html).0
}

fn planned(package: &Package) -> ImportPlan {
    plan::build(package, &HashMap::new(), Again::Update, NOW)
}

/// A package of one note type, its question side `front`, with `notes`.
fn package(name: &str, front: &str, notes: &[(&str, &str)]) -> Package {
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        let models = serde_json::json!({ "7": {
            "id": 7, "name": name, "type": 0, "css": "",
            "flds": [{ "name": "Front", "ord": 0 }, { "name": "Back", "ord": 1 }],
            "tmpls": [{ "name": "Card 1", "ord": 0, "qfmt": front, "afmt": "{{Front}}<hr>{{Back}}" }],
        }});
        c.execute("UPDATE col SET models = ?1", [models.to_string()]).unwrap();
        for (i, (front, back)) in (1_i64..).zip(notes) {
            c.execute(
                "INSERT INTO notes VALUES (?1, ?2, 7, 5, '', ?3 || char(31) || ?4)",
                (i, format!("g{i}"), front, back),
            )
            .unwrap();
            c.execute("INSERT INTO cards VALUES (?1, ?1, 1, 0, 0, 0)", [i]).unwrap();
        }
    });
    read_bytes(&bytes, &Limits::DEFAULT).unwrap()
}

#[test]
fn a_fence_keeps_its_lines_indents_and_signs() {
    let html = "Add a node:<br>```java<br>void add(Node&lt;T&gt; n) {<br>&nbsp; &nbsp; while (a &amp;&amp; b) {<br>\
                &nbsp; &nbsp; &nbsp; &nbsp; n = *p; // [x]<br>&nbsp; &nbsp; }<br>}<br>```";
    let (markdown, changes) = converted(html);
    assert_eq!(
        markdown,
        "Add a node:\n```java\nvoid add(Node<T> n) {\n    while (a && b) {\n        n = *p; // [x]\n    }\n}\n```"
    );
    assert_eq!((changes.code_blocks, changes.code_stated), (1, 1));
}

#[test]
fn lists_bold_code_and_maths_stay_markdown() {
    assert_eq!(
        written("- A **quick** list.<br>- Uses `snake_case`.<br><br>1. $O(\\log n)$ time"),
        "- A **quick** list.\n- Uses `snake_case`.\n\n1. $O(\\log n)$ time"
    );
}

#[test]
fn each_way_anki_writes_a_line_is_one_line() {
    assert_eq!(
        written("# One<div>- two</div><div>- three</div><div><br></div><div>four</div>"),
        "# One\n- two\n- three\n\nfour"
    );
    assert_eq!(written("<p>one</p><p>two</p>"), "one\n\ntwo");
    assert_eq!(written("one<br>\ntwo\nthree"), "one\ntwo\nthree");
}

#[test]
fn an_angle_bracket_outside_code_shows_as_written() {
    // As Markdown it would be a tag, and vanish.
    assert_eq!(written("A List&lt;T&gt; and `List&lt;T&gt;`, 1 &lt; 2"), "A List\\<T> and `List<T>`, 1 < 2");
    assert_eq!(written("see &lt;https://example.org&gt;"), "see <https://example.org>");
    assert_eq!(written("the entity &amp;amp;lt; and `&amp;amp;lt;`"), "the entity \\&amp;lt; and `&amp;lt;`");
    // Maths takes it as it is.
    assert_eq!(written("$a&lt;b$ and<br>$$<br>x&lt;y<br>$$"), "$a<b$ and\n$$\nx<y\n$$");
}

#[test]
fn formatting_from_ankis_buttons_becomes_markdown_outside_code() {
    assert_eq!(written("a <b>bold</b> and <i>slanted</i> word"), "a **bold** and *slanted* word");
    assert_eq!(written("```<br>let <b>x</b> = 1;<br>```"), "```\nlet x = 1;\n```");
    assert_eq!(written("`a <b>b</b>`"), "`a b`");
    assert_eq!(
        written("x<sup>2</sup> <span style=\"color: red\">red</span> <u>line</u>"),
        "x<sup>2</sup> **red** <u>line</u>"
    );
}

#[test]
fn html_lists_tables_and_code_come_in_too() {
    assert_eq!(
        written("Two:<ul><li>**a**</li><li>b<ul><li>c</li></ul></li></ul>"),
        "Two:\n\n- **a**\n- b\n  - c"
    );
    assert_eq!(written("<ol><li>a</li><li>b</li></ol>after"), "1. a\n2. b\n\nafter");
    assert_eq!(
        written("<pre><code class=\"language-rust\">fn a() {}</code></pre>"),
        "```rust\nfn a() {}\n```"
    );
}

#[test]
fn pictures_and_links_are_kept_and_what_runs_is_not() {
    let (markdown, changes) =
        converted("**Cell** <img src=\"cell.png\"><script>x()</script><img src=\"gone.png\">");
    assert_eq!(markdown, "**Cell** ![](cell.png)![](gone.png)");
    assert_eq!(
        (changes.linked, changes.missing),
        (vec!["cell.png".to_string()], vec!["gone.png".to_string()])
    );
    assert_eq!(changes.removed, 1);
    assert_eq!(
        written(
            "[docs](<a href=\"https://example.org\">https://example.org</a>) <a href=\"https://example.org\">here</a>"
        ),
        "[docs](https://example.org) [here](https://example.org)"
    );
}

#[test]
fn ankis_own_maths_becomes_katas_and_stays_as_written_in_code() {
    let (markdown, changes) = converted("\\(x^2\\) and `\\(x\\)`");
    assert_eq!(markdown, "$x^2$ and `\\(x\\)`");
    assert_eq!(changes.maths, 1);
}

#[test]
fn a_hostile_field_reads_quickly() {
    for html in [
        "`a ".repeat(100_000),
        "<b>`</b>".repeat(20_000),
        "<div>".repeat(3_000),
        "$ &lt;a ".repeat(60_000),
        "<ul><li>".repeat(2_000),
        "$$ a ".repeat(60_000),
        "\\( a ".repeat(60_000),
        "![a](b ".repeat(60_000),
        "\\".repeat(400_000),
        "[".repeat(400_000),
        "- ".repeat(200_000),
        "$a\\".repeat(100_000),
        format!("{}$\\)", "\\( ".repeat(100_000)),
        "$<b>".repeat(20_000),
        "<code>a</code>`".repeat(40_000),
    ] {
        let started = std::time::Instant::now();
        let _ = written(&html);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "{:?} {:?}",
            &html[..12],
            started.elapsed()
        );
    }
}

#[test]
fn a_type_whose_template_reads_markdown_is_markdown() {
    let front =
        "<div id=\"q\">{{Front}}</div><script>q.innerHTML = markdownit().render(q.innerHTML)</script>";
    let package = package("Notes", front, &[("What is a `heap`?", "- A **tree**"), ("plain", "words")]);
    let plan = planned(&package);
    assert!(plan.types[0].markdown);
    let first = &plan.cards[0].card.new;
    assert_eq!((first.front.as_str(), first.back.as_str()), ("What is a `heap`?", "- A **tree**"));
}

#[test]
fn a_type_most_of_whose_notes_are_markdown_is_markdown() {
    let read = |notes: &[(&str, &str)]| planned(&package("Basic", "{{Front}}", notes)).types[0].markdown;
    assert!(read(&[("What is a `heap`?", "A **tree**"), ("Uses?", "`sort`"), ("Who?", "Williams")]));
    // Lists and headings are typed as plain text too, so they need most notes.
    let lists = [("a", "- b<br>- c"), ("d", "- e<br>- f"), ("g", "# h"), ("i", "j")];
    assert!(read(&lists));
    assert!(!read(&lists[1..]));
    assert!(!read(&[("ir", "- ir<br>- irse"), ("__init__", "what a class runs")]));
}

#[test]
fn a_type_with_a_stray_star_stays_plain_text() {
    let notes =
        [("What is 2 * 3 * 4?", "24"), ("a_b_c", "costs $5 or $6"), ("Use `x`", "yes"), ("so", "it goes")];
    let plan = planned(&package("Basic", "{{Front}}", &notes));
    assert!(!plan.types[0].markdown);
    assert_eq!(plan.cards[0].card.new.front, "What is 2 \\* 3 \\* 4?");
}

#[test]
fn what_the_plan_counts_in_cards_is_cards() {
    let red = |word: &str| format!("<span style=\"color: red\">{word}</span>");
    let two = format!("{} {} \\(a\\) \\(b\\)", red("one"), red("two"));
    let bytes = basic_package(&[(two.clone(), two), ("plain".into(), "words".into())]);
    let plan = planned(&read_bytes(&bytes, &Limits::DEFAULT).unwrap());
    assert_eq!((plan.content.colour, plan.content.maths), (1, 1));
}

#[test]
fn a_template_that_only_uses_the_words_isnt_markdown() {
    for front in
        ["<p>A remarkable fact, as marked. {{Front}}</p>", "<p>Is it marked (yes or no)? {{Front}}</p>"]
    {
        assert!(!planned(&package("Basic", front, &[("one", "two")])).types[0].markdown, "{front}");
    }
    for front in
        ["<script>marked.parse(q)</script>{{Front}}", "<script>new showdown.Converter()</script>{{Front}}"]
    {
        assert!(planned(&package("Basic", front, &[("one", "two")])).types[0].markdown, "{front}");
    }
}

#[test]
fn a_fields_own_noncharacters_never_pass_for_the_readers_marks() {
    for mark in ["\u{fdd4}", "&#xFDD4;", "&#64980;"] {
        let (markdown, _) = converted(&format!("{mark}b <img src=\"cell.png\" alt=\"{mark}b\">"));
        assert_eq!(markdown, "\u{fffd}b ![\u{fffd}b](cell.png)", "{mark}");
    }
}

#[test]
fn code_with_comments_isnt_taken_for_headings() {
    let code = "# adds two<br>def add(a):<br>&nbsp; &nbsp; return a + 2";
    let fence = "```python\n# adds two\ndef add(a):\n    return a + 2\n```";
    for front in [
        "<pre><code>{{Front}}</code></pre>",
        "<pre><code>{{Front}}</code></pre><script>markdownit()</script>",
    ] {
        let plan = planned(&package("Python code", front, &[(code, "adds")]));
        assert_eq!(plan.cards[0].card.new.front, fence, "{front}");
    }
    let pre = format!("<pre>{code}</pre>");
    assert!(!planned(&package("Basic", "{{Front}}", &[(&pre, "x"), (&pre, "y")])).types[0].markdown);
}

#[test]
fn nested_blocks_round_many_lines_stay_small() {
    let lines = "a\n".repeat(200_000);
    for open in ["<ul><li>", "<blockquote>", "<b><i>", "<ol><li><b>"] {
        let html = format!("{}{lines}", open.repeat(95));
        let started = std::time::Instant::now();
        let out = written(&html);
        assert!(started.elapsed() < std::time::Duration::from_secs(3), "{open} {:?}", started.elapsed());
        assert!(out.len() < lines.len() * 20, "{open} {}", out.len());
    }
}

#[test]
fn what_the_editor_adds_in_a_typed_fence_is_only_text() {
    assert_eq!(written("```<br><code>x = 1</code><br>```"), "```\nx = 1\n```");
    assert_eq!(written("```<br><a href=\"https://example.org\">docs</a><br>```"), "```\ndocs\n```");
    assert_eq!(written("```<ul><li>one</li><li>two</li></ul>```"), "```\none\ntwo\n```");
    assert_eq!(
        written("<div>```python</div><pre>a = 1\nb = 2</pre><div>```</div>"),
        "```python\na = 1\nb = 2\n```"
    );
    assert_eq!(
        written("<code>```js<br>let a = 1;<br>let b = 2;<br>```</code>"),
        "```js\nlet a = 1;\nlet b = 2;\n```"
    );
    assert_eq!(written("<code>let a = 1;<br>let b = 2;</code>"), "```\nlet a = 1;\nlet b = 2;\n```");
    assert_eq!(
        written("<ul><li>x<br>```<br>a:<br><br>- b<br>```</li></ul>"),
        "- x\n  ```\n  a:\n  \n  - b\n  ```"
    );
    assert_eq!(written("~~~<br>if a &lt;b&gt; c<br><br><br>d<br>~~~"), "~~~\nif a <b> c\n\n\nd\n~~~");
    assert_eq!(
        written("```<br><div>grep '\\['</div><div>grep '\\]'</div>```"),
        "```\ngrep '\\['\ngrep '\\]'\n```"
    );
}

#[test]
fn dollars_that_arent_maths_dont_hide_a_tag() {
    assert_eq!(written("costs $5 for a List&lt;T&gt; and $6"), "costs $5 for a List\\<T> and $6");
    assert_eq!(written("the pid is $$<br>a Map&lt;K&gt;"), "the pid is $$\na Map\\<K>");
    assert_eq!(written("`a &lt;b&gt;<br>c` and &lt;d&gt;"), "`a <b>\nc` and \\<d>");
    assert_eq!(written("\\(a $b &lt;T&gt;\\)"), "\\(a $b \\<T>\\)");
    assert_eq!(written("\\(<code>\\)&lt;T&gt;</code>"), "\\(`\\)<T>`");
    // An address is linked up to the next space, and would take the escape.
    assert_eq!(written("https://example.org/List&lt;T&gt;"), "https://example.org/List \\<T>");
    // An escape typed already isn't undone by another.
    assert_eq!(written("\\&lt;b&gt; \\&amp;lt;"), "\\<b> \\&lt;");
}

#[test]
fn bold_shows_where_a_marker_couldnt() {
    assert_eq!(written("<b>Note:</b>text"), "<b>Note:</b>text");
    assert_eq!(written("<b>注意：</b>文字"), "<b>注意：</b>文字");
    assert_eq!(written("<b>a</b><b>b</b>"), "**a**<b>b</b>");
    assert_eq!(written("<b>Use `git add` first</b>"), "**Use `git add` first**");
    assert_eq!(written("<b>one<br>- two</b>"), "**one**\n- **two**");
    assert_eq!(written("<b>**a**</b>"), "<b>**a**</b>");
}

#[test]
fn a_picture_typed_as_markdown_is_brought_in() {
    let (markdown, changes) = converted("![Cell](cell.png) ![](gone.png) <br>```<br>![x](code.png)<br>```");
    assert_eq!(markdown, "![Cell](cell.png) ![](gone.png)\n```\n![x](code.png)\n```");
    assert_eq!(
        (changes.linked, changes.missing),
        (vec!["cell.png".to_string()], vec!["gone.png".to_string()])
    );
}

#[test]
fn html_lists_keep_their_numbers_and_everything_in_them() {
    assert_eq!(written("<ol start=\"3\"><li>a</li><li>b</li></ol>"), "3. a\n4. b");
    assert_eq!(written("<ol><li>a</li><ol><li>b</li></ol><li>c</li></ol>"), "1. a\n   1. b\n2. c");
    assert_eq!(
        written("<ul><li>a</li><br><img src=\"cell.png\"><script>x()</script></ul>"),
        "- a\n  ![](cell.png)"
    );
    assert_eq!(written("<ul>loose<li>a</li></ul>"), "- loose\n- a");
}

#[test]
fn a_table_keeps_the_markdown_in_its_cells() {
    let html = "<table><tr><td>**a**</td><td>b</td></tr><tr><td>`c`</td><td>x&lt;y&gt;</td></tr></table>";
    assert_eq!(written(html), "| **a** | b |\n| --- | --- |\n| `c` | x\\<y> |");
}

#[test]
fn text_too_deep_or_costly_to_walk_opens_no_tag() {
    let hostile = "&lt;img src=x onerror=y()&gt;";
    let deep = format!("{}{hostile}", "<ul>".repeat(260));
    let attributes: Vec<String> = (0..1_100).map(|i| format!("a{i}=1")).collect();
    let costly = format!("<p {}>{hostile}</p>", attributes.join(" "));
    for html in [deep, costly] {
        assert!(written(&html).contains("\\<img src=x"), "{}", &html[..20]);
    }
}

#[test]
fn a_block_of_code_counts_once() {
    let (_, changes) = converted("<pre><code class=\"language-rust\">fn a() {}</code></pre>");
    assert_eq!((changes.code_blocks, changes.code_stated), (1, 1));
}

#[test]
fn a_field_of_many_code_elements_is_judged_quickly() {
    let field = "<code>a</code> ".repeat(60_000);
    let package = package("Basic", "{{Front}}", &[(&field, "b"), (&field, "c")]);
    let started = std::time::Instant::now();
    assert!(!planned(&package).types[0].markdown);
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
}

#[test]
fn a_fence_left_open_ends_with_what_it_is_in() {
    assert_eq!(written("<ul><li>```<br>a</li></ul>b &lt;T&gt;"), "- ```\n  a\n  ```\n\nb \\<T>");
    assert_eq!(written("<blockquote>```<br>a</blockquote>&lt;T&gt;"), "> ```\n> a\n> ```\n\n\\<T>");
    assert_eq!(written("&gt; ```<br>&gt; &lt;a&gt;<br>&lt;T&gt;"), "> ```\n> <a>\n\\<T>");
    // One in a list inside a list ends where it says.
    assert_eq!(
        written("<ul><li>a<ul><li>b<pre>c</pre>&lt;T&gt;</li></ul></li></ul>"),
        "- a\n  - b\n    ```\n    c\n    ```\n    \\<T>"
    );
    // Backticks after words on their line open nothing.
    assert_eq!(written("a <i>```<br>b &lt;T&gt;</i>"), "a ```\nb \\<T>");
}

#[test]
fn code_by_an_element_shows_beside_typed_signs() {
    assert_eq!(written("`<code>a</code>`"), "`a`");
    assert_eq!(written("<code>a &lt;b&gt;</code>` b"), "`a <b>`\\` b");
    assert_eq!(written("\\<code>a</code>"), "\\\\`a`");
    assert_eq!(written("<b><code>a</code></b>b"), "<b>`a`</b>b");
}

#[test]
fn indented_code_is_told_from_an_indented_line() {
    let indent = "&nbsp; &nbsp; ";
    assert_eq!(written(&format!("a<br><br>{indent}&lt;b&gt;")), "a\n\n    <b>");
    assert_eq!(written(&format!("a<br>{indent}&lt;b&gt;")), "a\n    \\<b>");
    assert_eq!(written(&format!("- a<br><br>{indent}&lt;b&gt;")), "- a\n\n    \\<b>");
    assert_eq!(written(&format!("{indent}```<br>&lt;b&gt;")), "    ```\n\\<b>");
}
