// SPDX-License-Identifier: AGPL-3.0-or-later
//! Markdown to (unsanitised) HTML with comrak.

use comrak::options::Plugins;
use std::borrow::Cow;
use std::collections::HashSet;

use comrak::arena_tree::NodeEdge;
use comrak::nodes::{AstNode, LineColumn, NodeValue};
use comrak::{Arena, Options};

use crate::cloze;
use crate::highlight::Highlighter;
use crate::html::escape_into;
use crate::math;

/// What raw HTML in a field becomes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Raw {
    /// HTML, for the sanitiser to clean.
    Html,
    /// Text, showing the HTML as written.
    Text,
}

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

/// How many times a field is parsed again to end addresses at clozes. Each
/// parse ends the addresses the one before ran through a cloze; an address
/// hidden inside another's text shows up only once that one is ended.
const MAX_REPARSES: usize = 3;

/// How deep block quotes nest. comrak caps lists but not quotes, and the
/// sanitiser's HTML parser slows with the square of the depth.
const MAX_QUOTE_DEPTH: usize = 100;

/// A field's Markdown as HTML.
pub(crate) struct Written {
    pub html: String,
    /// Whether the field holds raw HTML that is written as HTML, so that
    /// `Raw::Text` would render it differently.
    pub has_raw_html: bool,
}

/// Render with maths in Kata's one form and fenced code going through
/// Kata's highlighter, which holds the card's highlighting allowance.
pub(crate) fn to_html(text: &str, options: &Options<'_>, raw: Raw, highlighter: &Highlighter) -> Written {
    // Each parse that only places breaks gets its own arena, dropped once
    // the breaks are known, so a field's trees never pile up.
    let broken = {
        let arena = Arena::new();
        let root = comrak::parse_document(&arena, text, options);
        match break_crossed_markers(root, text) {
            Some(broken) => broken,
            None => return finish(&arena, root, text, false, options, raw, highlighter),
        }
    };
    let broken = break_further(broken, options);
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, &broken, options);
    finish(&arena, root, &broken, true, options, raw, highlighter)
}

/// Parse `broken` again up to `MAX_REPARSES` times in all, placing the
/// breaks each parse shows are still needed.
fn break_further(mut broken: String, options: &Options<'_>) -> String {
    for _ in 1..MAX_REPARSES {
        let arena = Arena::new();
        let root = comrak::parse_document(&arena, &broken, options);
        match break_crossed_markers(root, &broken) {
            Some(more) => broken = more,
            None => break,
        }
    }
    broken
}

/// Turn the parsed `source` into HTML; `broken` when it holds breaks.
fn finish<'a>(
    arena: &'a Arena<'a>,
    root: &'a AstNode<'a>,
    source: &str,
    broken: bool,
    options: &Options<'_>,
    raw: Raw,
    highlighter: &Highlighter,
) -> Written {
    if broken {
        drop_breaks(root);
    }
    flatten_deep_quotes(root);
    // The field's own HTML, before maths adds Kata's.
    let written: Vec<_> = root
        .descendants()
        .filter(|n| matches!(n.data().value, NodeValue::HtmlInline(_) | NodeValue::HtmlBlock(_)))
        .collect();
    math::mark(root);
    link_www_after_markers(arena, root, options, source);
    end_autolinks_at_markers(arena, root);
    let own: HashSet<*const AstNode<'_>> = written.iter().map(|node| std::ptr::from_ref(*node)).collect();
    flatten_hints(root, &own);
    clean_addresses(root);
    let has_raw_html = shows_raw_html(root, &own);
    if raw == Raw::Text {
        for node in written {
            show_as_text(node);
        }
    }
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(highlighter);
    let mut html = String::with_capacity(source.len() * 2);
    // Writing to a String can't fail.
    let _ = comrak::format_html_with_plugins(root, options, &mut html, &plugins);
    // A break that landed outside text (in an image's alt text, say) goes too.
    if broken && html.contains(cloze::BREAK_MARK) {
        html = html.replace(cloze::BREAK_MARK, "");
    }
    Written { html, has_raw_html }
}

