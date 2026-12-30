// SPDX-License-Identifier: AGPL-3.0-or-later
//! Walks a field's parsed HTML and writes Markdown: blocks as paragraphs,
//! lists, tables, headings and quotes; code as fenced blocks with their
//! language; inline formatting as Markdown's own; anything Markdown can't
//! hold either dropped (and counted) or kept as plain HTML.

use std::cell::RefCell;
use std::collections::HashMap;

use super::code::{alias, fence, guess_language, language_from_class, span};
use super::dom::{Dom, Id};
use super::escape::{
    collapse, decode_uri_component, encode_uri, escape_in, escape_label, space, split_space, trim, wrap,
};
use super::lines::Fences;
use super::maths::Kept;
use super::{Changes, ConvertOptions, INLINE_IMAGE_BYTES};

/// Elements that start a block of their own.
const BLOCK: [&str; 17] = [
    "p",
    "div",
    "ul",
    "ol",
    "li",
    "pre",
    "table",
    "blockquote",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "section",
    "article",
];

/// Elements never shown: anything that runs, plays or takes input.
const DROP: [&str; 14] = [
    "script", "style", "iframe", "object", "embed", "video", "audio", "input", "button", "select",
    "textarea", "canvas", "svg", "noscript",
];

/// How deep the walk goes before reading what is below as plain text, so a
/// field of thousands of nested tags can't run the stack out.
pub(super) const MAX_DEPTH: usize = 200;

/// A part of a block: a paragraph, or a line (from a `<div>`) that joins
/// the line before it with a single line break.
enum Part {
    Hard(String),
    Soft(String),
}

/// What an element the page shows as code holds.
pub(super) struct Code {
    /// Words beside the code, as a file's name over it.
    pub(super) words: String,
    pub(super) fences: Vec<String>,
    /// A block of code can't hold them, so they go after it.
    pub(super) pictures: Vec<String>,
}

impl Code {
    /// The code and its pictures.
    fn markdown(mut self) -> String {
        if !self.pictures.is_empty() {
            self.fences.push(self.pictures.join(" "));
        }
        self.fences.join("\n\n")
    }
}

pub(crate) struct Walker<'a> {
    pub(crate) dom: &'a Dom,
    pub(crate) options: &'a ConvertOptions<'a>,
    pub(crate) changes: &'a mut Changes,
    pub(crate) images: &'a mut Vec<Vec<u8>>,
    /// The field's maths kept aside, for code's text as written.
    kept: &'a Kept,
    depth: usize,
    /// Structural blocks written so far (code, tables, lists, quotes,
    /// headings, rules), so formatting around one can tell it holds one: a
    /// marker can't wrap a fence or a table, and text after a table or quote
    /// needs a blank line to stay out of it.
    structures: usize,
    /// Links being walked into: their text is escaped in full, since
    /// Markdown links no web address inside a link.
    in_link: usize,
    /// Tables' cells and headings being walked into, which hold no block.
    in_line: usize,
    /// How many clozes are open where the text written so far ends: inside
    /// one, its `::` and braces end an address.
    clozes: std::cell::Cell<u32>,
    /// Each node's place among its parent's children, filled a parent at a
    /// time, so finding an element's neighbours costs no search.
    places: HashMap<Id, usize>,
    /// Whether each inline image seen so far can be read.
    image_shown: RefCell<HashMap<Id, bool>>,
}

/// Whether text beside code only numbers its lines.
fn is_line_numbers(text: &str) -> bool {
    text.chars().all(|c| c.is_numeric() || c.is_whitespace() || matches!(c, '.' | ':' | '|'))
}

pub(super) fn is_block(tag: &str) -> bool {
    BLOCK.contains(&tag)
}

/// Whether an element, HTML's or not, is never shown.
pub(super) fn is_dropped(tag: &str) -> bool {
    DROP.iter().any(|drop| drop.eq_ignore_ascii_case(tag))
}

impl<'a> Walker<'a> {
    pub(crate) fn new(
        dom: &'a Dom,
        options: &'a ConvertOptions<'a>,
        changes: &'a mut Changes,
        images: &'a mut Vec<Vec<u8>>,
        kept: &'a Kept,
    ) -> Self {
        Walker {
            dom,
            options,
            changes,
            images,
            kept,
            depth: 0,
            structures: 0,
            in_link: 0,
            in_line: 0,
            clozes: std::cell::Cell::new(0),
            places: HashMap::new(),
            image_shown: RefCell::new(HashMap::new()),
        }
    }

    /// Whether an element's style or `face` names a monospace font.
    pub(super) fn mono(&self, id: Id) -> bool {
        let style = format!(
            "{} {}",
            self.dom.attr(id, "style").unwrap_or(""),
            self.dom.attr(id, "face").unwrap_or("")
        )
        .to_lowercase();
        ["monospace", "courier", "consolas", "menlo", "monaco"].iter().any(|f| style.contains(f))
    }

    /// Whether `id` is a line of its own in a code font, as an editor
    /// pastes code. One that is only a picture, or holds a table, isn't.
    pub(super) fn mono_line(&self, id: Id) -> bool {
        matches!(self.dom.tag(id), Some("div" | "p"))
            && self.mono(id)
            && self.find(id, |d| self.dom.tag(d) == Some("table")).is_none()
            && (self.find(id, |d| self.dom.tag(d) == Some("img")).is_none()
                || !trim(&self.dom.text_content(id, false)).is_empty())
    }

