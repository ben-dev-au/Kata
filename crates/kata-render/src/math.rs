// SPDX-License-Identifier: AGPL-3.0-or-later
//! Maths stays TeX: the frontend typesets it with `KaTeX` when the card is
//! shown (the `katex` crate doesn't build for the web).
//!
//! comrak finds maths four ways (`$..$`, `$$..$$`, `` $`..`$ `` and a
//! ```` ```math ```` block) and writes each differently. This rewrites them
//! all to one form before HTML is written:
//! `<span class="kata-math" data-math-style="inline|display">TeX</span>`, or
//! a `div` for a display block. The TeX is escaped text.

use comrak::nodes::{AstNode, NodeHtmlBlock, NodeValue};

use crate::html::escape_into;

/// The class marking an element whose text is TeX.
pub(crate) const CLASS: &str = "kata-math";

/// Replaces every maths node under `root` with Kata's maths element.
pub(crate) fn mark<'a>(root: &'a AstNode<'a>) {
    for node in root.descendants() {
        let mut data = node.data_mut();
        let replacement = match &data.value {
            NodeValue::Math(math) => {
                let style = if math.display_math { "display" } else { "inline" };
                NodeValue::HtmlInline(element("span", style, &math.literal))
            }
            NodeValue::CodeBlock(code) if is_maths(&code.info) => block(&code.literal),
            NodeValue::MathBlock(math) => block(&math.literal),
            _ => continue,
        };
        data.value = replacement;
    }
}

fn block(tex: &str) -> NodeValue {
    let mut html = element("div", "display", tex.strip_suffix('\n').unwrap_or(tex));
    html.push('\n');
    NodeValue::HtmlBlock(NodeHtmlBlock::new(html))
}

fn element(tag: &str, style: &str, tex: &str) -> String {
    let mut html = format!(r#"<{tag} class="{CLASS}" data-math-style="{style}">"#);
    // Writing to a String can't fail.
    let _ = escape_into(&mut html, tex);
    html.push_str("</");
    html.push_str(tag);
    html.push('>');
    html
}

/// Whether a block of code with this info string is maths.
pub fn is_maths(info: &str) -> bool {
    info.split_whitespace().next() == Some("math")
}