/// Write a raw HTML node's markup out as text. Inline, it becomes text,
/// which is escaped once wherever it lands (an image's alt text too); a
/// block, which can't be text, is escaped in place.
fn show_as_text(node: &AstNode<'_>) {
    let mut data = node.data_mut();
    match &mut data.value {
        NodeValue::HtmlInline(html) => {
            let literal = std::mem::take(html);
            data.value = NodeValue::Text(Cow::Owned(literal));
        }
        NodeValue::HtmlBlock(block) => {
            let mut escaped = String::with_capacity(block.literal.len() + block.literal.len() / 4);
            // Writing to a String can't fail.
            let _ = escape_into(&mut escaped, &block.literal);
            block.literal = escaped;
        }
        _ => {}
    }
}

/// An autolink runs on to the next space, through any cloze marker in its
/// way (`{{c1::**www.a.com**}}` links `www.a.com**` and loses the bold). The
/// text again, with a `BREAK` before each marker an autolink ran into, so the
/// next parse ends every address at its cloze, exactly as at a space (the
/// break starts with a tab). `None` when no break can be placed.
fn break_crossed_markers<'a>(root: &'a AstNode<'a>, text: &str) -> Option<String> {
    let starts = line_starts(text);
    let mut breaks = Vec::new();
    for link in root.descendants() {
        let Some((url, shown)) = autolink(link) else { continue };
        let Some((before, _, _)) = cloze::next_marker(&shown) else { continue };
        if before.is_empty() || !url.ends_with(shown.as_str()) {
            continue;
        }
        let Some(start) = offset(link.data().sourcepos.start, &starts) else { continue };
        // Place a break only where the source holds the address up to the
        // marker exactly; any other link keeps the fallback repair.
        if text.get(start..).is_some_and(|rest| rest.starts_with(before)) {
            breaks.push(start + before.len());
        }
    }
    if breaks.is_empty() {
        return None;
    }
    breaks.sort_unstable();
    let mut broken = String::with_capacity(text.len() + breaks.len() * cloze::BREAK.len());
    let mut from = 0;
    for at in breaks {
        broken.push_str(&text[from..at]);
        broken.push_str(cloze::BREAK);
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

/// Find the byte offset of a position comrak gives.
fn offset(at: LineColumn, starts: &[usize]) -> Option<usize> {
    let line = starts.get(at.line.checked_sub(1)?)?;
    Some(line + at.column.checked_sub(1)?)
}

/// Find the source a node was parsed from, if its position fits the source.
fn source_of<'s>(node: &AstNode<'_>, source: &'s str, starts: &[usize]) -> Option<&'s str> {
    let at = node.data().sourcepos;
    let start = offset(at.start, starts)?;
    // The end position is the node's last byte; run on to a whole character.
    let mut end = offset(at.end, starts)?.checked_add(1)?.min(source.len());
    while !source.is_char_boundary(end) {
        end += 1;
    }
    source.get(start..end)
}

/// The breaks did their work in the parse; take them out of the text. A
/// card's own tabs stay: only a break carries the mark.
fn drop_breaks<'a>(root: &'a AstNode<'a>) {
    for node in root.descendants() {
        if let NodeValue::Text(t) = &mut node.data_mut().value
            && t.contains(cloze::BREAK_MARK)
        {
            *t = Cow::Owned(t.replace(cloze::BREAK, "").replace(cloze::BREAK_MARK, ""));
        }
    }
}

