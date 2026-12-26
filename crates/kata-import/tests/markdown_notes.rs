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

/// A picture the file holds as `name`, typed as `typed`: what is written,
/// and whether it is linked.
fn pictured(name: &str, typed: &str) -> (String, bool) {
    let media = BTreeSet::from([name.to_string()]);
    let options = ConvertOptions { media: &media, code_field: false, language_hint: None };
    let (markdown, changes) = markdown_as_written(typed, &options, &mut Vec::new());
    (markdown, changes.linked == [name] && changes.missing.is_empty())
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
        format!("{}{}\\)", "\\( ".repeat(90_000), "\\".repeat(200_000)),
        format!("{}{}\\)", "\\(`x".repeat(90_000), " ".repeat(200_000)),
        "![a](&lt;b ".repeat(40_000),
        "![a](b(".repeat(40_000),
        format!("{}<div {MONO}>```</div>", format!("<div {MONO}>a</div>").repeat(20_000)),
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
    let lines = "a\n".repeat(50_000);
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

const MONO: &str = "style=\"font-family: Menlo, monospace\"";

#[test]
fn code_pasted_in_a_code_font_is_code() {
    let line = |text: &str| format!("<div {MONO}>{text}</div>");
    let lines = [line("# add two"), line("def add(a, b):"), line("&nbsp; &nbsp; return a + b")].concat();
    let one = format!(
        "<div {MONO}><div># add two</div><div>def add(a, b):</div><div>&nbsp; &nbsp; return a + b</div></div>"
    );
    let fence = "```python\n# add two\ndef add(a, b):\n    return a + b\n```";
    for html in [&lines, &one] {
        assert_eq!(written(html), fence);
        let notes = [("a", html.as_str()), ("b", html), ("c", html), ("d", "plain")];
        assert!(!planned(&package("Basic", "{{Front}}", &notes)).types[0].markdown);
    }
    assert_eq!(written(&format!("Say <span {MONO}># a comment</span>")), "Say `# a comment`");
    // Markdown typed in a code font still says so with a fence.
    let typed = [line("Run:"), line("```sh"), line("ls"), line("```")].concat();
    assert_eq!(written(&typed), "Run:\n```sh\nls\n```");
}

#[test]
fn a_code_field_is_code_whatever_signs_its_language_has() {
    let front = "<pre><code>{{Front}}</code></pre><script>marked.parse(q)</script>";
    let read = |code: &str| planned(&package("Notes", front, &[(code, "x")])).cards[0].card.new.front.clone();
    let script = read("const s = `a ${x}`;<br>if (a &lt; b) {<br>&nbsp; f(*p);<br>}");
    assert!(script.starts_with("```") && script.contains("\nif (a < b) {\n  f(*p);\n}\n```"), "{script}");
    assert!(read("d=`date`<br># say it<br>echo $d").contains("\n# say it\n"));
    assert!(read("def f(**a):<br>&nbsp; g(**a)").contains("\n  g(**a)\n"));
    // A fence inside a comment or a docstring is the code's own.
    let doc = read("/// ```<br>/// add(1);<br>/// ```<br>fn add&lt;T&gt;(a: T) {}<br># x");
    assert!(doc.starts_with("````") || doc.starts_with("```"), "{doc}");
    assert!(doc.contains("\nfn add<T>(a: T) {}\n# x\n"), "{doc}");
    // A fence typed first is the field's own.
    assert_eq!(read("```rust<br>let a = 1;<br>```"), "```rust\nlet a = 1;\n```");
}

#[test]
fn a_price_or_a_variable_beside_bold_is_not_maths() {
    for (html, shown) in [
        ("Set $PATH or <b>$HOME</b> first", "Set \\$PATH or **\\$HOME** first"),
        ("echo $USER <i>$SHELL</i>", "echo \\$USER *\\$SHELL*"),
    ] {
        assert_eq!(written(html), shown);
        assert_eq!(converted(html).1.maths, 0);
    }
    assert_eq!(written("<b>$x$</b>2"), "<b>$x$</b>2", "maths in bold stays maths");
    assert_eq!(written("costs $5 or $6 &lt;b&gt;"), "costs $5 or $6 \\<b>", "a digit after it ends no maths");
}

#[test]
fn a_line_that_starts_with_a_bar_is_a_table_only_over_a_rule() {
    assert_eq!(written("$$<br>|x|&lt;y<br>$$"), "$$\n|x|<y\n$$");
    assert_eq!(written("\\[<br>|x| &lt; \\epsilon<br>\\]"), "$$|x| < \\epsilon$$");
    let table = "| a | b |<br>|---|:-:|<br>| `x` | &lt;b&gt; |";
    assert_eq!(written(table), "| a | b |\n|---|:-:|\n| `x` | \\<b> |");
}

#[test]
fn what_no_card_shows_says_nothing_of_the_type() {
    let mut package = package("Basic", "{{Front}}", &[("5*3*2 and __init__", "see `x`"), ("a", "use `y`")]);
    for t in package.types.values_mut() {
        t.templates[0].back = "{{Front}}".into();
    }
    assert!(!planned(&package).types[0].markdown);
}

#[test]
fn words_from_other_scripts_and_a_style_are_not_markdown() {
    let read =
        |front: &str, notes: &[(&str, &str)]| planned(&package("Basic", front, notes)).types[0].markdown;
    assert!(!read("{{Front}}", &[("al-`ilm wa-l-`amal", "knowledge"), ("al-`ayn wa-l-`aql", "eye")]));
    assert!(!read("<div class=\"markdown-body\">{{Front}}</div>", &[("5*3*2", "30")]));
    // Stars after a bullet are a footnote's, or a sum's.
    assert!(!read("{{Front}}", &[("* see *b*", "x"), ("* 2 * 3", "y")]));
}

#[test]
fn a_line_of_only_space_is_a_blank_line() {
    let html = "<div>```py</div><div>a = 1</div><div>&nbsp;</div><div>b = 2</div><div>```</div>";
    assert_eq!(written(html), "```py\na = 1\n \nb = 2\n```");
    assert_eq!(written("<div>- a</div><div>&nbsp;</div><div>para</div>"), "- a\n\npara");
    assert_eq!(written("<div>a</div><div>&nbsp;</div><div><br></div><div>b</div>"), "a\n\nb");
    assert_eq!(written("<div>```</div><div>&nbsp; &nbsp; <i>x</i></div><div>```</div>"), "```\n    x\n```");
}

#[test]
fn a_typed_picture_is_brought_in_however_it_is_named() {
    for (name, typed, shown) in [
        ("cell.png", "![a `b` c](cell.png)", "![a `b` c](cell.png)"),
        ("cell.png", "![cost $x$ y](cell.png)", "![cost $x$ y](cell.png)"),
        ("my pic.png", "![x](&lt;my pic.png&gt;)", "![x](my%20pic.png)"),
        ("fig(1).png", "![x](fig(1).png) b", "![x](fig(1).png) b"),
    ] {
        assert_eq!(pictured(name, typed), (shown.to_string(), true), "{typed}");
    }
    assert_eq!(written("`![x](cell.png)`"), "`![x](cell.png)`");
    assert_eq!(written("[text](&lt;a b&gt;)"), "[text](<a b>)");
}

#[test]
fn a_cell_a_marker_and_a_highlighter_keep_what_they_show() {
    assert_eq!(
        written("<table><tr><td><code>a<br>b</code></td><td>c</td></tr></table>"),
        "| `a`<br>`b` | c |\n| --- | --- |"
    );
    assert_eq!(written("<b>*</b> footnote"), "<b>*</b> footnote");
    assert_eq!(written("<b>1.</b> first"), "**1.** first");
    let table = "<table class=\"highlighttable\"><tr><td class=\"linenos\"><pre>1\n2</pre></td>\
                 <td class=\"code\"><pre>a = 1\nb = 2</pre></td></tr></table>";
    assert!(written(table).ends_with("a = 1\nb = 2\n```"), "{}", written(table));
}

#[test]
fn a_mark_whose_other_half_is_in_code_is_left_out() {
    assert_eq!(written("`a <b>b` c</b> d"), "`a b` c d");
    assert_eq!(written("<b>a `b</b> c` d"), "a `b c` d");
}

#[test]
fn marks_that_pair_with_code_or_maths_go() {
    assert_eq!(written("$a <b>b$ c</b> d"), "$a b$ c d");
    assert_eq!(written("<b>a $b</b> c$ d"), "a $b c$ d");
}

#[test]
fn a_cards_changes_count_once_however_many_fields_have_them() {
    let red = "<span style=\"color: red\">one</span> \\(a\\)";
    let front = "{{Front}}<script>markdownit()</script>";
    let plan = planned(&package("Basic", front, &[(red, red), ("a", "b")]));
    assert_eq!((plan.content.colour, plan.content.maths), (1, 1));
}

#[test]
fn colour_on_nothing_isnt_counted() {
    assert_eq!(converted("a<span style=\"color: red\"> </span>b").1.colour, 0);
}

#[test]
fn code_by_an_element_keeps_apart_from_a_typed_backtick() {
    assert_eq!(written("<code>a</code>`b`"), "`a` `b`");
    assert_eq!(written("`b`<code>a</code>"), "`b` `a`");
}

#[test]
fn space_between_a_lists_items_is_not_an_item() {
    assert_eq!(written("<ul> <li>a</li> \n <li>b</li> </ul>"), "- a\n- b");
}

#[test]
fn a_long_file_is_judged_all_through() {
    // The first notes are plain, and most of the rest are Markdown.
    let notes: Vec<(&str, &str)> =
        (0..1000).map(|i| if i < 420 { ("a", "b") } else { ("a", "a `b`") }).collect();
    assert!(planned(&package("Basic", "{{Front}}", &notes)).types[0].markdown);
}

#[test]
fn signs_beside_letters_that_take_no_spaces_are_markdown() {
    // Chinese and Japanese put no space before a backtick or a star.
    let read = |notes: &[(&str, &str)]| planned(&package("Basic", "{{Front}}", notes)).types[0].markdown;
    assert!(read(&[("使用`git add`命令", "x"), ("这是**重点**吗", "y")]));
    assert!(read(&[("これは**木**です", "x"), ("`ls`を使う", "y")]));
    assert!(!read(&[("他说`好", "x"), ("木*と*水", "y")]));
}

#[test]
fn a_picture_or_a_table_among_code_is_kept() {
    let (markdown, changes) = converted(&format!("<div {MONO}>a = 1<br><img src=\"cell.png\"></div>"));
    assert!(markdown.contains("a = 1") && markdown.contains("![](cell.png)"), "{markdown}");
    assert_eq!(changes.linked, ["cell.png"]);
    let table = format!("<div {MONO}><table><tr><td>**a**</td><td>b</td></tr></table></div>");
    assert_eq!(written(&table), "| **a** | b |\n| --- | --- |");
    let (markdown, changes) = converted("<pre>a = 1<img src=\"cell.png\"></pre>");
    assert_eq!(markdown, "```\na = 1\n```\n\n![](cell.png)");
    assert_eq!(changes.linked, ["cell.png"]);
    assert_eq!(written("<pre><img src=\"cell.png\"></pre>"), "![](cell.png)");
}

#[test]
fn words_beside_a_highlighters_code_are_kept() {
    let html = "<div class=\"highlight\">Key point: <b>heaps</b><pre>a = 1</pre>and more</div>";
    assert_eq!(written(html), "Key point: **heaps**\n\n```\na = 1\n```\n\nand more");
    // Line numbers are not words.
    assert_eq!(written("<div class=\"highlight\"><span>1</span><pre>a = 1</pre></div>"), "```\na = 1\n```");
}

#[test]
fn markdown_typed_in_a_code_font_is_markdown() {
    let line = |text: &str| format!("<div {MONO}>{text}</div>");
    assert_eq!(written(&line("What is **a heap** in `C`?")), "What is **a heap** in `C`?");
    // A program that has the same signs is still one.
    let script = [line("const s = `a`;"), line("f(`b`);")].concat();
    assert_eq!(written(&script), "```\nconst s = `a`;\nf(`b`);\n```");
}

#[test]
fn a_blank_line_in_code_pasted_line_by_line_is_one() {
    let html = format!("<div {MONO}>a</div><div {MONO}><br></div><div {MONO}>b<br></div><div {MONO}>c</div>");
    assert_eq!(written(&html), "```\na\n\nb\nc\n```");
}

#[test]
fn prose_a_template_keeps_in_a_pre_is_markdown() {
    let front = "<pre>{{Front}}</pre><script>marked.parse(q)</script>";
    let read = |text: &str| planned(&package("Notes", front, &[(text, "x")])).cards[0].card.new.front.clone();
    // Lines ending in a colon, and words a query has too, are not a program.
    let steps = "**Two kinds** of tree:<br>- red and black<br>Each one keeps its order:<br>- by its `key`";
    assert!(!read(steps).starts_with("```"), "{}", read(steps));
    let ask = "Where does a `push` go, and where from?<br>It comes from **the caller** of course.";
    assert!(!read(ask).starts_with("```"), "{}", read(ask));
    let query = "SELECT `name`<br>FROM `users`<br>WHERE `id` = 1";
    assert!(read(query).starts_with("```"), "{}", read(query));
    let line = "SELECT the `name` FROM the `users` WHERE one is here";
    assert!(read(line).starts_with("```"), "{}", read(line));
}

#[test]
fn a_dollar_before_code_holding_one_is_not_maths() {
    for (html, shown) in [
        ("What is $@ versus `$*`?", "What is \\$@ versus `$*`?"),
        ("Use <b>$PATH</b>, not `$path`", "Use **\\$PATH**, not `$path`"),
        ("$$ is the shell, `$$` too", "\\$\\$ is the shell, `$$` too"),
    ] {
        assert_eq!(written(html), shown);
        assert_eq!(converted(html).1.maths, 0, "{html}");
    }
    assert_eq!(written("so $a$ and `$b`"), "so $a$ and `$b`");
}

#[test]
fn a_dollar_in_an_address_is_left_as_it_is() {
    assert_eq!(pictured("$a.png", "![x]($a.png) <b>$c</b>"), ("![x]($a.png) **\\$c**".to_string(), true));
    assert_eq!(written("https://a.example/?q=$x and <b>$y</b>"), "https://a.example/?q=$x and **\\$y**");
}

#[test]
fn a_script_among_code_shows_nothing() {
    assert_eq!(written(&format!("<div {MONO}>a = 1<script>x()</script></div>")), "```\na = 1\n```");
    assert_eq!(written("<pre>a = 1<script>x()</script></pre>"), "```\na = 1\n```");
}

#[test]
fn the_lines_of_a_pre_in_a_cell_stay_apart() {
    let html = "<table><tr><td><pre>a\nb</pre></td><td>c</td></tr></table>";
    assert_eq!(written(html), "<table><tbody><tr><td><pre>a<br>b</pre></td><td>c</td></tr></tbody></table>");
}

#[test]
fn a_picture_put_in_a_typed_links_brackets_is_its_address() {
    assert_eq!(written("![c](<img src=\"cell.png\">)"), "![c](cell.png)");
    assert_eq!(pictured("fig(1).png", "![x](fig(1).png \"t\")"), ("![x](fig(1).png \"t\")".into(), true));
}

#[test]
fn lists_alone_say_markdown_only_as_a_habit() {
    let read = |notes: &[(&str, &str)]| planned(&package("Basic", "{{Front}}", notes)).types[0].markdown;
    let list = ("- one<br>- two", "x");
    assert!(!read(&[list, list]));
    assert!(read(&[list, list, list]));
    // What a shell runs, given to a name, is not Markdown's.
    assert!(!read(&[("d=`date`", "x"), ("e=`ls` f=`ls`", "y")]));
}

#[test]
fn a_field_shown_as_code_says_nothing_of_the_others() {
    let code = "see `x` and **y**";
    let mut package = package("Basic", "{{Front}}", &[("a", code), ("b", code)]);
    for t in package.types.values_mut() {
        t.templates[0].back = "{{Front}}<pre>{{Back}}</pre>".into();
    }
    let kind = &planned(&package).types[0];
    assert!(!kind.markdown);
}

#[test]
fn one_dollar_beside_formatting_is_left_as_it_is() {
    assert_eq!(written("costs $5 <b>now</b>"), "costs $5 **now**");
}

#[test]
fn ankis_maths_that_would_break_as_dollars_stays_as_it_is() {
    for html in ["\\(`a`\\)", "\\(a\\\\)"] {
        assert_eq!(converted(html).1.maths, 0, "{html}: {}", written(html));
    }
    assert_eq!(written("costs $<code>5</code> and $6"), "costs \\$`5` and \\$6");
    assert_eq!(written("a $<code>b</code>$ c"), "a \\$`b`\\$ c");
}

#[test]
fn a_bar_over_dashes_with_no_bar_is_no_table() {
    assert_eq!(written("$$<br>|x&lt;y<br>---<br>$$"), "$$\n|x\\<y\n---\n$$");
    // Each row stands alone, so what one opens another never closes.
    let table = "| a |<br>|---|<br>| `b |<br>| &lt;i&gt; c` |";
    assert_eq!(written(table), "| a |\n|---|\n| `b |\n| \\<i> c` |");
}

#[test]
fn a_bracket_that_ends_no_address_is_text() {
    assert_eq!(written("[a](&lt;b&gt;c)"), "[a](\\<b>c)");
}

#[test]
fn blank_lines_in_a_code_font_are_no_code() {
    assert_eq!(written(&format!("a<div {MONO}><br></div>b")), "a\n\nb");
}

#[test]
fn a_program_with_comments_is_code_and_not_headings() {
    let line = |text: &&str| format!("<div {MONO}>{text}</div>");
    for lines in [
        &["# show the date", "echo `date`"][..],
        &["# cube it", "y = x ** 3 ** 2", "print(y)"],
        &["CREATE TABLE `users` (", "- `id` INT", ")"],
        &["#!/bin/bash", "# back up the folder", "d=/tmp", "tar czf `date +%F`.tgz $d", "# done"],
    ] {
        let html: String = lines.iter().map(line).collect();
        assert_eq!(written(&html), format!("```\n{}\n```", lines.join("\n")));
    }
    let notes = ["# The date", "Run `date` to see what day it is"];
    assert_eq!(written(&notes.iter().map(line).collect::<String>()), notes.join("\n"));
}

#[test]
fn a_picture_in_any_code_is_kept_after_it() {
    const IMG: &str = "<img src=\"cell.png\">";
    for (html, shown) in [
        (format!("see <code>a = 1{IMG}</code> end"), "see `a = 1` ![](cell.png) end"),
        (format!("<code>{IMG}</code>"), "![](cell.png)"),
        (format!("<font face=\"Courier New\">{IMG}</font>"), "![](cell.png)"),
        (format!("<span {MONO}>a = 1<br>b = 2{IMG}</span>"), "```\na = 1\nb = 2\n```\n\n![](cell.png)"),
        (
            format!("<div {MONO}># add two</div><div {MONO}>&nbsp; f(a){IMG}</div>"),
            "```\n# add two\n  f(a)\n```\n\n![](cell.png)",
        ),
    ] {
        let (markdown, changes) = converted(&html);
        assert_eq!(markdown, shown, "{html}");
        assert_eq!((changes.images, &changes.linked[..]), (1, &["cell.png".to_string()][..]), "{html}");
    }
    // Brackets in its words are not maths.
    let (markdown, changes) =
        converted("<pre>a<img src=\"cell.png\" alt=\"[x]\"></pre><img src=\"cell.png\" alt=\"[x]\">");
    assert_eq!(markdown, "```\na\n```\n\n![(x)](cell.png)\n\n![(x)](cell.png)");
    assert_eq!(changes.maths, 0);
}

#[test]
fn every_block_a_highlighter_wraps_is_kept() {
    for (html, shown) in [
        (
            "<div class=\"highlight\"><pre>a = 1</pre><pre>b = 2</pre></div>",
            "```\na = 1\n```\n\n```\nb = 2\n```",
        ),
        ("<div class=\"highlight\"><pre>6 * 7</pre>= 42</div>", "```\n6 * 7\n```\n\n= 42"),
        (
            "<table class=\"highlighttable\"><tr><th colspan=2>main.py</th></tr>\
             <tr><td>1</td><td class=\"code\"><pre>a = 1</pre></td></tr>\
             <tr><td>2</td><td class=\"code\"><pre>b = 2</pre></td></tr></table>",
            "main.py\n\n```\na = 1\nb = 2\n```",
        ),
        ("<pre><div>a = 1</div><div>b = 2</div></pre>", "```\na = 1\nb = 2\n```"),
        (
            "<pre>x<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table></pre>",
            "```\nx\na b\nc d\n```",
        ),
    ] {
        assert_eq!(written(html), shown, "{html}");
    }
}

#[test]
fn markdown_in_nested_code_fonts_is_judged_once() {
    let words = "**a** word is here `b` ".repeat(4_000);
    let nested = |tag: &str| {
        let html =
            format!("{}{words}{}", format!("<{tag} {MONO}>").repeat(150), format!("</{tag}>").repeat(150));
        let start = std::time::Instant::now();
        assert!(written(&html).starts_with("**a** word"));
        start.elapsed()
    };
    let once = std::time::Instant::now();
    written(&format!("<div {MONO}>{words}</div>"));
    let most = once.elapsed() * 20;
    for tag in ["div", "span"] {
        let took = nested(tag);
        assert!(took < most, "{tag}: {took:?}");
    }
}

#[test]
fn an_indented_line_after_a_rule_is_code() {
    assert_eq!(written("a<br><br>---<br>&nbsp; &nbsp; x&lt;y&gt; = 1"), "a\n\n---\n    x<y> = 1");
}

#[test]
fn a_price_before_code_with_a_dollar_leaves_the_code() {
    assert_eq!(written("costs $5 and <code>a$</code> now"), "costs \\$5 and `a$` now");
    assert_eq!(written("$x <code>y</code> z$"), "$x y z$", "maths around it is maths");
}

#[test]
fn a_links_words_with_a_lone_bracket_stay_its_words() {
    let link = |words: &str| written(&format!("see <a href=\"https://example.com/a\">{words}</a>"));
    assert_eq!(link("b] c"), "see [b\\] c](https://example.com/a)");
    assert_eq!(link("a [b c"), "see [a \\[b c](https://example.com/a)");
    assert_eq!(link("[1] <b>two</b>"), "see [[1] **two**](https://example.com/a)");
    assert_eq!(link("a <code>x[</code>"), "see [a `x[`](https://example.com/a)", "code is no bracket");
    assert_eq!(link("on $[0,1)$ here"), "see [on $[0,1)$ here](https://example.com/a)", "nor is maths");
}

#[test]
fn code_that_names_its_language_keeps_it() {
    let html = "<code class=\"language-python\">let x = 1;<br>let y = 2;</code>";
    let fenced = "```python\nlet x = 1;\nlet y = 2;\n```";
    assert_eq!(converted(html).0, fenced);
    let options = ConvertOptions { media: &BTreeSet::new(), code_field: false, language_hint: None };
    assert_eq!(kata_import::convert::to_markdown(html, &options).markdown, fenced);
}

#[test]
fn a_field_of_tags_says_nothing_of_markdown() {
    let marks = "- one<br>- two **three** `four`";
    let mut package = package("Basic", "{{Front}}", &[("a", marks), ("b", marks), ("c", marks)]);
    for t in package.types.values_mut() {
        t.fields[1] = "Tags".into();
        t.templates[0].back = "{{Front}}<hr>{{Tags}}".into();
        t.fields.push("More".into());
        t.templates[0].back.push_str("{{More}}");
    }
    for note in &mut package.notes {
        note.fields.push("plain".into());
    }
    assert!(!planned(&package).types[0].markdown);
}

#[test]
fn a_rule_of_spaced_marks_ends_a_paragraph() {
    for typed in ["a `x &lt;b&gt;<br>RULE<br>y` b", "a \\(x<br>RULE<br>y\\) b"] {
        let with = |rule: &str| written(&typed.replace("RULE", rule)).replace(rule, "RULE");
        for rule in ["_ _ _", "__  _", "- - -", "* * *"] {
            assert_eq!(with(rule), with("___"), "{typed}");
        }
        assert_ne!(with("_ _"), with("___"), "two marks are no rule: {typed}");
    }
    // Nor is it a list item, whose words the next line's would be.
    for rule in ["- - -", "* * *", "> - - -"] {
        let after = |rule: &str| written(&format!("{rule}<br><br>&nbsp;&nbsp;&nbsp;&nbsp;a &lt;b&gt; *c*"));
        assert_eq!(after(rule).replace(rule, "___"), after("___"));
    }
    assert_eq!(written("- - a &lt;b&gt;"), "- - a \\<b>");
    // Four spaces in, just after words, it is more of them.
    for rule in ["* * *", "- - -", "---"] {
        let far = "&nbsp;&nbsp;&nbsp;&nbsp;";
        let typed = written(&format!("words<br>{far}{rule}<br>{far}List&lt;String&gt; x"));
        assert!(typed.ends_with("List\\<String> x"), "{typed}");
    }
}

#[test]
fn a_line_of_spaces_in_a_typed_fence_is_kept() {
    let fence = |line: &str| written(&format!("<div>```</div><div>a</div>{line}<div>b</div><div>```</div>"));
    assert_eq!(fence("<div><br></div>"), "```\na\n\nb\n```");
    for spaces in ["<div> </div>", "<div><span> </span></div>", "<div><b> </b> </div>"] {
        assert_eq!(fence(spaces), "```\na\n\nb\n```", "{spaces}");
    }
    assert!(fence("<div> <img src=\"cell.png\"></div>").contains("cell.png"));
    // Between blocks the source's own spacing is no line.
    assert_eq!(fence("\n"), "```\na\nb\n```");
}

#[test]
fn code_over_lines_in_a_heading_or_a_link_stays_in_it() {
    assert_eq!(written("<h2>Run <code>a = 1<br>b = 2</code></h2>"), "## Run `a = 1` `b = 2`");
    assert_eq!(
        written("<a href=\"https://example.com/x\"><code>a = 1<br>b = 2</code></a>"),
        "[`a = 1` `b = 2`](https://example.com/x)"
    );
}

#[test]
fn short_words_round_a_fence_a_template_shows_as_code_are_markdown() {
    let front = "<pre class=\"markdown\">{{Front}}</pre>";
    for (before, after) in [
        ("Input:", "Output:"),
        ("## Closures", "Prints:"),
        ("Use `git rebase`:", "Then:"),
        ("- Question:", "- Answer:"),
        ("INNER JOIN vs LEFT JOIN", "both;"),
    ] {
        let field = format!("{before}<br>```<br>3 4<br>```<br>{after}<br>```<br>7<br>```");
        let plan = planned(&package("Code", front, &[(field.as_str(), "b"); 3]));
        assert_eq!(plan.cards[0].card.new.front, field.replace("<br>", "\n"));
    }
}

#[test]
fn a_line_in_a_code_font_in_a_heading_or_a_link_is_code() {
    let mono = "style=\"font-family: Courier New\"";
    assert_eq!(written(&format!("<h3><p {mono}>__init__</p></h3>")), "### `__init__`");
    assert_eq!(written(&format!("<h2><div {mono}>x = a*b*c</div></h2>")), "## `x = a*b*c`");
    assert_eq!(
        written(&format!(
            "<a href=\"https://example.com/x\"><div {mono}>a = $x</div><div {mono}>b</div></a>"
        )),
        "[`a = $x` `b`](https://example.com/x)"
    );
    assert_eq!(
        written("<h2>Run<pre><code class=\"language-python\">a = 1\nb = 2</code></pre></h2>"),
        "## Run `a = 1` `b = 2`"
    );
    let shown =
        "<div class=\"highlight\"><pre><code class=\"language-python\">a = 1\nb = 2</code></pre></div>";
    assert_eq!(written(&format!("<h2>Run{shown}now</h2>")), "## Run `a = 1` `b = 2` now");
    // What comes next isn't part of it.
    for after in ["words", "<b>words</b>", "{{c1::words}}"] {
        let next = written(after);
        assert_eq!(written(&format!("<h2><div {mono}>a</div>{after}</h2>")), format!("## `a` {next}"));
    }
}

#[test]
fn a_line_in_a_code_font_in_a_table_keeps_its_maths_and_clozes() {
    let cell = |held: &str| {
        written(&format!(
            "<table><tr><td><div style=\"font-family: Courier New\">{held}</div>after</td></tr></table>"
        ))
    };
    assert!(cell("a").starts_with("| a<br>after |"), "{}", cell("a"));
    assert!(cell("\\(x^2\\)").contains("$x^2$"), "{}", cell("\\(x^2\\)"));
    let hidden = cell("{{c1::<img src=\"cell.png\"> tail}}");
    assert!(hidden.contains("cell.png) tail}}"), "the picture stays hidden: {hidden}");
}
