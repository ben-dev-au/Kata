// SPDX-License-Identifier: AGPL-3.0-or-later
//! Highlighted code blocks, with clozes inside.

mod common;
use common::{
    BUDGET, SENTINELS, Stopwatch, Tok, assert_balanced, assert_linear, assert_safe, cloze_text, tokens,
};
use kata_render::Renderer;
use std::fmt::Write as _;

fn render(text: &str, clozes: bool) -> String {
    let html = Renderer::new().render(text, clozes);
    assert_safe(&html);
    assert_balanced(&html);
    assert!(!html.contains(SENTINELS), "sentinel left in {html:?}");
    html
}

/// The token class wrapping each piece of text, in order.
fn classed_text(html: &str) -> Vec<(Option<String>, String)> {
    let mut stack: Vec<Option<String>> = Vec::new();
    let mut out = Vec::new();
    for tok in tokens(html) {
        match tok {
            Tok::Start { name, attrs } => {
                let class = attrs.into_iter().find(|(k, _)| k == "class").map(|(_, v)| v);
                if name == "span" {
                    stack.push(class.filter(|c| c.starts_with("tok-")));
                }
            }
            Tok::End { name } if name == "span" => {
                stack.pop();
            }
            Tok::Text(t) => out.push((stack.iter().rev().find_map(Clone::clone), t)),
            Tok::End { .. } => {}
        }
    }
    out
}

fn class_of(html: &str, word: &str) -> Option<String> {
    classed_text(html).into_iter().find(|(_, t)| t.contains(word)).and_then(|(c, _)| c)
}

