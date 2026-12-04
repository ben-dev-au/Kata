// SPDX-License-Identifier: AGPL-3.0-or-later
//! How hard a field's HTML is for the sanitiser, found by running the same
//! HTML parser over it with a tree that only counts.
//!
//! The parser follows the HTML standard, under which some HTML costs the
//! square of its length: a tag can make it walk every element still open,
//! formatting left open is reopened in every block after it, and text is
//! joined across tags it ignores. The sanitiser's writer (in `html5ever`)
//! then searches on from every `&` in a text to the next `<` or `>`.
//! Guessing all this from tag names misses cases, so the probe runs the
//! parser itself, the way the sanitiser does, into a tree shaped like the
//! sanitiser's, charging each step what it costs there. It feeds the HTML a
//! little at a time and stops as soon as the cost passes a budget, so a
//! heavy field costs the probe little more than the budget.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, ExpandedName, LocalName, ParseOpts, QualName, local_name, ns};

/// The most steps the parser may take building a field's tree (about 0.15 s
/// in the sanitiser).
const MAX_STEPS: u64 = 50_000_000;

/// What the parser's search of its formatting list costs for each element,
/// in steps: it copies and sorts attributes to compare tags of one name.
const SCAN_STEPS: usize = 16;

/// The most bytes the writer may search in a field (about 0.1 s).
const MAX_SEARCHED: u64 = 2_500_000_000;

/// HTML shorter than this is never heavy: at most about 340 tags, so the
/// worst the parser does with them (each walking every element open, or
/// formatting reopened in every block and moved before a table) is some
/// millions of steps.
const PROBE_FROM: usize = 1024;

/// HTML fed to the parser at once, between checks of the budget.
const CHUNK: usize = 1024;

/// The elements the parser keeps in its list of formatting in play.
const FORMATTING: [LocalName; 14] = [
    local_name!("a"),
    local_name!("b"),
    local_name!("big"),
    local_name!("code"),
    local_name!("em"),
    local_name!("font"),
    local_name!("i"),
    local_name!("nobr"),
    local_name!("s"),
    local_name!("small"),
    local_name!("strike"),
    local_name!("strong"),
    local_name!("tt"),
    local_name!("u"),
];

/// What the sanitiser would make of a field's HTML.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Verdict {
    Light,
    /// Its parser would be slow building the tree.
    SlowToParse,
    /// Its writer would be slow writing text out.
    SlowToWrite,
}

/// Judge how hard `html` is for the sanitiser.
pub(crate) fn judge(html: &str) -> Verdict {
    if html.len() < PROBE_FROM {
        return Verdict::Light;
    }
    let cost = Rc::new(Cost::default());
    // Node 0 is the document.
    let tree = Tree { nodes: RefCell::new(vec![Node::default()]), cost: Rc::clone(&cost) };
    // As the sanitiser parses: a fragment, inside a `div`.
    let mut parser = html5ever::parse_fragment(
        tree,
        ParseOpts::default(),
        QualName::new(None, ns!(html), local_name!("div")),
        vec![],
        false,
    );
    let mut rest = html;
    while !rest.is_empty() {
        let mut at = CHUNK.min(rest.len());
        while !rest.is_char_boundary(at) {
            at += 1;
        }
        let (chunk, after) = rest.split_at(at);
        parser.process(StrTendril::from_slice(chunk));
        let verdict = cost.verdict();
        if verdict != Verdict::Light {
            return verdict;
        }
        rest = after;
    }
    parser.finish();
    cost.verdict()
}

/// What building and writing the tree costs so far.
#[derive(Default)]
struct Cost {
    steps: Cell<u64>,
    searched: Cell<u64>,
}

impl Cost {
    fn step(&self, n: usize) {
        self.steps.set(self.steps.get().saturating_add(n as u64));
    }

    fn verdict(&self) -> Verdict {
        if self.searched.get() > MAX_SEARCHED {
            Verdict::SlowToWrite
        } else if self.steps.get() > MAX_STEPS {
            Verdict::SlowToParse
        } else {
            Verdict::Light
        }
    }

    /// Charge the writer's search through `text`, given `pending`, the
    /// bytes it escapes since the last byte it stops at. Return the new
    /// `pending`. At each escaped byte (`&`, or the first byte of U+0080 to
    /// U+00BF) the writer searches on to the next stop, so each byte costs
    /// one search step for every escaped byte before it since the last stop.
    fn search(&self, text: &[u8], stops: &[u8], mut pending: u64) -> u64 {
        let mut searched = 0u64;
        for b in text {
            if stops.contains(b) {
                pending = 0;
                continue;
            }
            searched = searched.saturating_add(pending);
            pending += u64::from(*b == b'&' || *b == 0xC2);
        }
        self.searched.set(self.searched.get().saturating_add(searched));
        pending
    }

    /// Charge writing attribute values, which stop at a quote too.
    fn attributes(&self, attrs: &[Attribute]) {
        for attr in attrs {
            self.search(attr.value.as_bytes(), b"\"<>", 0);
        }
        self.step(attrs.len());
    }
}

