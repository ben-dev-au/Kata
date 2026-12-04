// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bare web and email addresses become links after parsing, one word at a
//! time.
//!
//! comrak's own autolinking runs on to the next space, straight through
//! cloze markers: `{{c1::**www.a.com**}}` would link `www.a.com**` and lose
//! the bold. So the main parse leaves autolinks off, and this pass links
//! each word of the parsed text by comrak's own rule, splitting words at
//! spaces, `<` and cloze markers. A link then never crosses a marker, and
//! formatting around an address works as it does outside a cloze.

use std::borrow::Cow;

use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options};

use crate::cloze::{CLOSE, HINT, OPEN, SENTINELS};

/// What a word must hold for comrak to link it.
const TRIGGERS: [&str; 5] = ["www.", "://", "@", "mailto:", "xmpp:"];

/// Link the addresses in every text outside links and images. A hint's text
/// (from a hint marker to the next marker) is left alone: a hint is plain
/// text.
pub(crate) fn link_addresses<'a>(arena: &'a Arena<'a>, root: &'a AstNode<'a>) {
    let mut options = Options::default();
    options.extension.autolink = true;
    let texts: Vec<_> = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::Text(_)))
        .filter(|n| {
            !n.ancestors().any(|a| matches!(a.data().value, NodeValue::Link(_) | NodeValue::Image(_)))
        })
        .collect();
    for node in texts {
        let text = match &node.data().value {
            NodeValue::Text(t) => t.to_string(),
            _ => continue,
        };
        let links = links_in(&text, &options);
        let Some(&(first, ..)) = links.first() else { continue };
        // Split the text in one pass: the node keeps what comes before the
        // first link; each link and the text after it follow in order.
        node.data_mut().value = NodeValue::Text(Cow::Owned(text[..first].to_owned()));
        let mut last = node;
        let mut from = first;
        let text_node = |s: &str| arena.alloc(AstNode::from(NodeValue::Text(Cow::Owned(s.to_owned()))));
        for (at, value, len) in links {
            if at > from {
                let between = text_node(&text[from..at]);
                last.insert_after(between);
                last = between;
            }
            let link = arena.alloc(AstNode::from(value));
            link.append(text_node(&text[at..at + len]));
            last.insert_after(link);
            last = link;
            from = at + len;
        }
        if from < text.len() {
            last.insert_after(text_node(&text[from..]));
        }
    }
}

/// Each link in `text`: its byte offset, the link, and the length it shows.
/// Linear: each word is parsed alone, and only if it could hold a link.
fn links_in(text: &str, options: &Options<'_>) -> Vec<(usize, NodeValue, usize)> {
    let mut found = Vec::new();
    let mut in_hint = false;
    let mut start: Option<usize> = None;
    let mut word_end = |start: &mut Option<usize>, end: usize, in_hint: bool| {
        if let Some(s) = start.take() {
            let word = &text[s..end];
            if !in_hint && TRIGGERS.iter().any(|t| word.contains(t)) {
                found.extend(links_in_word(word, options).into_iter().map(|(at, v, len)| (s + at, v, len)));
            }
        }
    };
    for (i, c) in text.char_indices() {
        if c.is_whitespace() || c == '<' || SENTINELS.contains(&c) {
            word_end(&mut start, i, in_hint);
            match c {
                HINT => in_hint = true,
                OPEN | CLOSE => in_hint = false,
                _ => {}
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    word_end(&mut start, text.len(), in_hint);
    found
}

/// The links comrak makes of `word` parsed alone, each with its offset in
/// the word and the length it shows. Only autolinks count: each shows a
/// single text, found in the word after the previous one. Anything else the
/// word parses to (emphasis from a stray `*`) stays the literal text it was.
fn links_in_word(word: &str, options: &Options<'_>) -> Vec<(usize, NodeValue, usize)> {
    let arena = Arena::new();
    let doc = comrak::parse_document(&arena, word, options);
    let mut found = Vec::new();
    let mut from = 0;
    for node in doc.descendants() {
        let value = node.data().value.clone();
        if !matches!(value, NodeValue::Link(_)) {
            continue;
        }
        let Some(child) = node.first_child().filter(|c| c.next_sibling().is_none()) else { continue };
        let NodeValue::Text(shown) = &child.data().value else { continue };
        let Some(at) = word[from..].find(shown.as_ref()).map(|at| from + at) else { continue };
        from = at + shown.len();
        found.push((at, value, shown.len()));
    }
    found
}
