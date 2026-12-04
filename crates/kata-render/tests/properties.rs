// SPDX-License-Identifier: AGPL-3.0-or-later
//! Random mixes of Markdown, HTML, clozes and maths never panic and never
//! produce unsafe HTML.

mod common;
use common::assert_safe;
use kata_render::Renderer;
use proptest::prelude::*;

const FRAGMENTS: &[&str] = &[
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
    "\u{E000}",
    "\u{E001}",
    "\u{E002}",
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
        assert!(!html.contains(['\u{E000}', '\u{E001}', '\u{E002}']) || !clozes, "sentinel left in {html:?}");
    }
}
