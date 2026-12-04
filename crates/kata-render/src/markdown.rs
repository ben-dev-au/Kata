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

/// Goes straight before a cloze marker for the second parse. comrak ends an
/// autolink only at a tab, line break, space or `<`; a tab mid-line changes
/// nothing else, and a card with a tab already before a marker keeps the
/// first parse, so every tab before a marker after the second parse is a
/// break.
const BREAK: char = '\t';

/// Whether `text` holds a `BREAK` straight before a cloze marker.
fn has_break(text: &str) -> bool {
    text.match_indices(BREAK).any(|(i, _)| text[i + 1..].starts_with(cloze::SENTINELS))
}

/// Render with maths in Kata's one form and fenced code going through
/// Kata's highlighter, which holds the card's highlighting allowance.
pub(crate) fn to_html(text: &str, options: &Options<'_>, highlighter: &Highlighter) -> String {
    let arena = Arena::new();
    let mut root = comrak::parse_document(&arena, text, options);
    if let Some(broken) = break_crossed_markers(root, text) {
        root = comrak::parse_document(&arena, &broken, options);
        drop_breaks(root);
    }
    math::mark(root);
    link_www_after_markers(&arena, root, options);
    end_autolinks_at_markers(&arena, root);
    unlink_hints(root);
    clean_addresses(root);
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(highlighter);
    let mut html = String::with_capacity(text.len() * 2);
    // Writing to a String can't fail.
    let _ = comrak::format_html_with_plugins(root, options, &mut html, &plugins);
    html
}

/// An autolink runs on to the next space, through any cloze marker in its
/// way (`{{c1::**www.a.com**}}` links `www.a.com**` and loses the bold). The
/// text again, with a `BREAK` before each marker an autolink ran into, so a
/// second parse ends every address at its cloze, exactly as at a space.
/// `None` when no autolink crosses a marker, or a break can't be placed.
fn break_crossed_markers<'a>(root: &'a AstNode<'a>, text: &str) -> Option<String> {
    if has_break(text) {
        return None;
    }
    let starts = line_starts(text);
    let mut breaks = Vec::new();
    for link in root.descendants() {
        let Some((url, shown)) = autolink(link) else { continue };
        let Some((before, _, _)) = cloze::next_marker(&shown) else { continue };
        if before.is_empty() || !url.ends_with(shown.as_str()) {
            continue;
        }
        let at = link.data().sourcepos.start;
        let start = starts.get(at.line.checked_sub(1)?)? + at.column.checked_sub(1)?;
        // Place a break only where the source holds exactly this address.
        if !text.get(start..)?.starts_with(shown.as_str()) {
            return None;
        }
        breaks.push(start + before.len());
    }
    if breaks.is_empty() {
        return None;
    }
    breaks.sort_unstable();
    let mut broken = String::with_capacity(text.len() + breaks.len());
    let mut from = 0;
    for at in breaks {
        broken.push_str(&text[from..at]);
        broken.push(BREAK);
        from = at;
    }
    broken.push_str(&text[from..]);
    Some(broken)
}

/// The byte offset of each line's start, ending lines as comrak does: at
/// `\n`, `\r\n` or a lone `\r`.
fn line_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut starts = vec![0];
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' || (b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
            starts.push(i + 1);
        }
    }
    starts
}

/// The breaks did their work in the parse; take them out of the text.
fn drop_breaks<'a>(root: &'a AstNode<'a>) {
    for node in root.descendants() {
        if let NodeValue::Text(t) = &mut node.data_mut().value
            && has_break(t)
        {
            let mut kept = String::with_capacity(t.len());
            let mut chars = t.chars().peekable();
            while let Some(c) = chars.next() {
                if c != BREAK || !chars.peek().is_some_and(|n| cloze::SENTINELS.contains(n)) {
                    kept.push(c);
                }
            }
            *t = Cow::Owned(kept);
        }
    }
}

/// A link's address and the text it shows, when the text is one text node.
fn autolink<'a>(node: &'a AstNode<'a>) -> Option<(String, String)> {
    let NodeValue::Link(link) = &node.data().value else { return None };
    let child = node.first_child().filter(|c| c.next_sibling().is_none())?;
    let NodeValue::Text(shown) = &child.data().value else { return None };
    Some((link.url.clone(), shown.to_string()))
}

/// Whether a link is a bare address comrak linked: its address is its text,
/// or its text with `http://` or `mailto:` before it.
fn is_bare_address(url: &str, shown: &str) -> bool {
    url == shown || ["http://", "mailto:"].iter().any(|p| url.strip_prefix(p) == Some(shown))
}

/// A hint is plain text, so a bare address in one (`{{c1::a::see
/// www.b.org}}`) stays text instead of breaking the hint. The hint runs from
/// its marker to the next cloze marker, across line breaks, within a block.
fn unlink_hints<'a>(root: &'a AstNode<'a>) {
    let mut in_hint = false;
    let mut unlink = Vec::new();
    for node in root.descendants() {
        let value = &node.data().value;
        if value.block() {
            in_hint = false;
        } else if let NodeValue::Text(t) = value {
            let mut rest: &str = t;
            while let Some((_, marker, after)) = cloze::next_marker(rest) {
                in_hint = matches!(marker, cloze::Marker::Hint);
                rest = after;
            }
        } else if in_hint && autolink(node).is_some_and(|(url, shown)| is_bare_address(&url, &shown)) {
            unlink.push(node);
        }
    }
    for link in unlink {
        let Some((_, shown)) = autolink(link) else { continue };
        if let Some(child) = link.first_child() {
            child.detach();
        }
        link.data_mut().value = NodeValue::Text(Cow::Owned(shown));
    }
}

/// comrak links `www.` only after a space or one of `*_~([`, so a cloze
/// marker just before it (`{{c1::www.example.org}}`, `{{c1::x}}www.a.org`)
/// stops the link. Link an address at the start of an answer or straight
/// after a cloze anyway, by comrak's own rule applied to that address
/// alone, as if the marker were a space. A hint
/// (`{{c1::answer::www.hint.org}}`) stays a hint.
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

/// Each `www.` address straight after an opening or closing cloze marker in `text`:
/// its byte offset, the link comrak makes of it, and the length it shows.
fn www_answers(text: &str, options: &Options<'_>) -> Vec<(usize, NodeValue, usize)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((_, marker, after)) = cloze::next_marker(rest) {
        rest = after;
        if !matches!(marker, cloze::Marker::Open(_) | cloze::Marker::Close(_)) || !after.starts_with("www.") {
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
    let (url, shown) = autolink(link)?;
    // The link must be the bare address and show the source text exactly,
    // to split the text there.
    (is_bare_address(&url, &shown) && word.starts_with(shown.as_str())).then_some((value, shown.len()))
}

/// The fallback where `break_crossed_markers` couldn't place a break (a
/// field with a tab before a marker already): end each autolink at its first marker.
/// The marker and the rest move into text after the link, so the cloze
/// wraps the link whole, though punctuation before the marker stays linked.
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
