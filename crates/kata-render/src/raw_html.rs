// SPDX-License-Identifier: AGPL-3.0-or-later
//! A guard on raw HTML in a field. The sanitiser's HTML parser follows the
//! HTML standard, under which each tag and block makes it walk the elements
//! still open, and formatting tags left open are reopened in every block
//! that follows (`<b x=1>` .. `<b x=999>`, then thousands of paragraphs,
//! grows the output by the square). A field whose raw HTML nests deep or
//! leaves much formatting open, before many tags or blocks, shows its raw
//! HTML as text. Ordinary HTML, however long, closes what it opens.
//!
//! The count follows start and end tags by name, not the standard's every
//! rule, so it is a guard against accidents and plain abuse, not a proof.

use std::collections::HashMap;

use comrak::Arena;
use comrak::nodes::{AstNode, NodeValue};
use std::borrow::Cow;

/// The most steps walking open elements a field may ask for: the deepest
/// nesting times the tags and blocks (about 0.15 s at most).
const MAX_WALKED: usize = 50_000_000;

/// The most formatting reopenings a field may ask for: the most formatting
/// left open at once times the tags and blocks.
const MAX_REOPENED: usize = 250_000;

/// The elements the HTML parser reopens after a block closes them.
const FORMATTING: [&str; 14] =
    ["a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u"];

/// Elements that never hold anything, so never stay open.
const VOID: [&str; 16] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "keygen", "link", "meta", "param", "source",
    "track", "wbr", "basefont",
];

/// Elements whose start closes one of the same name still open, as the
/// parser does for paragraphs, list items and table cells left open.
const SIBLINGS: [&str; 8] = ["dd", "dt", "li", "option", "p", "td", "th", "tr"];

/// How much a field's raw HTML asks of the parser.
#[derive(Default)]
struct Load {
    /// Tags, plus the field's blocks.
    events: usize,
    open: HashMap<String, usize>,
    depth: usize,
    formatting: usize,
    max_depth: usize,
    max_formatting: usize,
}

impl Load {
    fn is_heavy(&self) -> bool {
        self.max_depth.saturating_mul(self.events) > MAX_WALKED
            || self.max_formatting.saturating_mul(self.events) > MAX_REOPENED
    }

    /// Follow the tags in `html`, in order.
    fn read(&mut self, html: &str) {
        let bytes = html.as_bytes();
        for (at, _) in html.match_indices('<') {
            let rest = &bytes[at + 1..];
            let (end, rest) = match rest.split_first() {
                Some((b'/', rest)) => (true, rest),
                _ => (false, rest),
            };
            if !rest.first().is_some_and(u8::is_ascii_alphabetic) {
                continue;
            }
            self.events += 1;
            let len = rest.iter().take_while(|b| b.is_ascii_alphanumeric()).count();
            let name = String::from_utf8_lossy(&rest[..len]).to_ascii_lowercase();
            if VOID.contains(&name.as_str()) {
                continue;
            }
            let formatting = usize::from(FORMATTING.contains(&name.as_str()));
            if end {
                if let Some(count) = self.open.get_mut(&name).filter(|c| **c > 0) {
                    *count -= 1;
                    self.depth -= 1;
                    self.formatting -= formatting;
                }
            } else {
                let sibling = SIBLINGS.contains(&name.as_str());
                let count = self.open.entry(name).or_default();
                if *count > 0 && sibling {
                    continue;
                }
                *count += 1;
                self.depth += 1;
                self.formatting += formatting;
                self.max_depth = self.max_depth.max(self.depth);
                self.max_formatting = self.max_formatting.max(self.formatting);
            }
        }
    }
}

/// Turn every raw HTML node into text when the field asks too much of the
/// parser. Run before maths, whose own HTML is never counted.
pub(crate) fn escape_if_heavy<'a>(arena: &'a Arena<'a>, root: &'a AstNode<'a>) {
    let mut load = Load::default();
    for node in root.descendants() {
        let value = &node.data().value;
        if value.block() {
            load.events += 1;
        }
        if let Some(html) = raw(value) {
            load.read(html);
        }
    }
    if !load.is_heavy() {
        return;
    }
    let raw_nodes: Vec<_> = root.descendants().filter(|n| raw(&n.data().value).is_some()).collect();
    for node in raw_nodes {
        let value = std::mem::replace(&mut node.data_mut().value, NodeValue::Paragraph);
        match value {
            NodeValue::HtmlInline(html) => node.data_mut().value = NodeValue::Text(Cow::Owned(html)),
            NodeValue::HtmlBlock(block) => {
                let text = block.literal.trim_end_matches('\n').to_owned();
                node.append(arena.alloc(AstNode::from(NodeValue::Text(Cow::Owned(text)))));
            }
            other => node.data_mut().value = other,
        }
    }
}

/// The HTML a raw node holds.
fn raw(value: &NodeValue) -> Option<&str> {
    match value {
        NodeValue::HtmlInline(html) => Some(html),
        NodeValue::HtmlBlock(block) => Some(&block.literal),
        _ => None,
    }
}