#[test]
fn rust_keywords_and_functions_are_classed() {
    let html = render("```rust\nfn main() { let x = \"hi\"; }\n```", false);
    assert!(html.starts_with(r#"<pre><code class="language-rust">"#), "{html}");
    assert_eq!(class_of(&html, "fn").as_deref(), Some("tok-keyword"), "{html}");
    assert_eq!(class_of(&html, "main").as_deref(), Some("tok-function"), "{html}");
    assert_eq!(class_of(&html, "hi").as_deref(), Some("tok-string"), "{html}");
}

#[test]
fn comment_string_and_number_markers_take_their_colour() {
    let html = render("```rust\n// note\nlet s = \"hi\"; let f = 0.5;\n```", false);
    assert_eq!(class_of(&html, "// note").as_deref(), Some("tok-comment"), "{html}");
    assert_eq!(class_of(&html, "\"hi\"").as_deref(), Some("tok-string"), "{html}");
    assert_eq!(class_of(&html, "0.5").as_deref(), Some("tok-number"), "{html}");
}

#[test]
fn aliases_pick_the_language() {
    for (alias, name) in [
        ("js", "javascript"),
        ("ts", "typescript"),
        ("py", "python"),
        ("rs", "rust"),
        ("sh", "bash"),
        ("c++", "cpp"),
        ("cs", "csharp"),
        ("yml", "yaml"),
        ("RUST", "rust"),
    ] {
        let html = render(&format!("```{alias}\nx\n```"), false);
        assert!(html.contains(&format!(r#"class="language-{name}""#)), "{alias}: {html}");
    }
}

#[test]
fn every_listed_language_highlights() {
    let samples = [
        ("bash", "echo \"hi\" # c"),
        ("c", "int x = 1; // c"),
        ("cpp", "int x = 1; // c"),
        ("csharp", "var x = 1; // c"),
        ("css", "a { color: red; } /* c */"),
        ("go", "var x = 1 // c"),
        ("html", "<p class=\"x\">hi</p><!-- c -->"),
        ("java", "int x = 1; // c"),
        ("javascript", "let x = 1; // c"),
        ("json", "{\"a\": 1}"),
        ("kotlin", "val x = 1 // c"),
        ("lua", "local x = 1 -- c"),
        ("markdown", "# Title"),
        ("php", "<?php $x = 1; // c"),
        ("python", "x = 1  # c"),
        ("ruby", "x = 1 # c"),
        ("rust", "let x = 1; // c"),
        ("sql", "SELECT 1; -- c"),
        ("swift", "let x = 1 // c"),
        ("toml", "a = 1 # c"),
        ("tsx", "const x = <div />; // c"),
        ("typescript", "let x: number = 1; // c"),
        ("yaml", "a: 1 # c"),
    ];
    for (lang, code) in samples {
        let html = render(&format!("```{lang}\n{code}\n```"), false);
        assert!(html.contains("tok-"), "{lang} has no tokens: {html}");
    }
}

#[test]
fn unknown_language_is_plain_escaped_code() {
    let html = render("```klingon\na < b && c\n```", false);
    assert_eq!(html, "<pre><code>a &lt; b &amp;&amp; c\n</code></pre>\n");
}

#[test]
fn language_name_is_not_injected() {
    for info in [
        "\"><script>alert(1)</script>",
        "rust onload=x",
        "rust\" onclick=\"x",
        "language-rust\"><img src=x onerror=y>",
    ] {
        let html = render(&format!("```{info}\nx\n```"), false);
        assert!(!html.contains("onload") && !html.contains("onclick") && !html.contains("onerror"), "{html}");
    }
}

#[test]
fn cloze_inside_code_keeps_highlighting() {
    let plain = render("```rust\nfn main() {}\n```", true);
    let html = render("```rust\nfn {{c1::main}}() {}\n```", true);
    let (inside, _) = cloze_text(&html, 1);
    assert_eq!(inside, "main");
    assert_eq!(class_of(&html, "main"), class_of(&plain, "main"), "{html}");
    assert_eq!(class_of(&html, "fn"), class_of(&plain, "fn"), "{html}");
}

#[test]
fn cloze_across_tokens() {
    let html = render("```rust\nfn f() { {{c1::let x = 1}}; }\n```", true);
    let (inside, outside) = cloze_text(&html, 1);
    assert_eq!(inside, "let x = 1");
    assert!(!outside.contains("let"), "{html}");
    assert!(html.matches(r#"data-cloze="1""#).count() >= 3, "each token is its own run: {html}");
}

#[test]
fn separator_in_code_is_part_of_the_answer() {
    let html = render("```rust\nuse {{c1::std::io::Read}};\n```", true);
    let (inside, _) = cloze_text(&html, 1);
    assert_eq!(inside, "std::io::Read");
    assert!(!html.contains("data-hint"), "{html}");
}

#[test]
fn cloze_closing_braces_in_code() {
    let html = render("```rust\nfn f() {{c1::{ x }}}\n```", true);
    let (inside, _) = cloze_text(&html, 1);
    assert_eq!(inside, "{ x }");
}

#[test]
fn indented_code_is_plain() {
    let html = render("Text\n\n    plain code\n", false);
    assert!(html.contains("<pre><code>plain code\n</code></pre>"), "{html}");
}

#[test]
fn ten_thousand_lines() {
    let mut code = String::new();
    for i in 0..10_000 {
        writeln!(code, "let x{i} = {i};").unwrap();
    }
    let text = format!("```rust\n{code}```");
    let start = Stopwatch::now();
    let html = render(&text, true);
    assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
    assert!(html.contains("x9999"));
}

/// A realistic line in the slowest grammar Kata highlights.
const TS_LINE: &str = "export async function load<T extends Item>(id: string, opts?: Options): Promise<T | undefined> { const r = await fetch(`/api/${id}`); return r.ok ? (await r.json()) as T : undefined; }\n";

#[test]
fn a_huge_block_in_the_slowest_grammar_is_fast() {
    let text = format!("```typescript\n{}```", TS_LINE.repeat(10_000));
    let start = Stopwatch::now();
    render(&text, false);
    assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
}

#[test]
fn many_blocks_share_one_highlighting_allowance() {
    let text = format!("```typescript\n{}```\n\n", TS_LINE.repeat(100)).repeat(30);
    let start = Stopwatch::now();
    render(&text, false);
    assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
}

#[test]
fn code_past_the_allowance_stays_whole_and_plain() {
    let code = TS_LINE.repeat(1_000);
    let html = render(&format!("```typescript\n{code}{{{{c1::tail}}}}\n```"), true);
    let pieces = classed_text(&html);
    let all: String = pieces.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(all.trim_end(), format!("{code}tail"));
    assert!(pieces.iter().take(5).any(|(c, _)| c.is_some()), "the start is highlighted");
    // Past the first 64 KB of code (well beyond the allowance) nothing is
    // highlighted.
    let mut seen = 0;
    for (class, text) in &pieces {
        assert!(seen < 64 * 1024 || class.is_none(), "highlighted at byte {seen}");
        seen += text.len();
    }
    assert_eq!(cloze_text(&html, 1).0, "tail");
}

/// Highlighting time grows with the square of a line's length, so a very long
/// line ends highlighting for the rest of the block.
#[test]
fn a_long_line_ends_highlighting() {
    let short = "let x = 1;\n";
    let long = format!("let s = \"{}\";\n", "a".repeat(4096));
    let html = render(&format!("```rust\n{short}{long}{short}```"), false);
    let pieces = classed_text(&html);
    assert!(pieces.iter().take(3).any(|(c, _)| c.is_some()), "the first line is highlighted: {html}");
    let at_long = pieces.iter().position(|(_, t)| t.contains("let s")).unwrap();
    assert!(pieces[at_long..].iter().all(|(c, _)| c.is_none()), "{html}");
}

/// Clozes in code grow linearly in these arrangements: many in one
/// highlighted block, in a plain block, with hints, many blocks of one
/// each, and many in inline code (found by review: a scan of every marker
/// at each cut in the highlighter passed the suite).
#[test]
fn many_clozes_in_code_are_linear() {
    let inputs: [fn(usize) -> String; 5] = [
        |n| format!("```rust\n{}\n```", "{{c1::x}} ".repeat(n)),
        |n| format!("```\n{}\n```", "{{c1::x}} ".repeat(n)),
        |n| format!("```rust\n{}\n```", "let {{c1::a::hint}} = 1;\n".repeat(n)),
        |n| "```rust\nlet {{c1::a}} = 1;\n```\n\n".repeat(n),
        |n| "`{{c1::x}}` ".repeat(n),
    ];
    for input in inputs {
        let renderer = Renderer::new();
        let html = assert_linear(input, 4_000, |text| renderer.render(text, true));
        assert_safe(&html);
        assert_balanced(&html);
        assert!(!html.contains(SENTINELS), "sentinel left");
        assert!(html.contains("kata-cloze"), "no cloze made");
    }
}
