// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field's HTML as a small tree, built by html5ever's own tree builder
//! so it parses exactly as a browser does (tables gain their `tbody`, an
//! unclosed `p` closes where a browser closes it). Read only once built.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, ExpandedName, ParseOpts, QualName, ns, parse_document};

use super::walk::is_dropped;

pub(crate) type Id = usize;

#[derive(Debug)]
pub(crate) enum Kind {
    Document,
    /// An element: its lower-case name, whether it is HTML's (not from SVG
    /// or `MathML`), and its attributes in order.
    Element {
        name: String,
        html: bool,
        attrs: Vec<(String, String)>,
    },
    Text(String),
    /// Comments and the like: never shown.
    Other,
}

#[derive(Debug)]
pub(crate) struct Node {
    pub(crate) parent: Option<Id>,
    pub(crate) children: Vec<Id>,
    pub(crate) kind: Kind,
    /// A `template`'s contents, kept apart as the standard says.
    contents: Option<Id>,
}

/// A parsed document.
#[derive(Debug)]
pub(crate) struct Dom {
    nodes: Vec<Node>,
}

/// The most steps the tree may take building one field: about 50 ms.
pub(crate) const STEP_BUDGET: u64 = 4_000_000;

/// How much HTML the parser is given between checks of the budget.
const PIECE_BYTES: usize = 4 * 1024;

/// The most attributes one tag may have: the parser compares each with
/// those before it in the tag, before the tree sees any.
const MAX_ATTRIBUTES: usize = 1_000;

/// Where the tokenizer can be inside a tag, by the standard's states.
#[derive(Clone, Copy)]
enum InTag {
    Name,
    BeforeAttribute,
    Attribute,
    AfterAttribute,
    BeforeValue,
    DoubleQuoted,
    SingleQuoted,
    Unquoted,
    AfterValue,
    SelfClosing,
}

const IN_TAG: usize = 10;

/// The state after `c`, with the attributes begun so far; `None` where
/// the tag ends.
fn in_tag(at: InTag, c: u8, count: usize) -> Option<(InTag, usize)> {
    let space = matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c');
    Some(match (at, c) {
        (InTag::DoubleQuoted, b'"') | (InTag::SingleQuoted, b'\'') => (InTag::AfterValue, count),
        (InTag::DoubleQuoted | InTag::SingleQuoted, _) => (at, count),
        (_, b'>') => return None,
        (InTag::BeforeValue, b'"') => (InTag::DoubleQuoted, count),
        (InTag::BeforeValue, b'\'') => (InTag::SingleQuoted, count),
        (InTag::BeforeValue, _) if space => (at, count),
        (InTag::BeforeValue, _) => (InTag::Unquoted, count),
        (InTag::Unquoted, _) if space => (InTag::BeforeAttribute, count),
        (InTag::Unquoted, _) => (at, count),
        (InTag::AfterValue | InTag::SelfClosing, _) => return in_tag(InTag::BeforeAttribute, c, count),
        (_, b'/') => (InTag::SelfClosing, count),
        (InTag::Attribute | InTag::AfterAttribute, b'=') => (InTag::BeforeValue, count),
        (InTag::Name, _) if space => (InTag::BeforeAttribute, count),
        (InTag::Attribute, _) if space => (InTag::AfterAttribute, count),
        (InTag::Name | InTag::Attribute, _) => (at, count),
        (InTag::BeforeAttribute | InTag::AfterAttribute, _) if space => (at, count),
        (InTag::BeforeAttribute | InTag::AfterAttribute, _) => (InTag::Attribute, count + 1),
    })
}

/// The most attributes any tag in `html` may have, counted as the
/// tokenizer reads a tag. Every `<` that could open one (a start or an
/// end tag) is followed from there whatever came before it, so neither a
/// comment, a script nor a stray quote hides a tag from the count; text
/// that only looks like a tag may count too.
fn most_attributes(html: &str) -> usize {
    let b = html.as_bytes();
    // In each state, the most attributes of any tag the scan may be in.
    let mut live: [Option<usize>; IN_TAG] = [None; IN_TAG];
    let mut most = 0;
    for (i, &c) in b.iter().enumerate() {
        let opens = c.is_ascii_alphabetic() && (b[..i].ends_with(b"<") || b[..i].ends_with(b"</"));
        if opens {
            live[InTag::Name as usize] = live[InTag::Name as usize].max(Some(0));
        } else if live.iter().all(Option::is_none) {
            continue;
        }
        let mut next: [Option<usize>; IN_TAG] = [None; IN_TAG];
        for (at, count) in STATES.iter().zip(live) {
            let Some(count) = count else { continue };
            match in_tag(*at, c, count) {
                Some((to, count)) => next[to as usize] = next[to as usize].max(Some(count)),
                None => most = most.max(count),
            }
        }
        live = next;
    }
    live.into_iter().flatten().fold(most, usize::max)
}