    /// The text of a line in a code font: a `<br>` that ends it is its end.
    pub(super) fn mono_text(&self, id: Id) -> String {
        let text = self.dom.text_lines(id, is_block);
        self.kept.written(text.strip_suffix('\n').unwrap_or(&text)).replace('\u{a0}', " ")
    }

    /// The pictures in an element read as code, which a block of code can't
    /// hold: they go after it. What is never shown is counted.
    pub(super) fn pictures_in(&mut self, id: Id) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack: Vec<Id> = self.dom.children(id).iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            if self.dom.any_tag(n).is_some_and(is_dropped) {
                self.changes.removed += 1;
            } else if self.dom.tag(n) == Some("img") {
                out.extend(self.image(n));
            } else {
                stack.extend(self.dom.children(n).iter().rev());
            }
        }
        out
    }

    /// The lines in a code font that `kids` starts with, and how many of
    /// `kids` they take with the space between them.
    pub(super) fn mono_run(&self, kids: &[Id]) -> (Vec<Id>, usize) {
        let blank = |n: Id| self.dom.text(n).is_some_and(|t| trim(t).is_empty());
        let past = kids.iter().take_while(|&&n| self.mono_line(n) || blank(n)).count();
        (kids[..past].iter().copied().filter(|&n| self.mono_line(n)).collect(), past)
    }

    /// Whether `id` is what a highlighter wraps its code in: its table, or
    /// a `<div>` with nothing else in it but line numbers.
    pub(super) fn highlighted(&self, id: Id) -> bool {
        let class = self.class(id);
        match self.dom.tag(id) {
            Some("table") => class.contains("highlighttable"),
            Some("div") => {
                ["highlight", "codehilite", "sourceCode"].iter().any(|c| class.contains(c))
                    && self.only_code(id)
            }
            _ => false,
        }
    }

    /// Whether `id` holds a `<pre>`, and no words or pictures outside one.
    fn only_code(&self, id: Id) -> bool {
        let mut code = false;
        let mut stack: Vec<Id> = self.dom.children(id).to_vec();
        while let Some(n) = stack.pop() {
            if self.dom.tag(n) == Some("pre") {
                code = true;
            } else if self.dom.tag(n) == Some("img") || self.dom.text(n).is_some_and(|t| !is_line_numbers(t))
            {
                return false;
            } else if !self.dom.any_tag(n).is_some_and(is_dropped) {
                stack.extend(self.dom.children(n));
            }
        }
        code
    }

    fn class(&self, id: Id) -> &str {
        self.dom.attr(id, "class").unwrap_or("")
    }

    /// The first element below `id` (in document order) that `found` picks.
    pub(super) fn find(&self, id: Id, found: impl Fn(Id) -> bool) -> Option<Id> {
        self.dom.descendants(id).into_iter().find(|&n| found(n))
    }

    /// The language a class names on `id` or any element around it.
    pub(super) fn language_around(&self, id: Id) -> Option<&'static str> {
        let mut at = Some(id);
        while let Some(e) = at {
            if self.dom.any_tag(e).is_some()
                && let Some(language) = stated_language(self.dom, e)
            {
                return Some(language);
            }
            at = self.dom.node(e).parent;
        }
        None
    }

    /// `text`, the next run of the field's text, escaped.
    fn escaped(&self, text: &str) -> String {
        let mut open = self.clozes.get();
        let out = escape_in(text, &mut open);
        self.clozes.set(open);
        out
    }

    /// Text below `id`, collapsed and escaped, for content too deep to walk.
    fn flat(&self, id: Id) -> String {
        let text = collapse(&self.dom.text_content(id, false));
        if self.in_link > 0 { escape_label(&text) } else { self.escaped(&text) }
    }

    /// Markdown for a run of inline nodes.
    pub(crate) fn inline(&mut self, nodes: &[Id]) -> String {
        let mut out = String::new();
        for &n in nodes {
            if let Some(t) = self.dom.text(n) {
                let t = collapse(t);
                out.push_str(&if self.in_link > 0 { escape_label(&t) } else { self.escaped(&t) });
                continue;
            }
            let Some(any) = self.dom.any_tag(n) else { continue };
            if is_dropped(any) {
                self.changes.removed += 1;
                continue;
            }
            match self.dom.tag(n) {
                Some("br") => out.push('\n'),
                Some("img") => {
                    if let Some(image) = self.image(n) {
                        out.push_str(&image);
                    }
                }
                Some(t) if is_block(t) => {
                    // The element itself is a block (a `pre` a fence, a
                    // table a table), not only its children.
                    let before = self.structures;
                    let block = if self.depth >= MAX_DEPTH { self.flat(n) } else { self.blocks(&[n]) };
                    let apart = if self.structures == before { "\n" } else { "\n\n" };
                    out.push_str(apart);
                    out.push_str(trim(&block));
                    out.push_str(apart);
                }
                tag if matches!(tag, Some("code" | "kbd" | "tt"))
                    || (matches!(tag, Some("span" | "font")) && self.mono(n)) =>
                {
                    let code = self.inline_code(n);
                    out.push_str(&code);
                }
                tag => {
                    let before = self.structures;
                    let link = tag == Some("a") && self.web_link(n).is_some();
                    self.in_link += usize::from(link);
                    let inner = self.inline_of(n);
                    self.in_link -= usize::from(link);
                    if self.structures != before {
                        // Formatting around a structural block is left off:
                        // a marker on a fence line would leave the fence open.
                        // A link round a lone heading links the heading's text.
                        match heading(trim(&inner)).filter(|_| link) {
                            Some((marks, text)) => {
                                let linked = self.formatted(n, tag, text.to_string());
                                out.push_str(&inner.replacen(trim(&inner), &format!("{marks} {linked}"), 1));
                            }
                            None => out.push_str(&inner),
                        }
                    } else if inner.split('\n').skip(1).any(|line| trim(line).is_empty()) {
                        // Paragraphs each take the formatting, since a marker
                        // can't span a blank line (even one of `&nbsp;`);
                        // breaks at either end stay outside it.
                        let (lead, mid, trail) = split_space(&inner);
                        let parts: Vec<String> =
                            paragraphs(mid).into_iter().map(|p| self.formatted(n, tag, p)).collect();
                        out.push_str(lead);
                        out.push_str(&parts.join("\n\n"));
                        out.push_str(trail);
                    } else {
                        out.push_str(&self.formatted(n, tag, inner));
                    }
                }
            }
        }
        out
    }

    /// Markdown for a list item's own content: inline, but with code and
    /// tables as they would be among blocks (a blank line around a table
    /// ends it). Inside inline formatting they stay text, since a fence or
    /// table can't sit within bold or a link.
    fn item(&mut self, nodes: &[Id]) -> String {
        let mut out = String::new();
        for &n in nodes {
            let (block, around) = match self.dom.tag(n) {
                Some("pre") => (self.code(n).markdown(), "\n"),
                Some("table") => (self.table(n), "\n\n"),
                _ => {
                    out.push_str(&self.inline(&[n]));
                    continue;
                }
            };
            self.structures += 1;
            out.push_str(around);
            out.push_str(trim(&block));
            out.push_str(around);
        }
        out
    }

    /// Markdown for an element's children, walked one level deeper.
    fn inline_of(&mut self, id: Id) -> String {
        if self.depth >= MAX_DEPTH {
            return self.flat(id);
        }
        self.depth += 1;
        let kids = self.dom.children(id).to_vec();
        let out = self.inline(&kids);
        self.depth -= 1;
        out
    }

    /// An inline element's Markdown, given its children's.
    fn formatted(&mut self, n: Id, tag: Option<&str>, inner: String) -> String {
        match tag {
            Some("b" | "strong") => self.marked(n, &inner, "**", "b"),
            Some("i" | "em") => self.marked(n, &inner, "*", "i"),
            Some("s" | "strike" | "del") => self.marked(n, &inner, "~~", "s"),
            Some(t @ ("u" | "sub" | "sup")) => wrap(&inner, &format!("<{t}>"), &format!("</{t}>")),
            Some("a") => {
                if let Some(href) = self.web_link(n) {
                    self.changes.links += 1;
                    let text = trim(&inner);
                    let text = if text.is_empty() { escape_label(href) } else { text.to_string() };
                    format!("[{text}]({href})")
                } else {
                    inner
                }
            }
            Some("span" | "font" | "mark") => self.styled(n, inner),
            _ => inner,
        }
    }

    /// `inner`, the text of element `n`, between Markdown markers, or
    /// between HTML tags where a marker couldn't open or close: punctuation
    /// inside it with a letter just outside (`<b>Note:</b>text`,
    /// `<b>注意：</b>文字`), or formatting just before it whose marker would
    /// run into this one's (`<b>a</b><b>b</b>`).
    fn marked(&mut self, n: Id, inner: &str, marker: &str, tag: &str) -> String {
        if self.needs_tag(n, inner) {
            wrap(inner, &format!("<{tag}>"), &format!("</{tag}>"))
        } else {
            wrap(inner, marker, marker)
        }
    }

    /// Whether a marker round `inner`, the text of element `n`, couldn't
    /// open or close there.
    pub(super) fn needs_tag(&mut self, n: Id, inner: &str) -> bool {
        let (lead, mid, trail) = split_space(inner);
        if mid.is_empty() {
            return false;
        }
        // Markers of formatting inside count with this one's.
        let core = mid.trim_matches(['*', '~']);
        let punctuation = |c: char| !c.is_alphanumeric() && !space(c);
        // Anything but white space and plain punctuation stops a marker
        // (letters, and invisible marks such as a zero-width space).
        let blocks = |c: Option<char>| c.is_some_and(|c| !space(c) && !c.is_ascii_punctuation());
        let shut = trail.is_empty()
            && core.chars().next_back().is_some_and(punctuation)
            && blocks(self.beside(n, true));
        let open = lead.is_empty()
            && ((core.chars().next().is_some_and(punctuation) && blocks(self.beside(n, false)))
                || self.after_formatting(n));
        shut || open
    }

    /// The character shown just after `n` (or, with `after` false, just
    /// before it), looking out through inline parents; `None` at a block's
    /// edge.
    pub(super) fn beside(&mut self, n: Id, after: bool) -> Option<char> {
        let k = self.neighbour(n, after)?;
        self.edge_char(k, after)
    }

    /// The nearest node just after `n` (or before it) that shows anything,
    /// looking out through inline parents; `None` at a block's edge.
    fn neighbour(&mut self, n: Id, after: bool) -> Option<Id> {
        let mut at = n;
        for _ in 0..MAX_DEPTH {
            let parent = self.dom.node(at).parent?;
            let kids = self.dom.children(parent);
            if !self.places.contains_key(&at) {
                self.places.extend(kids.iter().enumerate().map(|(i, &k)| (k, i)));
            }
            let i = *self.places.get(&at)?;
            let found = if after {
                kids[i + 1..].iter().copied().find(|&k| self.edge_char(k, true).is_some())
            } else {
                kids[..i].iter().rev().copied().find(|&k| self.edge_char(k, false).is_some())
            };
            if found.is_some() || self.dom.tag(parent).is_none_or(is_block) {
                return found;
            }
            at = parent;
        }
        None
    }

    /// Whether formatting ends just before `n` with nothing between, so
    /// its closing marker would run into one opening at `n`.
    fn after_formatting(&mut self, n: Id) -> bool {
        let Some(before) = self.neighbour(n, false) else { return false };
        // A break or space just before leaves the markers apart.
        let Some((c, mut at)) = self.edge(before, false) else { return false };
        if space(c) {
            return false;
        }
        // Formatting ends there if any element from that character out to
        // the neighbour is formatting: each ends with that character. The
        // character is inside the neighbour, so the climb ends there.
        loop {
            match self.dom.tag(at) {
                Some("b" | "strong" | "i" | "em" | "s" | "strike" | "del" | "mark") => return true,
                Some("span" | "font") if self.dom.has_attr(at, "style") || self.dom.has_attr(at, "color") => {
                    return true;
                }
                _ => {}
            }
            if at == before {
                return false;
            }
            match self.dom.node(at).parent {
                Some(parent) => at = parent,
                None => return false,
            }
        }
    }

    /// The first character `id` shows (or, with `first` false, the last).
    fn edge_char(&self, id: Id, first: bool) -> Option<char> {
        self.edge(id, first).map(|(c, _)| c)
    }

    /// `edge_char`, with the node that shows that character.
    fn edge(&self, id: Id, first: bool) -> Option<(char, Id)> {
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            if let Some(t) = self.dom.text(n) {
                let c = if first { t.chars().next() } else { t.chars().next_back() };
                if let Some(c) = c {
                    return Some((c, n));
                }
                continue;
            }
            if self.dom.any_tag(n).is_some_and(is_dropped) {
                continue;
            }
            match self.dom.tag(n) {
                Some("br") => return Some(('\n', n)),
                // A web link is written `[words](address)`, words or not.
                Some("a") if self.web_link(n).is_some() => return Some((if first { '[' } else { ')' }, n)),
                Some("img") if !self.image_shows(n) => {}
                Some("img") => return Some((if first { '!' } else { ')' }, n)),
                Some(t) if is_block(t) => return Some(('\n', n)),
                _ if first => stack.extend(self.dom.children(n).iter().rev()),
                _ => stack.extend(self.dom.children(n).iter()),
            }
        }
        None
    }

    /// Whether `image` writes anything for this image: it has an address,
    /// and an inline one can be read and isn't too large. The answer is kept,
    /// so each is checked once.
    fn image_shows(&self, n: Id) -> bool {
        let src = self.dom.attr(n, "src").unwrap_or("");
        let Some(data) = src.strip_prefix("data:") else { return !src.is_empty() };
        *self
            .image_shown
            .borrow_mut()
            .entry(n)
            .or_insert_with(|| matches!(inline_image(data), Inline::Bytes(_)))
    }

    /// A link's address, if it goes to the web or to an email address.
    pub(super) fn web_link(&self, n: Id) -> Option<&'a str> {
        let href = self.dom.attr(n, "href")?;
        let lower = href.to_ascii_lowercase();
        ["http:", "https:", "mailto:"].iter().any(|p| lower.starts_with(p)).then_some(href)
    }

    /// An element that shows code: a span, or a fence over several lines
    /// where one can stand; then any pictures in it.
    fn inline_code(&mut self, n: Id) -> String {
        let lines = |t: &str| t == "br" || is_block(t);
        let mut out = String::new();
        if self.find(n, |d| self.dom.tag(d).is_some_and(lines)).is_none() {
            let text = self.kept.written(&self.dom.text_content(n, false));
            if !trim(&text).is_empty() {
                out = span(&text);
            }
        } else {
            let text = self.kept.written(&self.dom.text_lines(n, is_block)).replace('\u{a0}', " ");
            let code = text.trim_matches('\n');
            if code.contains('\n') && self.in_link + self.in_line == 0 {
                self.structures += 1;
                let language = self.language(self.language_around(n), code);
                out = format!("\n\n{}\n\n", fence(code, language.unwrap_or("")));
            } else {
                // Its breaks at either end are lines ending outside it.
                let spans: Vec<String> = text
                    .split('\n')
                    .map(|line| if trim(line).is_empty() { String::new() } else { span(line) })
                    .collect();
                out = spans.join("\n");
            }
        }
        let pictures = self.pictures_in(n).join(" ");
        if !pictures.is_empty() && !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out + &pictures
    }

    /// What the style of a `span`, `font` or `mark` sets.
    pub(super) fn style(&self, n: Id) -> Style {
        let style = self.dom.attr(n, "style").unwrap_or("").to_lowercase();
        Style {
            bold: declares(&style, "font-weight", &["bold", "600", "700", "800", "900"]),
            italic: declares(&style, "font-style", &["italic"]),
            coloured: sets_colour(&style) || self.dom.has_attr(n, "color") || self.dom.tag(n) == Some("mark"),
        }
    }

    /// A `span`, `font` or `mark`: colour becomes bold, and bold or italic
    /// set by style becomes Markdown's own.
    fn styled(&mut self, n: Id, inner: String) -> String {
        let Style { bold, italic, coloured } = self.style(n);
        let mut x = inner;
        if coloured && !trim(&x).is_empty() {
            self.changes.colour += 1;
            let t = trim(&x);
            let already_bold = (t.chars().count() >= 4 && t.starts_with("**") && t.ends_with("**"))
                || (t.starts_with("<b>") && t.ends_with("</b>"));
            if !already_bold && !bold {
                x = self.marked(n, &x, "**", "b");
            }
        }
        if bold {
            x = self.marked(n, &x, "**", "b");
        }
        if italic {
            x = self.marked(n, &x, "*", "i");
        }
        x
    }

    /// An image's Markdown: a file in the package, a web address, or
    /// image bytes written into the field itself.
    pub(super) fn image(&mut self, n: Id) -> Option<String> {
        let target = self.image_target(n)?;
        let alt = escape_label(self.dom.attr(n, "alt").unwrap_or(""));
        Some(format!("![{alt}]({target})"))
    }

    /// Where an image points once imported, counted and listed: a file in
    /// the package (linked, or missing), a web address, or `inline:<n>` for
    /// image bytes written into the field. `None` when it can't be kept.
    pub(super) fn image_target(&mut self, n: Id) -> Option<String> {
        let src = self.dom.attr(n, "src").unwrap_or("");
        if src.is_empty() {
            return None;
        }
        self.changes.images += 1;
        if let Some(data) = src.strip_prefix("data:") {
            return match inline_image(data) {
                Inline::Bytes(bytes) => {
                    self.images.push(bytes);
                    Some(format!("inline:{}", self.images.len() - 1))
                }
                Inline::TooLarge => {
                    self.changes.inline_too_large += 1;
                    None
                }
                Inline::Unreadable => {
                    self.changes.removed += 1;
                    None
                }
            };
        }
        let name = decode_uri_component(src).unwrap_or_else(|| src.to_string());
        let web = src.starts_with("http:") || src.starts_with("https:");
        if !web {
            if self.options.media.contains(&name) {
                self.changes.linked.push(name.clone());
            } else {
                self.changes.missing.push(name.clone());
            }
        }
        Some(encode_uri(&name))
    }

    /// A block element's Markdown: its paragraphs, lists, tables and code.
    pub(crate) fn block(&mut self, el: Id) -> String {
        if self.depth >= MAX_DEPTH {
            return self.flat(el);
        }
        self.depth += 1;
        let out = self.block_inner(el);
        self.depth -= 1;
        out
    }

    fn block_inner(&mut self, el: Id) -> String {
        let kids = self.dom.children(el).to_vec();
        self.blocks(&kids)
    }

    /// Markdown for a run of sibling nodes read as blocks.
    pub(super) fn blocks(&mut self, kids: &[Id]) -> String {
        let mut parts: Vec<Part> = Vec::new();
        let mut line = String::new();
        let flush = |line: &mut String, parts: &mut Vec<Part>| {
            let tidy = trailing_space_before_breaks(line);
            if !trim(&tidy).is_empty() {
                parts.push(Part::Hard(trim(&tidy).to_string()));
            }
            line.clear();
        };
        let mut k = 0;
        while k < kids.len() {
            let n = kids[k];
            let Some(t) = self.dom.tag(n).filter(|t| is_block(t)) else {
                line.push_str(&self.inline(&[n]));
                k += 1;
                continue;
            };
            // Runs of monospace lines (code typed straight into Anki) become one code block.
            if self.mono_line(n) {
                flush(&mut line, &mut parts);
                let (run, past) = self.mono_run(&kids[k..]);
                k += past;
                let code = run.iter().map(|&m| self.mono_text(m)).collect::<Vec<_>>().join("\n");
                let pictures: Vec<String> = run.into_iter().flat_map(|m| self.pictures_in(m)).collect();
                if trim(&code).is_empty() {
                    continue;
                }
                let language = self.language_from_deck_or_guess(&code);
                self.structures += 1;
                parts.push(Part::Hard(fence(&code, language.unwrap_or(""))));
                parts.push(Part::Hard(pictures.join(" ")));
                continue;
            }
            flush(&mut line, &mut parts);
            let highlighted = self.highlighted(n);
            let heading = t.strip_prefix('h').and_then(|l| l.parse::<usize>().ok());
            if t == "pre"
                || highlighted
                || matches!(t, "table" | "ul" | "ol" | "hr" | "blockquote")
                || heading.is_some()
            {
                self.structures += 1;
            }
            if t == "pre" || highlighted {
                let code = self.code(n);
                if !code.words.is_empty() {
                    parts.push(Part::Hard(self.escaped(&code.words)));
                }
                parts.push(Part::Hard(code.markdown()));
            } else if t == "table" {
                parts.push(Part::Hard(self.table(n)));
            } else if t == "ul" || t == "ol" {
                parts.push(Part::Hard(self.list(n, 0)));
            } else if let Some(level) = heading {
                self.in_line += 1;
                let text = self.inline_of(n);
                self.in_line -= 1;
                parts.push(Part::Hard(format!("{} {}", "#".repeat(level), trim(&text))));
            } else if t == "hr" {
                parts.push(Part::Hard("---".to_string()));
            } else if t == "blockquote" {
                let inner = self.block(n);
                parts.push(Part::Hard(
                    inner.split('\n').map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"),
                ));
            } else if t == "div" && !self.dom.elements(n).any(|c| self.dom.tag(c).is_some_and(is_block)) {
                let before = self.structures;
                let text = trim(&self.inline_of(n)).to_string();
                if !text.is_empty() {
                    // A line holding a list, quote or table (inside
                    // formatting) stands apart, or the next line joins it.
                    parts.push(if self.structures == before { Part::Soft(text) } else { Part::Hard(text) });
                }
            } else {
                parts.push(Part::Hard(self.block(n)));
            }
            k += 1;
        }
        flush(&mut line, &mut parts);
        // Anki writes each line as a <div>; consecutive ones are lines of one paragraph.
        let mut out = String::new();
        for (i, part) in parts.iter().enumerate() {
            let (text, soft) = match part {
                Part::Hard(t) => (t, false),
                Part::Soft(t) => (t, true),
            };
            if text.is_empty() {
                continue;
            }
            if i > 0 {
                out.push_str(if soft && matches!(parts[i - 1], Part::Soft(_)) { "\n" } else { "\n\n" });
            }
            out.push_str(text);
        }
        out
    }

    /// The language the page states for some code, else the deck's or a
    /// guess, counted.
    fn language(&mut self, stated: Option<&'static str>, code: &str) -> Option<&'a str> {
        if stated.is_none() {
            return self.language_from_deck_or_guess(code);
        }
        self.changes.code_blocks += 1;
        self.changes.code_stated += 1;
        stated
    }

    /// The deck's language, else a guess from the code, counted.
    pub(super) fn language_from_deck_or_guess(&mut self, code: &str) -> Option<&'a str> {
        self.changes.code_blocks += 1;
        if let Some(hint) = self.options.language_hint {
            self.changes.code_from_deck += 1;
            return Some(hint);
        }
        let guess = guess_language(code);
        if guess.is_some() {
            self.changes.code_guessed += 1;
        }
        guess
    }

    /// What a `<pre>`, or a highlighter's table or `<div>` around some,
    /// holds. The rows of a highlighter's table are one block's lines.
    pub(super) fn code(&mut self, el: Id) -> Code {
        let (pres, words) = self.pres_in(el);
        let in_rows: Vec<Id> = pres.iter().copied().filter(|&pre| self.in_code_cell(pre)).collect();
        let blocks: Vec<Vec<Id>> = match (in_rows.is_empty(), pres.is_empty()) {
            (false, _) => vec![in_rows],
            (true, false) => pres.into_iter().map(|pre| vec![pre]).collect(),
            (true, true) => vec![vec![el]],
        };
        let mut code = Code { words, fences: Vec::new(), pictures: self.pictures_in(el) };
        for block in blocks {
            let lines = |&pre: &Id| {
                let text = self.dom.text_lines(pre, |t| is_block(t) || t == "tr");
                let text = self.kept.written(&text).replace('\u{a0}', " ");
                text.strip_prefix('\n').unwrap_or(&text).trim_end_matches(space).to_string()
            };
            let text = block.iter().map(lines).collect::<Vec<_>>().join("\n");
            // One holding only a picture is no code.
            if !trim(&text).is_empty() || (code.pictures.is_empty() && code.words.is_empty()) {
                code.fences.push(self.fenced(&text, block[0], el));
            }
        }
        code
    }

    /// The `<pre>`s of `el` (itself, if it is one), none inside another,
    /// and the words beside them that number no lines.
    fn pres_in(&self, el: Id) -> (Vec<Id>, String) {
        let (mut pres, mut words) = (Vec::new(), String::new());
        let mut stack = vec![el];
        while let Some(n) = stack.pop() {
            if self.dom.tag(n) == Some("pre") {
                pres.push(n);
            } else if let Some(text) = self.dom.text(n).filter(|t| !is_line_numbers(t)) {
                words.push_str(text);
                words.push(' ');
            } else if !self.dom.any_tag(n).is_some_and(is_dropped) {
                stack.extend(self.dom.children(n).iter().rev());
            }
        }
        if pres.is_empty() { (pres, String::new()) } else { (pres, trim(&collapse(&words)).to_string()) }
    }

    /// `code`, shown by `pre` in `el`, fenced with its language, counted.
    fn fenced(&mut self, code: &str, pre: Id, el: Id) -> String {
        let inner = self.find(pre, |d| self.dom.tag(d) == Some("code")).unwrap_or(pre);
        let stated = self.language_around(inner).or_else(|| self.language_around(el));
        fence(code, self.language(stated, code).unwrap_or(""))
    }

    /// Whether a `<pre>` sits in a `td` of class `code` (a highlighter's
    /// table, whose other cell holds line numbers).
    fn in_code_cell(&self, id: Id) -> bool {
        let mut at = self.dom.node(id).parent;
        while let Some(e) = at {
            if self.dom.tag(e) == Some("td") && self.class(e).split_ascii_whitespace().any(|c| c == "code") {
                return true;
            }
            at = self.dom.node(e).parent;
        }
        false
    }

    /// A table as a Markdown table, or kept as plain HTML (structure only)
    /// when Markdown can't hold it.
    fn table(&mut self, el: Id) -> String {
        self.table_of(el, &mut |w, cell| w.inline_of(cell))
    }

    /// A table whose cells' text `cell` gives.
    pub(super) fn table_of(&mut self, el: Id, cell: &mut dyn FnMut(&mut Self, Id) -> String) -> String {
        let mut rows = Vec::new();
        for c in self.dom.elements(el) {
            match self.dom.tag(c) {
                Some("tr") => rows.push(c),
                Some("tbody" | "thead" | "tfoot") => {
                    rows.extend(self.dom.elements(c).filter(|&r| self.dom.tag(r) == Some("tr")));
                }
                _ => {}
            }
        }
        let complex = self.find(el, |d| {
            self.dom.any_tag(d).is_some()
                && (self.dom.has_attr(d, "rowspan")
                    || self.dom.has_attr(d, "colspan")
                    || matches!(self.dom.tag(d), Some("table" | "ul" | "ol" | "pre")))
        });
        if rows.is_empty() || complex.is_some() || too_ragged(self.dom, &rows) {
            self.changes.kept_html += 1;
            return self.clean(el);
        }
        let mut cells: Vec<Vec<String>> = Vec::new();
        for r in rows {
            let mut row = Vec::new();
            for c in self.dom.elements(r).collect::<Vec<_>>() {
                self.in_line += 1;
                let text = cell(self, c);
                self.in_line -= 1;
                row.push(trim(&text).replace('\n', "<br>").replace('|', "\\|"));
            }
            cells.push(row);
        }
        let width = cells.iter().map(Vec::len).max().unwrap_or(0);
        let line = |r: &Vec<String>| {
            let padded: Vec<&str> = (0..width).map(|i| r.get(i).map_or("", String::as_str)).collect();
            format!("| {} |", padded.join(" | "))
        };
        let mut out = vec![line(&cells[0]), format!("|{}", " --- |".repeat(width))];
        out.extend(cells[1..].iter().map(line));
        out.join("\n")
    }

    /// Tables Markdown can't hold stay as plain HTML: structure only, no styles or scripts.
    fn clean(&mut self, el: Id) -> String {
        let keep = |root: bool, name: &str| {
            if root {
                matches!(name, "rowspan" | "colspan")
            } else {
                matches!(name, "rowspan" | "colspan" | "src" | "href" | "alt")
            }
        };
        // Its images are kept as the Markdown ones are: stored, listed, or
        // left out, each pointing where it will once imported.
        let images: HashMap<Id, Option<String>> = self
            .dom
            .descendants(el)
            .into_iter()
            .filter(|&d| self.dom.tag(d) == Some("img"))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|d| (d, self.image_target(d)))
            .collect();
        let html = self.dom.outer_html(
            el,
            &keep,
            &|name| DROP.contains(&name.to_ascii_lowercase().as_str()),
            &images,
        );
        drop_line_breaks(&html)
    }

    /// The number an ordered list starts from (Markdown reads up to nine
    /// digits).
    pub(super) fn list_start(&self, el: Id) -> u32 {
        let start = self.dom.attr(el, "start").and_then(|s| s.trim().parse::<u32>().ok());
        start.unwrap_or(1).min(999_999_999)
    }

    /// A list, its nested lists indented below each item.
    fn list(&mut self, el: Id, indent: usize) -> String {
        let ordered = self.dom.tag(el) == Some("ol");
        let mut next = self.list_start(el);
        let mut out = Vec::new();
        for li in self.dom.elements(el).collect::<Vec<_>>() {
            if self.dom.tag(li) != Some("li") {
                continue;
            }
            let number = next;
            next += 1;
            let nested: Vec<Id> =
                self.dom.elements(li).filter(|&c| matches!(self.dom.tag(c), Some("ul" | "ol"))).collect();
            let kids: Vec<Id> =
                self.dom.children(li).iter().copied().filter(|c| !nested.contains(c)).collect();
            let text = if self.depth >= MAX_DEPTH {
                self.escaped(&collapse(
                    &kids.iter().map(|&k| self.dom.text_content(k, false)).collect::<String>(),
                ))
            } else {
                self.depth += 1;
                let t = self.item(&kids);
                self.depth -= 1;
                t
            };
            let marker = if ordered { format!("{number}. ") } else { "- ".to_string() };
            // What the item holds is indented past its marker: under a
            // numbered one, any less would end the list.
            let inside = indent + marker.len();
            let body = trim(&text).replace('\n', &format!("\n{}", " ".repeat(inside)));
            out.push(format!("{}{marker}{body}", " ".repeat(indent)));
            for (place, c) in nested.into_iter().enumerate() {
                if self.depth >= MAX_DEPTH {
                    out.push(self.flat(c));
                    continue;
                }
                self.depth += 1;
                let list = self.list(c, inside);
                self.depth -= 1;
                if place == 0 && needs_a_gap(trim(&text), &list) {
                    out.push(String::new());
                }
                out.push(list);
            }
        }
        out.join("\n")
    }
}

