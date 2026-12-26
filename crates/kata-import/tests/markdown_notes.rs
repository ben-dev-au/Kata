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
    assert_eq!(written("x<sup>2</sup> <span style=\"color: red\">red</span>"), "x<sup>2</sup> red");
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
    let notes =
        [("What is a `heap`?", "A **tree**"), ("Uses?", "- queues<br>- sorting"), ("Who?", "Williams")];
    assert!(planned(&package("Basic", "{{Front}}", &notes)).types[0].markdown);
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