/// The states in order, as `live` holds them.
const STATES: [InTag; IN_TAG] = [
    InTag::Name,
    InTag::BeforeAttribute,
    InTag::Attribute,
    InTag::AfterAttribute,
    InTag::BeforeValue,
    InTag::DoubleQuoted,
    InTag::SingleQuoted,
    InTag::Unquoted,
    InTag::AfterValue,
    InTag::SelfClosing,
];

/// Elements that never hold anything.
const VOID: [&str; 13] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];

impl Dom {
    /// `html` as a browser parses `<body>` + html (with no doctype, so in
    /// quirks mode, as the prototype parsed it); `None` when that would cost
    /// more than [`STEP_BUDGET`]. Some HTML costs the parser the square of
    /// its length (each tag searching every element still open, or its own
    /// attributes for each new one), so a field's HTML is fed a piece at a
    /// time, counting the tree's steps, and given up once past the budget.
    pub(crate) fn parse(html: &str) -> Option<Dom> {
        if most_attributes(html) > MAX_ATTRIBUTES {
            return None;
        }
        let steps = Rc::new(Cell::new(0u64));
        let sink = Builder {
            nodes: RefCell::new(vec![Node {
                parent: None,
                children: Vec::new(),
                kind: Kind::Document,
                contents: None,
            }]),
            steps: Rc::clone(&steps),
        };
        let mut parser = parse_document(sink, ParseOpts::default());
        let whole = format!("<body>{html}</body>");
        let mut rest = whole.as_str();
        while !rest.is_empty() {
            let mut cut = rest.len().min(PIECE_BYTES);
            while !rest.is_char_boundary(cut) {
                cut += 1;
            }
            parser.process(StrTendril::from(&rest[..cut]));
            rest = &rest[cut..];
            if steps.get() > STEP_BUDGET {
                return None;
            }
        }
        let dom = parser.finish();
        (steps.get() <= STEP_BUDGET).then_some(dom)
    }

    pub(crate) fn node(&self, id: Id) -> &Node {
        &self.nodes[id]
    }

    /// The `body` element.
    pub(crate) fn body(&self) -> Id {
        self.descendants(0).into_iter().find(|&id| self.tag(id) == Some("body")).unwrap_or(0)
    }