/// Whether `list` right under an item's `text` would be read as more of it:
/// one that starts empty, or numbered from other than 1, opens none beside
/// words, and nothing opens beside a table kept as HTML.
fn needs_a_gap(text: &str, list: &str) -> bool {
    let marker = list.trim_start();
    let words = marker.lines().next().and_then(|line| line.split_once(' ')).map_or("", |(_, words)| words);
    let opens = marker.starts_with("- ") || marker.starts_with("1. ");
    let ending = text.rsplit("\n\n").next().unwrap_or(text);
    !text.is_empty()
        && !list.is_empty()
        && (!opens || words.trim().is_empty() || ending.starts_with("<table"))
}

/// Formatting an element's style sets.
pub(super) struct Style {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) coloured: bool,
}

/// The language an element's `class` or `data-lang` states.
pub(crate) fn stated_language(dom: &Dom, e: Id) -> Option<&'static str> {
    let class = dom.attr(e, "class").unwrap_or("");
    let lang = dom.attr(e, "data-lang").unwrap_or("");
    language_from_class(&format!("{class} {lang}")).or_else(|| alias(&lang.trim().to_lowercase()))
}

/// Whether a style sets a colour or background, as a declaration of its own.
fn sets_colour(style: &str) -> bool {
    style.split(';').any(|declaration| {
        let d = declaration.trim_start_matches(space);
        ["background-color", "background", "color"]
            .iter()
            .any(|p| d.strip_prefix(p).is_some_and(|after| after.trim_start_matches(space).starts_with(':')))
    })
}