/// Join quotes nested deeper than `MAX_QUOTE_DEPTH` into the deepest one kept.
fn flatten_deep_quotes<'a>(root: &'a AstNode<'a>) {
    let mut depth = 0;
    let mut kept = Vec::new();
    let mut flatten = Vec::new();
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(node) if matches!(node.data().value, NodeValue::BlockQuote) => {
                let keep = depth < MAX_QUOTE_DEPTH;
                if keep {
                    depth += 1;
                } else {
                    flatten.push(node);
                }
                kept.push(keep);
            }
            NodeEdge::End(node)
                if matches!(node.data().value, NodeValue::BlockQuote) && kept.pop() == Some(true) =>
            {
                depth -= 1;
            }
            _ => {}
        }
    }
    for quote in flatten {
        while let Some(child) = quote.first_child() {
            quote.insert_before(child);
        }
        quote.detach();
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

/// A hint is plain text, so formatting, code and links in one become their
/// text (`{{c1::a::*hint*}}`, `{{c1::a::see www.b.org}}`), and raw HTML in
/// one is dropped, keeping its text (`{{c1::a::<b>hint</b>}}`) but not what
/// a script or style holds, instead of breaking the hint. The hint runs from
/// its marker to the next cloze marker, across soft line breaks, within a
/// block. Nothing changes in a hint the finishing pass won't take: one whose
/// cloze opened where it doesn't show, one inside the card's own `<code>` or
/// `<pre>`, or one whose end lies in formatting holding a marker or past
/// anything else that writes a tag (Kata's maths too), so it keeps its `::`.
/// `own` is the card's own raw HTML: Kata's markup is never dropped.
fn flatten_hints<'a>(root: &'a AstNode<'a>, own: &HashSet<*const AstNode<'a>>) {
    let mut walk = HintWalk { marked: holding_markers(root, own), own: Some(own), ..HintWalk::default() };
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(node) => walk.enter(node),
            NodeEdge::End(node) => walk.leave(node),
        }
    }
    walk.apply();
}

/// One walk of a field for `flatten_hints`: where it is, the hint it is in,
/// and the changes hints that stood call for.
#[derive(Default)]
struct HintWalk<'a, 'o> {
    marked: HashSet<*const AstNode<'a>>,
    own: Option<&'o HashSet<*const AstNode<'a>>>,
    hint: Hint<'a>,
    flatten: Vec<&'a AstNode<'a>>,
    drop: Vec<&'a AstNode<'a>>,
    /// The formatting being flattened, until the walk leaves it. One walk,
    /// so linear however deep formatting nests.
    open: Option<&'a AstNode<'a>>,
    /// Inside how many images.
    in_image: usize,
    /// Inside how many of the card's own `<code>` or `<pre>` in this block.
    literal: usize,
    /// Whether the last cloze marker seen opened a cloze in text that shows.
    opened: bool,
}