    /// An HTML element's lower-case name; `None` for anything else.
    pub(crate) fn tag(&self, id: Id) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, html: true, .. } => Some(name),
            _ => None,
        }
    }

    /// Any element's name, HTML's or not.
    pub(crate) fn any_tag(&self, id: Id) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub(crate) fn text(&self, id: Id) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Text(t) => Some(t),
            _ => None,
        }
    }

    pub(crate) fn attr(&self, id: Id, name: &str) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { attrs, .. } => attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    pub(crate) fn has_attr(&self, id: Id, name: &str) -> bool {
        self.attr(id, name).is_some()
    }

    pub(crate) fn children(&self, id: Id) -> &[Id] {
        &self.nodes[id].children
    }

    /// Element children only.
    pub(crate) fn elements(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        self.nodes[id]
            .children
            .iter()
            .copied()
            .filter(|&c| matches!(self.nodes[c].kind, Kind::Element { .. }))
    }

    /// Every node below `id`, in document order, without recursion.
    pub(crate) fn descendants(&self, id: Id) -> Vec<Id> {
        let mut out = Vec::new();
        let mut stack: Vec<Id> = self.nodes[id].children.iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.nodes[n].children.iter().rev().copied());
        }
        out
    }

    /// The text below `id`, each `br` read as a line break when `breaks`,
    /// without that of elements never shown.
    pub(crate) fn text_content(&self, id: Id, breaks: bool) -> String {
        let mut out = String::new();
        let mut stack: Vec<Id> = self.nodes[id].children.iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            match &self.nodes[n].kind {
                Kind::Text(t) => out.push_str(t),
                Kind::Element { name, .. } if is_dropped(name) => continue,
                Kind::Element { name, html: true, .. } if breaks && name == "br" => out.push('\n'),
                _ => {}
            }
            stack.extend(self.nodes[n].children.iter().rev().copied());
        }
        out
    }

    /// The text below `id` as the lines it shows on: each `br` ends one,
    /// and so does each edge of an element `block` picks. A table's cells
    /// are a space apart.
    pub(crate) fn text_lines(&self, id: Id, block: impl Fn(&str) -> bool) -> String {
        let mut out = String::new();
        // An edge was passed since the last text; a `br` just before one
        // has ended the line already.
        let (mut edge, mut broke) = (false, false);
        // Each step either opens a node or closes an element.
        let mut stack: Vec<(Id, bool)> = self.children(id).iter().rev().map(|&n| (n, false)).collect();
        while let Some((n, closing)) = stack.pop() {
            let line = |out: &mut String, edge: &mut bool| {
                if std::mem::take(edge) && !out.is_empty() {
                    out.push('\n');
                }
            };
            match &self.nodes[n].kind {
                Kind::Text(t) => {
                    line(&mut out, &mut edge);
                    out.push_str(t);
                    broke = false;
                }
                Kind::Element { name, html: true, .. } if name == "br" => {
                    line(&mut out, &mut edge);
                    out.push('\n');
                    broke = true;
                }
                Kind::Element { name, .. } if is_dropped(name) => {}
                Kind::Element { name, html, .. } => {
                    edge |= *html && block(name) && !broke;
                    let cell = *html && matches!(name.as_str(), "td" | "th");
                    if cell && !closing && !edge && !out.is_empty() && !out.ends_with('\n') {
                        out.push(' ');
                    }
                    if !closing {
                        stack.push((n, true));
                        stack.extend(self.nodes[n].children.iter().rev().map(|&n| (n, false)));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The element as HTML, keeping only the attributes `keep` allows
    /// (asked with whether the element is `id` itself) and leaving out the
    /// elements `drop` names, with text escaped as a browser writes it.
    pub(crate) fn outer_html(
        &self,
        id: Id,
        keep: &dyn Fn(bool, &str) -> bool,
        drop: &dyn Fn(&str) -> bool,
        sources: &HashMap<Id, Option<String>>,
    ) -> String {
        let mut out = String::new();
        // Each step either opens a node or closes an element; and whether it
        // is in a `<pre>`, whose line breaks show.
        let mut stack = vec![(id, false, false)];
        while let Some((n, closing, pre)) = stack.pop() {
            match &self.nodes[n].kind {
                Kind::Element { name, attrs, html } => {
                    if closing {
                        out.push_str("</");
                        out.push_str(name);
                        out.push('>');
                        continue;
                    }
                    if *html && n != id && drop(name) {
                        continue;
                    }
                    // An element whose source is set here: left out with
                    // none, else pointing at what it's given.
                    let source = sources.get(&n);
                    if source.is_some_and(Option::is_none) {
                        continue;
                    }
                    out.push('<');
                    out.push_str(name);
                    for (k, v) in attrs.iter().filter(|(k, _)| keep(n == id, k)) {
                        let v = match source {
                            Some(Some(src)) if k == "src" => src.as_str(),
                            _ => v.as_str(),
                        };
                        out.push(' ');
                        out.push_str(k);
                        out.push_str("=\"");
                        escape(v, true, &mut out);
                        out.push('"');
                    }
                    out.push('>');
                    if *html && VOID.contains(&name.as_str()) {
                        continue;
                    }
                    stack.push((n, true, pre));
                    let pre = pre || (*html && name == "pre");
                    stack.extend(self.nodes[n].children.iter().rev().map(|&c| (c, false, pre)));
                }
                Kind::Text(t) if pre => {
                    for (i, line) in t.split('\n').enumerate() {
                        out.push_str(if i > 0 { "<br>" } else { "" });
                        escape(line, false, &mut out);
                    }
                }
                Kind::Text(t) => escape(t, false, &mut out),
                _ => {}
            }
        }
        out
    }
}

/// Escapes text or an attribute's value as browsers serialise them.
fn escape(s: &str, attribute: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attribute => out.push_str("&quot;"),
            '<' if !attribute => out.push_str("&lt;"),
            '>' if !attribute => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

/// A node as the tree builder holds it: its place and, for an element,
/// its name (which the builder asks for often).
#[derive(Debug)]
struct HandleData {
    id: Id,
    name: QualName,
}

type Handle = Rc<HandleData>;

struct Builder {
    nodes: RefCell<Vec<Node>>,
    /// The steps taken so far, read between pieces of the HTML.
    steps: Rc<Cell<u64>>,
}

impl Builder {
    fn unnamed() -> QualName {
        QualName::new(None, ns!(), html5ever::LocalName::from(""))
    }

    fn step(&self, n: usize) {
        self.steps.set(self.steps.get().saturating_add(n as u64));
    }

    fn add(&self, name: QualName, kind: Kind, contents: Option<Id>) -> Handle {
        self.step(1);
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(Node { parent: None, children: Vec::new(), kind, contents });
        Rc::new(HandleData { id: nodes.len() - 1, name })
    }

    /// Puts `child` into `parent` at `at`, joining text to a text just before.
    fn insert(&self, parent: Id, at: usize, child: NodeOrText<Handle>) {
        self.step(1);
        let mut nodes = self.nodes.borrow_mut();
        match child {
            NodeOrText::AppendText(text) => {
                if let Some(before) = at.checked_sub(1).map(|i| nodes[parent].children[i])
                    && let Kind::Text(t) = &mut nodes[before].kind
                {
                    t.push_str(&text);
                    return;
                }
                nodes.push(Node {
                    parent: Some(parent),
                    children: Vec::new(),
                    kind: Kind::Text(text.to_string()),
                    contents: None,
                });
                let id = nodes.len() - 1;
                nodes[parent].children.insert(at, id);
            }
            NodeOrText::AppendNode(node) => {
                nodes[node.id].parent = Some(parent);
                nodes[parent].children.insert(at, node.id);
            }
        }
    }

    fn position(&self, node: Id) -> Option<(Id, usize)> {
        let nodes = self.nodes.borrow();
        let parent = nodes[node].parent?;
        let at = nodes[parent].children.iter().position(|&c| c == node)?;
        self.step(at + 1);
        Some((parent, at))
    }
}

impl TreeSink for Builder {
    type Handle = Handle;
    type Output = Dom;
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) -> Dom {
        Dom { nodes: self.nodes.into_inner() }
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        Rc::new(HandleData { id: 0, name: Self::unnamed() })
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        self.step(1);
        target.name.expanded()
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let contents = flags.template.then(|| self.add(Self::unnamed(), Kind::Other, None).id);
        let kind = Kind::Element {
            name: name.local.to_string(),
            html: name.ns == ns!(html),
            attrs: attrs.iter().map(|a| (a.name.local.to_string(), a.value.to_string())).collect(),
        };
        self.add(name, kind, contents)
    }

    fn create_comment(&self, _text: StrTendril) -> Handle {
        self.add(Self::unnamed(), Kind::Other, None)
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Handle {
        self.add(Self::unnamed(), Kind::Other, None)
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        let at = self.nodes.borrow()[parent.id].children.len();
        self.insert(parent.id, at, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        if self.nodes.borrow()[element.id].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {}

    fn get_template_contents(&self, target: &Handle) -> Handle {
        let id = self.nodes.borrow()[target.id].contents.unwrap_or(target.id);
        Rc::new(HandleData { id, name: Self::unnamed() })
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        x.id == y.id
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, new_node: NodeOrText<Handle>) {
        if let Some((parent, at)) = self.position(sibling.id) {
            self.insert(parent, at, new_node);
        }
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        let mut nodes = self.nodes.borrow_mut();
        if let Kind::Element { attrs: have, .. } = &mut nodes[target.id].kind {
            for a in attrs {
                let name = a.name.local.to_string();
                self.steps.set(self.steps.get().saturating_add(have.len() as u64 + 1));
                if !have.iter().any(|(n, _)| *n == name) {
                    have.push((name, a.value.to_string()));
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        if let Some((parent, at)) = self.position(target.id) {
            let mut nodes = self.nodes.borrow_mut();
            nodes[parent].children.remove(at);
            nodes[target.id].parent = None;
        }
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let mut nodes = self.nodes.borrow_mut();
        let moved = std::mem::take(&mut nodes[node.id].children);
        self.step(moved.len() + 1);
        for &c in &moved {
            nodes[c].parent = Some(new_parent.id);
        }
        nodes[new_parent.id].children.extend(moved);
    }
}
