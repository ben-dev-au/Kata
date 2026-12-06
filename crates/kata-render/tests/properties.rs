// SPDX-License-Identifier: AGPL-3.0-or-later
//! Random mixes of Markdown, HTML, clozes and maths never panic and never
//! produce unsafe HTML.

mod common;
use common::assert_safe;
use kata_render::Renderer;
use proptest::prelude::*;

const FRAGMENTS: &[&str] = &[
    // A scheme split around a cloze, inside an attribute.
    "<a href=\"java",
    "script:x\">",
    "<img src=\"ht",
    "tp://x/p.png\">",
    "<img src=\"/",
    "/x/p.png\">",
    "# ",
    "\n",
    "\n\n",
    "> ",
    "- ",
    "1. ",
    "* ",
    "_",
    "__",
    "**",
    "`",
    "```",
    "```rust\n",
    "~~~",
    "|",
    "---",
    "[",
    "](",
    ")",
    "![",
    "<",
    ">",
    "</",
    "<script>",
    "<img src=x onerror=a()>",
    "<a href=\"javascript:x\">",
    "<svg onload=x>",
    "<style>",
    "<iframe>",
    "<p style=\"x\">",
    "javascript:",
    "&#106;",
    "{{c1::",
    "{{c2::",
    "::",
    "}}",
    "}}}",
    "$",
    "$$",
    "\\(",
    "\\)",
    "\u{1D000}",
    "\u{1D001}",
    "\u{1D002}",
    "\u{1D000}1\u{1D000}",
    "\u{1D002}1\u{1D002}",
    "&#x1D000;",
    "&#118785",
    "&#x1d002;",
    "\"",
    " title=\"",
    "[a](https://x.com \"",
    "<img alt=\"",
    "\">",
    "_",
    "__",
    "https://x.com/",
    "\0",
    "[^1]",
    "[^1]: ",
    "<http://x>",
    "<kbd>",
    "</kbd>",
    "- [ ] ",
    "- [x] ",
    "    ",
];

/// Addresses the sanitiser refuses, all ASCII so any byte is a cut point.
const UNSAFE_ADDRESSES: &[&str] = &[
    "javascript:alert(1)",
    "vbscript:x",
    "data:image/png;base64,AAAA",
    "http://tracker.example/p.png",
    "//tracker.example/p.png",
];

fn card_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => proptest::sample::select(FRAGMENTS).prop_map(str::to_owned),
        1 => "\\PC{0,6}",
    ];
    proptest::collection::vec(piece, 0..40).prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn render_never_panics_and_stays_safe(text in card_text(), clozes in any::<bool>()) {
        let html = Renderer::new().render(&text, clozes);
        assert_safe(&html);
        common::assert_balanced(&html);
        assert!(!html.contains(common::SENTINELS) || !clozes, "sentinel left in {html:?}");
    }

    /// A cloze anywhere inside an address never rebuilds a scheme or host
    /// the sanitiser would refuse.
    #[test]
    fn a_cloze_never_rebuilds_an_address(
        url in proptest::sample::select(UNSAFE_ADDRESSES),
        at in any::<proptest::sample::Index>(),
        answer in "\\PC{0,3}",
        image in any::<bool>(),
    ) {
        let cut = at.index(url.len() + 1);
        let value = format!("{}{{{{c1::{answer}}}}}{}", &url[..cut], &url[cut..]);
        let text = if image { format!(r#"<img src="{value}">"#) } else { format!(r#"<a href="{value}">x</a>"#) };
        assert_safe(&Renderer::new().render(&text, true));
    }

    /// Every cloze the text asks either renders as a span or is reported as
    /// one that can't be hidden, and no span appears for a cloze not asked.
    #[test]
    fn rendered_clozes_account_for_every_prompt(text in card_text()) {
        let rendered = Renderer::new().render_field(&text, true);
        let asked: std::collections::BTreeSet<u16> = kata_render::cloze_numbers(&text).into_iter().map(std::num::NonZero::get).collect();
        let shown: std::collections::BTreeSet<u16> = common::tokens(&rendered.html)
            .into_iter()
            .filter_map(|t| match t {
                common::Tok::Start { attrs, .. } => attrs.into_iter().find(|(k, _)| k == "data-cloze").and_then(|(_, v)| v.parse().ok()),
                _ => None,
            })
            .collect();
        let reported: std::collections::BTreeSet<u16> = rendered.unhideable.iter().map(|n| n.get()).collect();
        prop_assert!(shown.is_subset(&asked), "span for a cloze not asked: {shown:?} vs {asked:?}");
        prop_assert!(asked.is_subset(&shown.union(&reported).copied().collect()), "unaccounted: {asked:?} {shown:?} {reported:?}");
    }
}