impl<'a> HintWalk<'a, '_> {
    fn leave(&mut self, node: &'a AstNode<'a>) {
        if matches!(node.data().value, NodeValue::Image(_)) {
            self.in_image = self.in_image.saturating_sub(1);
        }
        if self.open.is_some_and(|o| o.same_node(node)) {
            self.open = None;
        }
    }

    fn enter(&mut self, node: &'a AstNode<'a>) {
        let value = &node.data().value;
        if value.block() {
            self.hint = Hint::default();
            (self.literal, self.opened) = (0, false);
            return;
        }
        if matches!(value, NodeValue::Image(_)) {
            self.in_image += 1;
        }
        let is_own = self.own.is_some_and(|own| own.contains(&std::ptr::from_ref(node)));
        let tag = match value {
            NodeValue::HtmlInline(html) if is_own => tag_name(html),
            _ => None,
        };
        if let Some((closes, name)) = tag
            && ["code", "pre"].iter().any(|t| name.eq_ignore_ascii_case(t))
        {
            self.literal = if closes { self.literal.saturating_sub(1) } else { self.literal + 1 };
        }
        if self.open.is_some() {
            return;
        }
        let in_hint_text = self.hint.parent.is_some_and(|p| node.parent().is_some_and(|n| n.same_node(p)));
        if self.hint.parent.is_some() && !self.take_into_hint(node, in_hint_text, is_own, tag) {
            return;
        }
        if let Some(text) = inline_text(value) {
            let shows = matches!(value, NodeValue::Text(_)) && self.in_image == 0;
            self.markers(node, text, shows, in_hint_text);
        }
    }

    /// Note what `node`, met in a hint, would change if the hint stands.
    /// `false` when nothing in it needs reading for markers.
    fn take_into_hint(
        &mut self,
        node: &'a AstNode<'a>,
        in_hint_text: bool,
        is_own: bool,
        tag: Option<(bool, &str)>,
    ) -> bool {
        let value = &node.data().value;
        let hint = &mut self.hint;
        let holds_marker = inline_text(value).is_some_and(|t| cloze::next_marker(t).is_some());
        match value {
            _ if hint.hidden.is_some() && in_hint_text => {
                // What a script or style holds goes with it.
                hint.pending.push((node, Change::Drop));
                if tag.is_some_and(|(closes, name)| {
                    closes && hint.hidden.is_some_and(|h| h.eq_ignore_ascii_case(name))
                }) {
                    hint.hidden = None;
                }
                hint.stands &= !holds_marker;
                holds_marker
            }
            v if in_hint_text && is_formatting(v) && !self.marked.contains(&std::ptr::from_ref(node)) => {
                hint.pending.push((node, Change::Flatten));
                self.open = Some(node);
                false
            }
            NodeValue::HtmlInline(_) if in_hint_text && is_own && !holds_marker => {
                hint.pending.push((node, Change::Drop));
                if let Some((false, name)) = tag {
                    hint.hidden = HIDDEN.iter().copied().find(|h| name.eq_ignore_ascii_case(h));
                }
                false
            }
            NodeValue::Text(_) | NodeValue::SoftBreak if in_hint_text => true,
            // Anything else writes a tag, or holds a marker in one.
            _ => {
                hint.stands = false;
                true
            }
        }
    }

    /// Follow the cloze markers in `text`, in `node`: a hint ends at each,
    /// its changes kept only if it closes in its own text, and one begins
    /// at a hint marker the finishing pass will take.
    fn markers(&mut self, node: &'a AstNode<'a>, text: &str, shows: bool, in_hint_text: bool) {
        let mut rest = text;
        while let Some((_, marker, after)) = cloze::next_marker(rest) {
            rest = after;
            let hint = std::mem::take(&mut self.hint);
            if hint.parent.is_some()
                && hint.stands
                && hint.hidden.is_none()
                && shows
                && in_hint_text
                && matches!(marker, cloze::Marker::Close(_))
            {
                for (n, change) in hint.pending {
                    match change {
                        Change::Flatten => self.flatten.push(n),
                        Change::Drop => self.drop.push(n),
                    }
                }
            }
            match marker {
                cloze::Marker::Open(_) => self.opened = shows,
                // Only a cloze opened where it shows, in prose, has a hint
                // the finishing pass takes.
                cloze::Marker::Hint if self.opened && shows && self.literal == 0 => {
                    self.hint.parent = node.parent();
                }
                _ => self.opened = false,
            }
        }
    }

    /// Make the changes: flattened formatting becomes its text, and dropped
    /// HTML leaves the tree.
    fn apply(self) {
        for node in self.flatten {
            let text: String =
                node.descendants().filter_map(|n| plain_text(&n.data().value).map(str::to_owned)).collect();
            while let Some(child) = node.first_child() {
                child.detach();
            }
            node.data_mut().value = NodeValue::Text(Cow::Owned(text));
        }
        for node in self.drop {
            node.detach();
        }
    }
}

/// A hint being walked: the node its text sits in, whether it can still
/// stand, and what changes once it proves to.
struct Hint<'a> {
    parent: Option<&'a AstNode<'a>>,
    stands: bool,
    /// The script or style the walk is inside, whose content goes too.
    hidden: Option<&'static str>,
    pending: Vec<(&'a AstNode<'a>, Change)>,
}

impl Default for Hint<'_> {
    fn default() -> Self {
        Self { parent: None, stands: true, hidden: None, pending: Vec::new() }
    }
}

/// Elements whose content is no text of the card's: dropped with their tags.
const HIDDEN: [&str; 4] = ["script", "style", "textarea", "title"];

/// The element an inline HTML tag opens or closes, and whether it closes.
fn tag_name(html: &str) -> Option<(bool, &str)> {
    let rest = html.strip_prefix('<')?;
    let (closes, rest) = rest.strip_prefix('/').map_or((false, rest), |r| (true, r));
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
    (end > 0).then(|| (closes, &rest[..end]))
}

/// What a hint does to a node in it.
#[derive(Clone, Copy)]
enum Change {
    /// Formatting, code or a link: becomes its text.
    Flatten,
    /// Raw HTML: dropped, its text kept around it.
    Drop,
}

/// The text a node shows as text: text or code, never raw HTML.
fn plain_text(value: &NodeValue) -> Option<&str> {
    match value {
        NodeValue::Text(t) => Some(t),
        NodeValue::Code(code) => Some(&code.literal),
        _ => None,
    }
}