/// Whether padding each row to the widest would more than double a
/// table's cells, as one very wide row among many narrow ones would: as
/// Markdown, such a table would multiply the field's size.
fn too_ragged(dom: &Dom, rows: &[Id]) -> bool {
    let widths: Vec<usize> = rows.iter().map(|&r| dom.elements(r).count()).collect();
    let cells: usize = widths.iter().sum();
    let padded = widths.iter().max().map_or(0, |w| w * rows.len());
    padded - cells > cells + 500
}

/// Whether a style declares `property` with a value starting with one of `values`.
fn declares(style: &str, property: &str, values: &[&str]) -> bool {
    style.match_indices(property).any(|(at, _)| {
        let after = style[at + property.len()..].trim_start_matches(space);
        after
            .strip_prefix(':')
            .is_some_and(|v| values.iter().any(|value| v.trim_start_matches(space).starts_with(value)))
    })
}

/// Spaces and tabs before each line break taken out, outside code blocks.
fn trailing_space_before_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    // A code block written into the line keeps its lines exactly.
    let mut fences = Fences::default();
    for (i, piece) in s.split('\n').enumerate() {
        if i > 0 {
            if !fences.open() {
                let kept = out.trim_end_matches([' ', '\t']).len();
                out.truncate(kept);
            }
            out.push('\n');
        }
        fences.read(piece);
        out.push_str(piece);
    }
    out
}

