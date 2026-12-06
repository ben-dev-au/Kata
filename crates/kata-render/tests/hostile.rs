// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared decks can contain anything. None of these may survive rendering.

mod common;
use common::assert_safe;
use kata_render::Renderer;

fn safe(input: &str) -> String {
    let html = Renderer::new().render(input, false);
    assert_safe(&html);
    html
}

#[test]
fn script_tag() {
    let html = safe("Hi <script>alert(1)</script> there");
    assert!(html.contains("Hi"), "surrounding text kept: {html}");
}

#[test]
fn image_error_handler() {
    safe("<img src=x onerror=alert(1)>");
}

#[test]
fn javascript_link() {
    safe(r#"<a href="javascript:alert(1)">tap</a>"#);
}

#[test]
fn entity_encoded_javascript_link() {
    safe(r#"<a href="&#106;avascript:alert(1)">tap</a>"#);
    safe(r#"<a href="java&#x09;script:alert(1)">tap</a>"#);
}

#[test]
fn mixed_case_spaced_javascript_link() {
    safe(r#"<a href="  JaVaScRiPt:alert(1)">tap</a>"#);
}

#[test]
fn svg_onload() {
    safe("<svg onload=alert(1)><circle r=5 /></svg>");
}

#[test]
fn iframe() {
    safe(r#"<iframe src="https://example.com"></iframe>"#);
    safe(r#"<iframe srcdoc="<script>alert(1)</script>"></iframe>"#);
}

#[test]
fn style_tag_and_attribute() {
    safe("<style>body{display:none}</style>");
    safe(r#"<p style="position:fixed;inset:0">cover</p>"#);
}

#[test]
fn object_and_embed() {
    safe(r#"<object data="x.swf"></object><embed src="x.swf">"#);
}

#[test]
fn form_and_button_action() {
    safe(r#"<form action="https://example.com"><button formaction="javascript:alert(1)">go</button></form>"#);
}

#[test]
fn meta_refresh() {
    safe(r#"<meta http-equiv="refresh" content="0;url=https://example.com">"#);
}

#[test]
fn base_href() {
    safe(r#"<base href="https://example.com/">"#);
}

#[test]
fn data_image() {
    safe(r#"<img src="data:image/svg+xml;base64,PHN2Zz4=">"#);
    safe("![x](data:image/png;base64,AAAA)");
}

#[test]
fn math_with_xlink() {
    safe(r#"<math><mi xlink:href="javascript:alert(1)">x</mi></math>"#);
}

#[test]
fn markdown_javascript_link() {
    safe("[x](javascript:alert(1))");
    safe("[x](<javascript:alert(1)>)");
    safe("<javascript:alert(1)>");
}

#[test]
fn link_element_and_unknown_schemes() {
    safe(r#"<link rel="stylesheet" href="https://example.com/x.css">"#);
    safe("[x](vbscript:msgbox(1))");
    safe("![x](file:///etc/passwd)");
}

#[test]
fn ids_cannot_clobber_page_names() {
    let html = safe(r#"<a id="config" name="config">x</a><img name="body">"#);
    assert!(!html.contains(r#"id="config""#), "raw ids are not kept: {html}");
    assert!(!html.contains("name="), "name attributes are not kept: {html}");
}

#[test]
fn task_list_inputs_are_only_checkboxes() {
    let html = safe(r#"<input type="text" value="x"> <input type="checkbox" onclick="x()">"#);
    assert!(!html.contains(r#"type="text""#), "{html}");
}

/// Images load only the deck's own media, so a shared deck can't track who
/// studies it or load content from elsewhere.
#[test]
fn images_from_other_sites_are_dropped() {
    for text in ["![chart](https://tracker.example/p.png)", r#"<img src="https://tracker.example/p.png">"#] {
        let html = Renderer::new().render(text, false);
        assert!(!html.contains("src="), "{text}: {html}");
    }
    let html = Renderer::new().render("![chart](media/chart.png)", false);
    assert!(html.contains(r#"src="media/chart.png""#), "{html}");
}

/// Deck media is named relative to the deck. An address from the root
/// would be answered by the app itself, so it is dropped too, however a
/// browser would read its start (a backslash as a slash, spaces trimmed).
#[test]
fn images_from_the_app_root_are_dropped() {
    for text in [
        "![logo](/assets/logo.png)",
        r#"<img src="/assets/logo.png">"#,
        r#"<img src="\assets\logo.png">"#,
        r#"<img src=" /assets/logo.png">"#,
        "<img src=\"\n/assets/logo.png\">",
    ] {
        let html = Renderer::new().render(text, false);
        assert!(!html.contains("src="), "{text:?}: {html}");
    }
}