/// Find, in one walk, the formatting nodes holding a cloze marker in their
/// text or below, or Kata's own markup (any inline HTML not in `own`, the
/// card's): the only nodes `flatten_hints` asks about.
fn holding_markers<'a>(
    root: &'a AstNode<'a>,
    own: &HashSet<*const AstNode<'a>>,
) -> HashSet<*const AstNode<'a>> {
    let mut marked = HashSet::new();
    // For each node the walk is inside, whether a marker was found below it.
    let mut below: Vec<bool> = Vec::new();
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(_) => below.push(false),
            NodeEdge::End(node) => {
                let value = &node.data().value;
                // Kata's own markup (maths) counts too: flattening would lose it.
                let kata_markup =
                    matches!(value, NodeValue::HtmlInline(_)) && !own.contains(&std::ptr::from_ref(node));
                let holds = below.pop().unwrap_or(false)
                    || kata_markup
                    || inline_text(value).is_some_and(|t| cloze::next_marker(t).is_some());
                if holds {
                    if is_formatting(&node.data().value) {
                        marked.insert(std::ptr::from_ref(node));
                    }
                    if let Some(parent) = below.last_mut() {
                        *parent = true;
                    }
                }
            }
        }
    }
    marked
}

/// Return whether any of `written` is still in the tree and outside an
/// image's alt text, which is written as text either way, so that
/// `Raw::Text` would render the field differently. Walk once, so the cost
/// stays linear however deep images nest.
fn shows_raw_html<'a>(root: &'a AstNode<'a>, written: &HashSet<*const AstNode<'a>>) -> bool {
    if written.is_empty() {
        return false;
    }
    let mut in_image = 0_usize;
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(node) if matches!(node.data().value, NodeValue::Image(_)) => in_image += 1,
            NodeEdge::Start(node) => {
                if in_image == 0 && written.contains(&std::ptr::from_ref(node)) {
                    return true;
                }
            }
            NodeEdge::End(node) if matches!(node.data().value, NodeValue::Image(_)) => in_image -= 1,
            NodeEdge::End(_) => {}
        }
    }
    false
}

/// Whether an inline node formats its text, or is code or a link: what a
/// hint, being plain text, can't hold.
fn is_formatting(value: &NodeValue) -> bool {
    matches!(
        value,
        NodeValue::Emph(_)
            | NodeValue::Strong(_)
            | NodeValue::Strikethrough(_)
            | NodeValue::Insert
            | NodeValue::Underline
            | NodeValue::Highlight
            | NodeValue::Superscript
            | NodeValue::Subscript
            | NodeValue::SpoileredText
            | NodeValue::Code(_)
            | NodeValue::Link(_)
    )
}

/// The text an inline node holds that cloze markers can sit in: text, code,
/// and inline HTML (maths becomes inline HTML).
fn inline_text(value: &NodeValue) -> Option<&str> {
    match value {
        NodeValue::Text(t) => Some(t),
        NodeValue::Code(code) => Some(&code.literal),
        NodeValue::HtmlInline(html) => Some(html),
        _ => None,
    }
}

