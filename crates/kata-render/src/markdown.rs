// SPDX-License-Identifier: AGPL-3.0-or-later
//! Markdown to (unsanitised) HTML with comrak.

use comrak::options::Plugins;
use std::borrow::Cow;

use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options};

use crate::cloze;
use crate::highlight::Highlighter;
use crate::math;

/// GitHub-style Markdown. Every `CommonMark` emphasis style keeps its standard
/// meaning, so `underline` stays off (it would turn `__x__` into underline).
/// Raw HTML is passed through here and cleaned by the sanitiser afterwards.
pub(crate) fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    // Maths: `$..$`, `$$..$$`, `` $`..`$ `` and ```` ```math ```` blocks. comrak's
    // dollar rules are strict, so prices like `$5 and $10` stay text.
    options.extension.math_dollars = true;
    options.extension.math_code = true;
    options.render.r#unsafe = true;
    options
}

/// Render with maths in Kata's one form and fenced code going through
/// Kata's highlighter, which holds the card's highlighting allowance.
pub(crate) fn to_html(text: &str, options: &Options<'_>, highlighter: &Highlighter) -> String {
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, text, options);
    math::mark(root);
    link_www_after_markers(&arena, root, options);
    end_autolinks_at_markers(&arena, root);
    clean_addresses(root);
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(highlighter);
    let mut html = String::with_capacity(text.len() * 2);
    // Writing to a String can't fail.
    let _ = comrak::format_html_with_plugins(root, options, &mut html, &plugins);
    html
}

/// comrak links `www.` only after a space or one of `*_~([`, so a cloze
/// marker just before it (`{{c1::www.example.org}}`) stops the link. Link an
/// address at the start of an answer anyway, by comrak's own rule applied to
/// that address alone. A hint (`{{c1::answer::www.hint.org}}`) stays a hint.
fn link_www_after_markers<'a>(arena: &'a Arena<'a>, root: &'a AstNode<'a>, options: &Options<'_>) {
    let texts: Vec<_> = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::Text(_)))
        .filter(|n| !n.ancestors().any(|a| matches!(a.data().value, NodeValue::Link(_))))
        .collect();
    for node in texts {
        let text = match &node.data().value {
            NodeValue::Text(t) => t.to_string(),
            _ => continue,
        };
        let links = www_answers(&text, options);
        let Some(&(first, ..)) = links.first() else { continue };
        // Split the text in one pass: the node keeps what comes before the
        // first link; each link and the text after it follow in order.
        node.data_mut().value = NodeValue::Text(Cow::Owned(text[..first].to_owned()));
        let mut last = node;
        let mut from = first;
        for (at, value, len) in links {
            if at > from {
                let between =
                    arena.alloc(AstNode::from(NodeValue::Text(Cow::Owned(text[from..at].to_owned()))));
                last.insert_after(between);
                last = between;
            }
            let link = arena.alloc(AstNode::from(value));
            link.append(
                arena.alloc(AstNode::from(NodeValue::Text(Cow::Owned(text[at..at + len].to_owned())))),
            );
            last.insert_after(link);
            last = link;
            from = at + len;
        }
        if from < text.len() {
            last.insert_after(
                arena.alloc(AstNode::from(NodeValue::Text(Cow::Owned(text[from..].to_owned())))),
            );
        }
    }
}

/// Each `www.` address straight after an opening cloze marker in `text`:
/// its byte offset, the link comrak makes of it, and the length it shows.
fn www_answers(text: &str, options: &Options<'_>) -> Vec<(usize, NodeValue, usize)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((_, marker, after)) = cloze::next_marker(rest) {
        rest = after;
        if !matches!(marker, cloze::Marker::Open(_)) || !after.starts_with("www.") {
            continue;
        }
        // An autolink ends at a space or `<`, and here at the next marker
        // too, so parse only that far: each address is parsed alone and a
        // field full of them stays linear.
        let end = after
            .find(|c: char| c.is_whitespace() || c == '<' || cloze::SENTINELS.contains(&c))
            .unwrap_or(after.len());
        if let Some((value, shown)) = www_link(&after[..end], options) {
            found.push((text.len() - after.len(), value, shown));
        }
    }
    found
}

/// The link comrak makes of `word` when the whole parse is one link at its
/// start showing the word's own text, and the length of that text.
fn www_link(word: &str, options: &Options<'_>) -> Option<(NodeValue, usize)> {
    let arena = Arena::new();
    let doc = comrak::parse_document(&arena, word, options);
    let link = doc.first_child()?.first_child()?;
    let value = link.data().value.clone();
    if !matches!(value, NodeValue::Link(_)) {
        return None;
    }
    let NodeValue::Text(shown) = &link.first_child()?.data().value else { return None };
    // The link must show the source text exactly, to split the text there.
    word.starts_with(shown.as_ref()).then(|| (value, shown.len()))
}

/// An autolink runs on to the next space, so it takes in the cloze markers
/// after the address (`{{c1::https://x.example}}`) and the link would close
/// after the cloze. End each autolink at its first marker instead: the marker
/// and the rest move into text after the link, so the cloze wraps the link
/// whole and a hint after the address still counts.
fn end_autolinks_at_markers<'a>(arena: &'a Arena<'a>, root: &'a AstNode<'a>) {
    let links: Vec<_> = root.descendants().filter(|n| matches!(n.data().value, NodeValue::Link(_))).collect();
    for link in links {
        // An autolink holds exactly one text node, which its address ends with.
        let Some(child) = link.first_child().filter(|c| c.next_sibling().is_none()) else { continue };
        let text = match &child.data().value {
            NodeValue::Text(t) => t.to_string(),
            _ => continue,
        };
        let Some((before, _, _)) = cloze::next_marker(&text) else { continue };
        let tail = &text[before.len()..];
        {
            let mut data = link.data_mut();
            let NodeValue::Link(l) = &mut data.value else { continue };
            if before.is_empty() || !l.url.ends_with(text.as_str()) {
                continue;
            }
            let keep = l.url.len() - tail.len();
            l.url.truncate(keep);
        }
        child.data_mut().value = NodeValue::Text(Cow::Owned(before.to_owned()));
        link.insert_after(arena.alloc(AstNode::from(NodeValue::Text(Cow::Owned(tail.to_owned())))));
    }
}

/// A cloze can't be hidden inside a link or image address or title, so its
/// markers leave them before they are written (and percent-encoded).
fn clean_addresses<'a>(root: &'a AstNode<'a>) {
    for node in root.descendants() {
        if let NodeValue::Link(link) | NodeValue::Image(link) = &mut node.data_mut().value {
            if let Cow::Owned(url) = cloze::strip(&link.url) {
                link.url = url;
            }
            if let Cow::Owned(title) = cloze::strip(&link.title) {
                link.title = title;
            }
        }
    }
}
