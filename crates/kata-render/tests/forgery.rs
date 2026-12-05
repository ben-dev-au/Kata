// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cards that try to forge or disturb the cloze markers, and image addresses
//! that try to reach another host.

mod common;
use common::{Tok, assert_balanced, assert_linear, assert_safe, cloze_text, tokens};
use kata_render::Renderer;

fn render(text: &str) -> String {
    let html = Renderer::new().render(text, true);
    assert_safe(&html);
    assert_balanced(&html);
    html
}

fn has_cloze(html: &str) -> bool {
    html.contains("kata-cloze")
}

#[test]
fn encoded_sentinel_in_a_link_title_cannot_open_an_attribute() {
    for entity in ["&#x1D000;", "&#118784;", "&#x01d000;", "&#x1D002;", "&#x1D001;", "&#xE000;"] {
        let html = render(&format!(r#"[a](https://x.com "{entity}") " onmouseover="alert(1)" **z**"#));
        assert!(html.contains("<strong>z</strong>"), "{entity}: {html}");
    }
}

#[test]
fn encoded_sentinel_in_raw_html_cannot_open_an_attribute() {
    for entity in ["&#x1D000;", "&#118784", "&#00118784;", "&#X1D000"] {
        let html =
            render(&format!(r#"<img alt="{entity}" src="a.png"> " src=x onerror="alert(1)" x="y" <b>z</b>"#));
        assert!(html.contains("<b>z</b>"), "{entity}: {html}");
    }
}

#[test]
fn forged_close_cannot_leak_an_answer() {
    let html = render("{{c1::secret &#x1D002;1&#x1D002; still answer}}");
    let (inside, outside) = cloze_text(&html, 1);
    assert!(inside.contains("still answer"), "{html}");
    assert!(!outside.contains("answer"), "{html}");
}

#[test]
fn forged_opener_makes_no_cloze_and_deletes_nothing() {
    for text in [
        "&#x1D000;5&#x1D000;forged&#x1D002;5&#x1D002;",
        "&#x1D000;abc&#x1D000;forged&#x1D002;",
        "&#x1D000;forged world",
    ] {
        let html = render(text);
        assert!(!has_cloze(&html), "{text}: {html}");
        assert!(html.contains("forged"), "{text}: {html}");
    }
}

#[test]
fn forged_hint_keeps_the_cloze() {
    let html = render("{{c1::Canberra::&#x1D000;}}");
    assert!(has_cloze(&html), "{html}");
}

#[test]
fn many_encoded_hints_are_linear() {
    let input = |n| "&#x1D001;".repeat(n);
    let renderer = Renderer::new();
    let html = assert_linear(input, 120_000, |text| renderer.render(text, true));
    assert_safe(&html);
    assert_balanced(&html);
}

#[test]
fn a_close_pairs_only_with_its_own_opener() {
    let html = render("{{c1::answer [t](https://x/}}{{c2::) more}}");
    let (one, _) = cloze_text(&html, 1);
    assert!(!one.contains("more"), "c2's answer is not c1's: {html}");
}

#[test]
fn clozes_do_not_change_emphasis() {
    assert!(render("the {{c1::_Iliad_}} by Homer").contains("<em>"), "underscore italics");
    assert!(render("a {{c1::__bold__}} word").contains("<strong>"), "underscore bold");
    assert!(render("a {{c1::*it*}} word").contains("<em>"), "star italics");
}

fn hrefs(html: &str) -> Vec<Option<String>> {
    tokens(html)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Start { name, attrs } if name == "a" => {
                Some(attrs.into_iter().find(|(k, _)| k == "href").map(|(_, v)| v))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn link_addresses_carry_no_markers() {
    // An autolink ends where a cloze starts, so the answer stays out of the
    // address and hides with its span.
    let html = render("visit https://x.com/{{c1::path}} now");
    assert_eq!(hrefs(&html), [Some("https://x.com/".into())]);
    assert_eq!(cloze_text(&html, 1).0, "path");
    assert_eq!(hrefs(&render("[t]({{c1::https://a.com}})")), [Some("https://a.com".into())]);
    for href in hrefs(&render("see {{c1::https://rust-lang.org}} now")) {
        assert_eq!(href.as_deref(), Some("https://rust-lang.org"));
    }
}

#[test]
fn network_path_image_addresses_are_dropped() {
    for src in [
        "/&#9;/evil.com/x.png",
        r"/\evil.com/x.png",
        r"\\evil.com/x.png",
        "/\n/evil.com/x.png",
        "\t//evil.com/x.png",
        "&#1;http://evil.com/x.png",
        "&#x1f;//evil.com/x.png",
        "&#x7f;//evil.com/x.png",
        "http://evil.com/x.png&#1;",
    ] {
        let html = Renderer::new().render(&format!(r#"<img src="{src}">"#), false);
        assert!(!html.contains("src="), "{src:?}: {html}");
    }
}

/// A cloze inside an attribute must not let a scheme be joined back together
/// after sanitising judged the value.
#[test]
fn a_cloze_cannot_rebuild_a_url_scheme() {
    for text in [
        r#"<a href="java{{c1::}}script:alert(1)">click</a>"#,
        r#"<a href="java{{c1::x}}script:alert(1)">click</a>"#,
        r#"<img src="ht{{c1::}}tp://tracker.example/p.png">"#,
        r#"<img src="/{{c1::}}/tracker.example/p.png">"#,
        r#"<img src="da{{c1::}}ta:image/png;base64,AAAA">"#,
        r#"<a href="mail{{c1::}}to:x@example.org" title="{{c2::t}}">m</a>"#,
    ] {
        let html = Renderer::new().render(text, true);
        assert_safe(&html);
        assert!(!html.contains("href=") && !html.contains("src="), "{text}: {html}");
    }
}