/// comrak links `www.` only after a space or one of `*_~([`, so a cloze
/// marker just before it (`{{c1::www.example.org}}`, `{{c1::x}}www.a.org`)
/// stops the link. Link an address at the start of an answer or straight
/// after a cloze anyway, by comrak's own rule applied to that address
/// alone, as if the marker were a space. A hint
/// (`{{c1::answer::www.hint.org}}`) stays a hint. An address written with
/// an escape or entity (`www\.a.com`) stays text, as comrak leaves it:
/// each address is checked against the source it was parsed from.
fn link_www_after_markers<'a>(
    arena: &'a Arena<'a>,
    root: &'a AstNode<'a>,
    options: &Options<'_>,
    source: &str,
) {
    if !has_www_after_marker(source) {
        return;
    }
    let starts = line_starts(source);
    // One walk, counting the links it is inside, so deep nesting stays linear.
    let mut texts = Vec::new();
    let mut in_link = 0usize;
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(node) => match &node.data().value {
                NodeValue::Link(_) => in_link += 1,
                NodeValue::Text(t) if in_link == 0 && t.contains(cloze::SENTINELS) => texts.push(node),
                _ => {}
            },
            NodeEdge::End(node) if matches!(node.data().value, NodeValue::Link(_)) => in_link -= 1,
            NodeEdge::End(_) => {}
        }
    }
    for node in texts {
        let text = match &node.data().value {
            NodeValue::Text(t) => t.to_string(),
            _ => continue,
        };
        let Some(written) = source_of(node, source, &starts) else { continue };
        let links = www_answers(&text, written, options);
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

/// Whether the source holds a word starting `www.` straight after an
/// opening or closing cloze marker.
fn has_www_after_marker(source: &str) -> bool {
    let mut rest = source;
    while let Some((_, marker, after)) = cloze::next_marker(rest) {
        rest = after;
        if matches!(marker, cloze::Marker::Open(_) | cloze::Marker::Close(_)) && after.starts_with("www.") {
            return true;
        }
    }
    false
}

/// Where an address starting `text` must end: at whitespace, `<` or a
/// cloze marker.
fn address_end(text: &str) -> usize {
    text.find(|c: char| c.is_whitespace() || c == '<' || cloze::SENTINELS.contains(&c)).unwrap_or(text.len())
}

/// Each `www.` address straight after an opening or closing cloze marker in
/// `text`, written so in `written`, the source `text` was parsed from: its
/// byte offset, the link comrak makes of it, and the length it shows.
/// Parsing keeps every marker, in order, so the source's markers pair off
/// with the text's.
fn www_answers(text: &str, written: &str, options: &Options<'_>) -> Vec<(usize, NodeValue, usize)> {
    let mut found = Vec::new();
    let mut rest = text;
    let mut source = written;
    while let Some((_, marker, after)) = cloze::next_marker(rest) {
        rest = after;
        let Some((_, _, source_after)) = cloze::next_marker(source) else { break };
        source = source_after;
        if !matches!(marker, cloze::Marker::Open(_) | cloze::Marker::Close(_)) || !after.starts_with("www.") {
            continue;
        }
        // An autolink ends at a space or `<`, and here at the next marker
        // too, so parse only that far: each address is parsed alone and a
        // field full of them stays linear.
        let end = address_end(after);
        if let Some((value, shown)) = www_link(&after[..end], options)
            && source_after.starts_with(&after[..shown])
        {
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

/// The fallback where no break could be placed (the source differs from the
/// address, through an escape, or addresses nest more than `MAX_REPARSES`
/// deep): end each autolink at its first marker.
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

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Raw, options, to_html};
    use crate::highlight::Highlighter;

    /// Build each field from these pieces, so raw HTML can sit in the body,
    /// in alt text, in a link, in formatting, or in a cloze's hint.
    const PIECES: [&str; 34] = [
        "- ",
        "# ",
        "~~x~~",
        "{{c1::a::",
        "{{c1::www.b.org}}",
        "*x*",
        "`c`",
        "[l](v)",
        "<b>",
        "</b>",
        "<span>",
        "<!-- c -->",
        "![",
        "](u)",
        "[",
        "](v)",
        "*",
        "**",
        "`",
        "~~",
        "{{c1::",
        "::",
        "}}",
        "x",
        " ",
        "\n",
        "\n\n",
        "> ",
        "| a |\n|---|\n",
        "$y$",
        "www.a.org",
        "[^1]",
        "\n[^1]: n\n",
        "<div>\n",
    ];

    proptest! {
        // Short fields, many of them: most long ones hold HTML that shows,
        // which the property skips.
        #![proptest_config(ProptestConfig::with_cases(2048))]

        /// A field judged to hold no raw HTML that shows renders the same
        /// with raw HTML as text, so nothing is lost when it is never shown
        /// as text.
        #[test]
        fn the_raw_html_flag_never_misses(picks in prop::collection::vec(0..PIECES.len(), 0..16)) {
            // Marked as a card's field is, so hints, addresses after clozes
            // and the reparse for crossed markers are all reached.
            let joined: String = picks.into_iter().map(|i| PIECES[i]).collect();
            let field = crate::cloze::mark(&joined);
            let highlighter = Highlighter::new();
            let html = to_html(&field, &options(), Raw::Html, &highlighter);
            if !html.has_raw_html {
                let text = to_html(&field, &options(), Raw::Text, &highlighter);
                prop_assert_eq!(html.html, text.html, "{:?}", field);
            }
        }
    }
}
