// SPDX-License-Identifier: AGPL-3.0-or-later
//! Odd, huge and pathological input.

mod common;
use common::{BUDGET, assert_safe};
use kata_render::{RENDER_VERSION, Renderer};
use std::fmt::Write as _;
use std::time::Instant;

fn timed(input: &str) -> String {
    let renderer = Renderer::new();
    let start = Instant::now();
    let html = renderer.render(input, true);
    let took = start.elapsed();
    assert!(took < BUDGET, "took {took:?}");
    assert_safe(&html);
    html
}

/// The version and a fingerprint of every golden card's HTML. When the HTML
/// changes for any reason (Kata's code, or an upgrade of comrak, ammonia,
/// syntect or two-face), raise `RENDER_VERSION` and record the new pair
/// here, so stored renders from before are redone.
const RENDERED_BY: (u32, u64) = (2, 3_875_229_790_997_326_344);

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
    assert_eq!(
        (RENDER_VERSION, hash),
        RENDERED_BY,
        "the HTML changed: raise RENDER_VERSION and record the new pair in RENDERED_BY"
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
            let start = Instant::now();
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
        let start = Instant::now();
        let html = r.render(&text, false);
        assert!(start.elapsed() < BUDGET, "took {:?}", start.elapsed());
        assert!(html.len() < 8 * text.len(), "grew from {} to {} bytes", text.len(), html.len());
        assert!(html.contains("&lt;"), "not shown as text");
    }
    let table = "<table>".to_string() + &"<tr><td><b>a</b></td><td>b</td></tr>".repeat(300) + "</table>";
    let html = r.render(&table, false);
    assert!(html.contains("<b>a</b>") && !html.contains("&lt;"));
}