/// A node as the parser holds it: its place in `Tree::nodes`, and its name
/// (empty for a node that isn't an element).
struct Data {
    id: usize,
    name: QualName,
    integration_point: bool,
}

type Handle = Rc<Data>;

/// What the tree knows of a node.
#[derive(Default)]
struct Node {
    parent: Option<usize>,
    children: Vec<usize>,
    /// For a text: the escaped bytes since its last stop.
    text: Option<u64>,
    /// For a template: the fragment holding its contents.
    contents: Option<usize>,
    formatting: bool,
    /// Formatting elements from the root to here, this one included.
    formatting_above: usize,
}

/// A tree shaped like the sanitiser's, which joins text the same way, so
/// the writer's search is charged on the texts the sanitiser would write.
struct Tree {
    nodes: RefCell<Vec<Node>>,
    cost: Rc<Cost>,
}

impl Tree {
    fn add(&self, name: QualName, node: Node, integration_point: bool) -> Handle {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(node);
        self.cost.step(1);
        Rc::new(Data { id: nodes.len() - 1, name, integration_point })
    }

    fn unnamed() -> QualName {
        QualName::new(None, ns!(), local_name!(""))
    }

    /// Charge `text` as written at the end of `pending`'s text.
    fn text(&self, text: &str, pending: u64) -> u64 {
        self.cost.step(1);
        self.cost.search(text.as_bytes(), b"<>", pending)
    }

    /// Insert `child` into `parent` at `at`, joining text to a text just
    /// before, as the sanitiser's tree does.
    fn insert(&self, parent: usize, at: usize, child: NodeOrText<Handle>) {
        let mut nodes = self.nodes.borrow_mut();
        match child {
            NodeOrText::AppendText(text) => {
                let before = at.checked_sub(1).map(|i| nodes[parent].children[i]);
                if let Some(before) = before
                    && let Some(pending) = nodes[before].text
                {
                    nodes[before].text = Some(self.text(&text, pending));
                    return;
                }
                let pending = self.text(&text, 0);
                nodes.push(Node { parent: Some(parent), text: Some(pending), ..Node::default() });
                let id = nodes.len() - 1;
                nodes[parent].children.insert(at, id);
            }
            NodeOrText::AppendNode(node) => {
                let above = nodes[parent].formatting_above;
                let child = &mut nodes[node.id];
                child.parent = Some(parent);
                child.formatting_above = above + usize::from(child.formatting);
                if child.formatting {
                    // Before making formatting, the parser searches its list
                    // of formatting in play (without asking the tree). It has
                    // just reopened what a block closed, so all of it is
                    // open: the formatting above where it goes, at most.
                    self.cost.step(above.saturating_mul(SCAN_STEPS));
                }
                nodes[parent].children.insert(at, node.id);
            }
        }
    }

    /// Where `node` sits in its parent, charging the search for it.
    fn position(&self, node: usize) -> Option<(usize, usize)> {
        let nodes = self.nodes.borrow();
        let parent = nodes[node].parent?;
        let at = nodes[parent].children.iter().position(|&c| c == node)?;
        self.cost.step(at + 1);
        Some((parent, at))
    }
}

impl TreeSink for Tree {
    type Handle = Handle;
    type Output = ();
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) {}

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        Rc::new(Data { id: 0, name: Self::unnamed(), integration_point: false })
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        self.cost.step(1);
        target.name.expanded()
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        self.cost.attributes(&attrs);
        let formatting = name.ns == ns!(html) && FORMATTING.contains(&name.local);
        let contents = flags.template.then(|| self.add(Self::unnamed(), Node::default(), false).id);
        let node = Node { contents, formatting, ..Node::default() };
        self.add(name, node, flags.mathml_annotation_xml_integration_point)
    }

    fn create_comment(&self, _text: StrTendril) -> Handle {
        self.add(Self::unnamed(), Node::default(), false)
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Handle {
        self.add(Self::unnamed(), Node::default(), false)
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

    fn append_doctype_to_document(&self, _name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {
        self.cost.step(1);
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        self.cost.step(1);
        let id = self.nodes.borrow()[target.id].contents.unwrap_or(target.id);
        Rc::new(Data { id, name: Self::unnamed(), integration_point: false })
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        self.cost.step(1);
        x.id == y.id
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, new_node: NodeOrText<Handle>) {
        if let Some((parent, at)) = self.position(sibling.id) {
            self.insert(parent, at, new_node);
        }
    }

    fn add_attrs_if_missing(&self, _target: &Handle, attrs: Vec<Attribute>) {
        self.cost.attributes(&attrs);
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
        self.cost.step(moved.len());
        for &child in &moved {
            nodes[child].parent = Some(new_parent.id);
        }
        nodes[new_parent.id].children.extend(moved);
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &Handle) -> bool {
        handle.integration_point
    }
}
