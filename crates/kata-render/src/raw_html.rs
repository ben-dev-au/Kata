// SPDX-License-Identifier: AGPL-3.0-or-later
//! A guard on raw HTML in a field. The sanitiser's HTML parser follows the
//! HTML standard, whose work grows with the square of two things a field
//! can ask for: the depth of nested tags, and formatting tags the parser
//! reopens in every block that follows them (`<b x=1>` .. `<b x=999>`, then
//! thousands of paragraphs). A field that asks for too much of either shows
//! its raw HTML as text.

use comrak::Arena;
use comrak::nodes::{AstNode, NodeValue};
use std::borrow::Cow;

/// The most raw start tags a field may hold: the nesting they allow costs
/// the parser at most about 25 million steps.
const MAX_TAGS: usize = 5_000;

/// The most formatting reopenings a field may ask for, counted as
/// formatting tags times the tags and blocks after them.
const MAX_REOPENED: usize = 1_000_000;

/// The elements the HTML parser reopens after a block closes them.
const FORMATTING: [&str; 14] =
    ["a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u"];

/// Turn every raw HTML node into text when the field asks too much of the
/// parser. Run before maths, whose own HTML is never counted.
pub(crate) fn escape_if_heavy<'a>(arena: &'a Arena<'a>, root: &'a AstNode<'a>) {
    let (mut tags, mut formatting, mut blocks) = (0usize, 0usize, 0usize);
    for node in root.descendants() {
        let value = &node.data().value;
        if value.block() {
            blocks += 1;
        }
        if let Some(html) = raw(value) {
            let (t, f) = count_tags(html);
            tags += t;
            formatting += f;
        }
    }
    if tags <= MAX_TAGS && formatting.saturating_mul(tags + blocks) <= MAX_REOPENED {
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

/// How many start tags `html` holds (a `<` then a letter, the only way a
/// tag starts), and how many of them are formatting tags.
fn count_tags(html: &str) -> (usize, usize) {
    let (mut tags, mut formatting) = (0, 0);
    for (at, _) in html.match_indices('<') {
        let rest = &html.as_bytes()[at + 1..];
        if !rest.first().is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        tags += 1;
        let len = rest.iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        let name = &rest[..len];
        if FORMATTING.iter().any(|f| f.as_bytes().eq_ignore_ascii_case(name)) {
            formatting += 1;
        }
    }
    (tags, formatting)
}