/// A one-line heading's marks and text.
fn heading(line: &str) -> Option<(&str, &str)> {
    let (marks, text) = line.split_once(' ')?;
    (!line.contains('\n') && (1..=6).contains(&marks.len()) && marks.bytes().all(|b| b == b'#'))
        .then_some((marks, text))
}

/// Every line break, and the space around it, taken out.
fn drop_line_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, piece) in s.split('\n').enumerate() {
        if i > 0 {
            let kept = out.trim_end_matches(space).len();
            out.truncate(kept);
            out.push_str(piece.trim_start_matches(space));
        } else {
            out.push_str(piece);
        }
    }
    out
}

enum Inline {
    Bytes(Vec<u8>),
    TooLarge,
    Unreadable,
}

/// The bytes of a `data:` address (after `data:`), base64 or not.
fn inline_image(data: &str) -> Inline {
    let Some((header, body)) = data.split_once(',') else { return Inline::Unreadable };
    let base64 = header.to_ascii_lowercase().split(';').any(|p| p.trim() == "base64");
    let estimate = if base64 { body.len() / 4 * 3 } else { body.len() };
    if estimate > INLINE_IMAGE_BYTES {
        return Inline::TooLarge;
    }
    let bytes = if base64 { decode_base64(body) } else { Some(decode_percent(body)) };
    match bytes {
        Some(b) if b.len() > INLINE_IMAGE_BYTES => Inline::TooLarge,
        Some(b) if !b.is_empty() => Inline::Bytes(b),
        _ => Inline::Unreadable,
    }
}

/// Percent escapes read as the bytes they stand for; a `%` that starts no
/// escape stays as it is.
fn decode_percent(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = s.get(i + 1..i + 3).filter(|h| b[i] == b'%' && h.bytes().all(|c| c.is_ascii_hexdigit()));
        if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(byte);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// Standard base64, white space ignored and padding optional.
#[must_use]
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}

/// `text` split at its blank lines (lines of only white space count), each
/// paragraph's lines kept together.
fn paragraphs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in text.split('\n') {
        if trim(line).is_empty() {
            open = false;
        } else if open {
            let last = out.last_mut().expect("an open paragraph");
            last.push('\n');
            last.push_str(line);
        } else {
            out.push(line.to_string());
            open = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decodes() {
        assert_eq!(decode_base64("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("aGVs\nbG8").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("a*"), None);
    }

    #[test]
    fn styles_are_read_by_declaration() {
        assert!(sets_colour("color: red"));
        assert!(sets_colour("font-weight: bold; background-color:#ff0"));
        assert!(!sets_colour("border-color: red"));
        assert!(declares("font-weight: 700", "font-weight", &["bold", "700"]));
        assert!(!declares("font-weight: 400", "font-weight", &["bold", "700"]));
    }
}
