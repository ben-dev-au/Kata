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
//! sanitiser's, charging each step what it costs there. Three costs never
//! reach the tree, so the probe counts them itself: the tokenizer comparing
//! each attribute with the others of its tag (counted before parsing), the
//! parser's searches of its list of formatting in play (followed tag by
//! tag), and the sanitiser's climb above each `selectedcontent` (counted
//! in the finished tree). It feeds the HTML a little at a time and stops
//! as soon as the cost passes a budget, so a heavy field costs the probe
//! little more than the budget.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use html5ever::tree_builder::{
    ElementFlags, NodeOrText, QuirksMode, TreeBuilder, TreeBuilderOpts, TreeSink, create_element,
};
use html5ever::{Attribute, ExpandedName, LocalName, QualName, TokenizerResult, local_name, ns};

/// The most steps the parser may take building a field's tree (about 0.15 s
/// in the sanitiser).
const MAX_STEPS: u64 = 50_000_000;

/// What the parser's search of its formatting list costs, in steps, for
/// each formatting element in play: little for one of another name; for
/// one of the same name it copies and sorts both tags' attributes.
const OTHER_NAME_STEPS: usize = 1;
const SAME_NAME_STEPS: usize = 16;
const ATTRIBUTE_STEPS: usize = 16;

/// What making a node costs the sanitiser, in steps: allocating it,
/// cleaning it and writing it out (about 0.5 microseconds).
const NODE_STEPS: usize = 64;

/// The tokenizer's comparisons of an attribute's name with an earlier one
/// of its tag, per step.
const CHECKS_PER_STEP: u64 = 4;

/// What the sanitiser's climb past one element above a `selectedcontent`
/// costs, in steps.
const CLIMB_STEPS: u64 = 4;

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

/// What the parser reports when an end tag leaves its formatting element
/// in play: one closes it, outside it, such as in a table.
const NOT_IN_SCOPE: &str = "Formatting element not in scope";

/// What the parser reports when it ignores a tag.
const UNEXPECTED: &str = "Unexpected token";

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
    // Before the tokenizer, which makes these comparisons before any tag
    // reaches the tree.
    cost.steps.set(attribute_checks(html.as_bytes()) / CHECKS_PER_STEP);
    if cost.verdict() != Verdict::Light {
        return cost.verdict();
    }
    // As the sanitiser parses: a fragment, inside a `div`.
    let tree = Tree::new(Rc::clone(&cost));
    let context = create_element(&tree, QualName::new(None, ns!(html), local_name!("div")), vec![]);
    let builder = TreeBuilder::new_for_fragment(tree, context, None, TreeBuilderOpts::default());
    let opts = TokenizerOpts {
        initial_state: Some(builder.tokenizer_state_for_context_elem(false)),
        ..TokenizerOpts::default()
    };
    let watch = Watch { builder, cost: Rc::clone(&cost), in_play: RefCell::default() };
    let tokenizer = Tokenizer::new(watch, opts);
    let input = BufferQueue::default();
    let mut rest = html;
    while !rest.is_empty() {
        let mut at = CHUNK.min(rest.len());
        while !rest.is_char_boundary(at) {
            at += 1;
        }
        let (chunk, after) = rest.split_at(at);
        input.push_back(StrTendril::from_slice(chunk));
        while !matches!(tokenizer.feed(&input), TokenizerResult::Done) {}
        let verdict = cost.verdict();
        if verdict != Verdict::Light {
            return verdict;
        }
        rest = after;
    }
    tokenizer.end();
    tokenizer.sink.builder.sink.charge_climbs();
    cost.verdict()
}

/// Where the tokenizer is inside a tag.
#[derive(Clone, Copy)]
enum Lex {
    Name,
    BeforeAttribute,
    Attribute,
    AfterAttribute,
    BeforeValue,
    DoubleQuoted,
    SingleQuoted,
    Unquoted,
    AfterQuoted,
    SelfClosing,
}

const LEX_STATES: usize = 10;

/// Where the tokenizer goes from `state` on byte `b`, as the HTML standard
/// says (`None` once the tag ends), and whether `b` starts an attribute.
fn lex(state: Lex, b: u8) -> (Option<Lex>, bool) {
    use Lex::{
        AfterAttribute, AfterQuoted, Attribute, BeforeAttribute, BeforeValue, DoubleQuoted, Name,
        SelfClosing, SingleQuoted, Unquoted,
    };
    // A carriage return reaches the tokenizer as a line feed.
    let space = matches!(b, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ');
    let next = match (state, b) {
        (_, b'>') if !matches!(state, DoubleQuoted | SingleQuoted) => None,
        (DoubleQuoted, b'"') | (SingleQuoted, b'\'') => Some(AfterQuoted),
        (DoubleQuoted | SingleQuoted, _) => Some(state),
        (Name | Attribute, _) if space => {
            Some(if matches!(state, Name) { BeforeAttribute } else { AfterAttribute })
        }
        (Name | BeforeAttribute | Attribute | AfterAttribute | AfterQuoted, b'/') => Some(SelfClosing),
        (Name, _) => Some(Name),
        (BeforeAttribute | AfterAttribute | BeforeValue, _) if space => Some(state),
        (Unquoted | AfterQuoted, _) if space => Some(BeforeAttribute),
        (Attribute | AfterAttribute, b'=') => Some(BeforeValue),
        (Attribute, _) => Some(Attribute),
        (BeforeValue, b'"') => Some(DoubleQuoted),
        (BeforeValue, b'\'') => Some(SingleQuoted),
        (BeforeValue | Unquoted, _) => Some(Unquoted),
        // Anything else starts an attribute, `=` included.
        (BeforeAttribute | AfterAttribute | AfterQuoted | SelfClosing, _) => return (Some(Attribute), true),
    };
    (next, false)
}

/// The comparisons the tokenizer makes between each attribute's name and
/// those before it in its tag. Which `<` start the tags the tokenizer sees
/// depends on the tree (text in a `style` holds none) and on quotes before
/// it, so a tag is lexed from every `<` before a letter: tags the tokenizer
/// never sees only add to the count. Tags lexed alike from a byte on go on
/// alike, so they are lexed as one group, keeping the count linear.
fn attribute_checks(html: &[u8]) -> u64 {
    const STATES: [Lex; LEX_STATES] = [
        Lex::Name,
        Lex::BeforeAttribute,
        Lex::Attribute,
        Lex::AfterAttribute,
        Lex::BeforeValue,
        Lex::DoubleQuoted,
        Lex::SingleQuoted,
        Lex::Unquoted,
        Lex::AfterQuoted,
        Lex::SelfClosing,
    ];
    // For each state: the tags in it, and their attributes so far, summed.
    let (mut tags, mut attributes) = ([0u64; LEX_STATES], [0u64; LEX_STATES]);
    let mut checks = 0u64;
    for (i, &b) in html.iter().enumerate() {
        let opens = b.is_ascii_alphabetic()
            && (i >= 1 && html[i - 1] == b'<' || i >= 2 && html[i - 2] == b'<' && html[i - 1] == b'/');
        if opens {
            tags[Lex::Name as usize] += 1;
        }
        if tags == [0; LEX_STATES] {
            continue;
        }
        let (mut next_tags, mut next_attributes) = ([0u64; LEX_STATES], [0u64; LEX_STATES]);
        for (s, &state) in STATES.iter().enumerate() {
            if tags[s] == 0 {
                continue;
            }
            let (next, starts) = lex(state, b);
            if starts {
                // Each tag compares the new name with every one before it.
                checks = checks.saturating_add(attributes[s]);
                attributes[s] = attributes[s].saturating_add(tags[s]);
            }
            if let Some(next) = next {
                next_tags[next as usize] += tags[s];
                next_attributes[next as usize] = next_attributes[next as usize].saturating_add(attributes[s]);
            }
        }
        (tags, attributes) = (next_tags, next_attributes);
    }
    checks
}

/// A formatting element in the parser's list of formatting in play.
struct Formatting {
    name: LocalName,
    attributes: usize,
    /// Its name and attributes in any order: the parser keeps at most
    /// three alike.
    key: u64,
}

impl Formatting {
    fn of(tag: &Tag) -> Self {
        let mut attributes: Vec<_> = tag.attrs.iter().map(|a| (&a.name.local, &a.value)).collect();
        attributes.sort_unstable();
        let mut hasher = DefaultHasher::new();
        tag.name.hash(&mut hasher);
        for (name, value) in attributes {
            name.hash(&mut hasher);
            value.as_bytes().hash(&mut hasher);
        }
        Self { name: tag.name.clone(), attributes: tag.attrs.len(), key: hasher.finish() }
    }
}

/// The parser's list of formatting in play, as far as its tags show. A
/// marker (an `object`, a table cell) hides what is before it from the
/// parser's searches. Markers are added as the parser adds them, and
/// cleared when an end tag clears them; one cleared some other way stays,
/// so searches here stop at it or later. The searches are charged for
/// every formatting element, past markers too, so neither error makes the
/// charge smaller than the parser's work.
#[derive(Default)]
struct InPlay {
    entries: Vec<Option<Formatting>>,
    formatting: usize,
}

impl InPlay {
    /// Where the parser's searches start: after the last marker.
    fn searched_from(&self) -> usize {
        self.entries.iter().rposition(Option::is_none).map_or(0, |i| i + 1)
    }

    /// The last formatting element named `name` the parser would find.
    fn find(&self, name: &LocalName) -> Option<usize> {
        let from = self.searched_from();
        self.entries[from..]
            .iter()
            .rposition(|e| e.as_ref().is_some_and(|f| f.name == *name))
            .map(|i| from + i)
    }

    fn remove(&mut self, at: usize) {
        if self.entries.remove(at).is_some() {
            self.formatting -= 1;
        }
    }

    fn push(&mut self, entry: Option<Formatting>) {
        self.formatting += usize::from(entry.is_some());
        self.entries.push(entry);
    }

    /// Remove everything after the last marker, and the marker.
    fn clear_to_marker(&mut self) {
        if let Some(at) = self.entries.iter().rposition(Option::is_none) {
            self.formatting -= self.entries[at..].iter().filter(|e| e.is_some()).count();
            self.entries.truncate(at);
        }
    }
}

/// The elements whose making adds a marker, and whose end tags clear one.
const MARKERS: [LocalName; 7] = [
    local_name!("applet"),
    local_name!("caption"),
    local_name!("marquee"),
    local_name!("object"),
    local_name!("td"),
    local_name!("template"),
    local_name!("th"),
];

/// The parser's tree builder, with each tag seen on its way in. The parser
/// searches its list of formatting in play, without asking the tree, before
/// it makes formatting and at each formatting end tag; this keeps the same
/// list, to charge the searches.
struct Watch {
    builder: TreeBuilder<Handle, Tree>,
    cost: Rc<Cost>,
    in_play: RefCell<InPlay>,
}

impl Watch {
    /// Charge and follow what the parser does with its list for a
    /// formatting start tag.
    fn opening(&self, tag: &Tag) {
        let mut in_play = self.in_play.borrow_mut();
        let new = Formatting::of(tag);
        // An `a` already in play is closed first, once found.
        if new.name == local_name!("a") {
            self.cost.step(in_play.formatting);
            if let Some(at) = in_play.find(&new.name) {
                in_play.remove(at);
            }
        }
        let from = in_play.searched_from();
        let (mut alike, mut first) = (0, None);
        for (i, f) in in_play.entries.iter().enumerate().filter_map(|(i, e)| Some((i, e.as_ref()?))) {
            if f.name == new.name {
                self.cost.step(SAME_NAME_STEPS + ATTRIBUTE_STEPS * (new.attributes + f.attributes));
                if i >= from && f.key == new.key {
                    alike += 1;
                    first.get_or_insert(i);
                }
            } else {
                self.cost.step(OTHER_NAME_STEPS);
            }
        }
        if let Some(first) = first.filter(|_| alike >= 3) {
            in_play.remove(first);
        }
        in_play.push(Some(new));
    }

    /// Charge and follow what the parser does with its list for a
    /// formatting end tag: it searches for the tag's name, once for each
    /// round of moving elements (each makes a copy of formatting).
    fn closing(&self, name: &LocalName, token: Token, line: u64) -> TokenSinkResult<Handle> {
        let tree = &self.builder.sink;
        let made = tree.formatting_made.get();
        tree.left_in_play.set(false);
        let result = self.forward(token, line);
        let copies = tree.formatting_made.get() - made;
        let mut in_play = self.in_play.borrow_mut();
        self.cost.step(in_play.formatting.saturating_mul(1 + copies));
        // Copied, it stays in play as the copy; outside it, it stays as is.
        if copies == 0
            && !tree.left_in_play.get()
            && let Some(at) = in_play.find(name)
        {
            in_play.remove(at);
        }
        result
    }

    /// Pass a token to the tree builder, following the markers it adds and
    /// the ones a marker element's end tag clears.
    fn forward(&self, token: Token, line: u64) -> TokenSinkResult<Handle> {
        let tree = &self.builder.sink;
        let clears =
            matches!(&token, Token::TagToken(t) if t.kind == TagKind::EndTag && MARKERS.contains(&t.name));
        let made = tree.markers_made.get();
        tree.unexpected.set(false);
        let result = self.builder.process_token(token, line);
        let mut in_play = self.in_play.borrow_mut();
        // An end tag the parser ignores reports itself.
        if clears && !tree.unexpected.get() {
            in_play.clear_to_marker();
        }
        for _ in made..tree.markers_made.get() {
            in_play.push(None);
        }
        result
    }
}

impl TokenSink for Watch {
    type Handle = Handle;

    fn process_token(&self, token: Token, line: u64) -> TokenSinkResult<Handle> {
        // Past the budget, the verdict is in: build nothing more.
        if self.cost.verdict() != Verdict::Light {
            return TokenSinkResult::Continue;
        }
        match &token {
            Token::TagToken(tag) if FORMATTING.contains(&tag.name) => {
                if tag.kind == TagKind::StartTag {
                    self.opening(tag);
                    self.forward(token, line)
                } else {
                    let name = tag.name.clone();
                    self.closing(&name, token, line)
                }
            }
            _ => self.forward(token, line),
        }
    }

    fn end(&self) {
        self.builder.end();
    }

    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.builder.adjusted_current_node_present_but_not_in_html_namespace()
    }
}

/// What building and writing the tree costs so far.
#[derive(Default)]
struct Cost {
    steps: Cell<u64>,
    searched: Cell<u64>,
}

impl Cost {
    /// Charge `n` steps of the parser's.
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
    /// A `selectedcontent`, which makes the sanitiser climb past every
    /// element above it.
    selected: bool,
}

/// A tree shaped like the sanitiser's, which joins text the same way, so
/// the writer's search is charged on the texts the sanitiser would write.
struct Tree {
    nodes: RefCell<Vec<Node>>,
    cost: Rc<Cost>,
    /// Formatting elements made so far.
    formatting_made: Cell<usize>,
    /// Elements made so far that add a marker to the formatting in play.
    markers_made: Cell<usize>,
    /// Whether the parser has reported a formatting end tag that leaves its
    /// element in play.
    left_in_play: Cell<bool>,
    /// Whether the parser has reported a tag it ignores.
    unexpected: Cell<bool>,
}

impl Tree {
    fn new(cost: Rc<Cost>) -> Self {
        // Node 0 is the document.
        let nodes = RefCell::new(vec![Node::default()]);
        Self {
            nodes,
            cost,
            formatting_made: Cell::new(0),
            markers_made: Cell::new(0),
            left_in_play: Cell::new(false),
            unexpected: Cell::new(false),
        }
    }

    /// Charge the sanitiser's climb from each `selectedcontent` past every
    /// element above it, in the tree as built.
    fn charge_climbs(&self) {
        let nodes = self.nodes.borrow();
        let mut climbed = 0u64;
        let mut stack = vec![(0, 0u64)];
        while let Some((id, depth)) = stack.pop() {
            let node = &nodes[id];
            if node.selected {
                climbed = climbed.saturating_add(depth);
            }
            stack.extend(node.children.iter().map(|&c| (c, depth + 1)));
        }
        self.cost.steps.set(self.cost.steps.get().saturating_add(climbed.saturating_mul(CLIMB_STEPS)));
    }

    fn add(&self, name: QualName, node: Node, integration_point: bool) -> Handle {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(node);
        self.cost.step(NODE_STEPS);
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
                self.cost.step(NODE_STEPS);
                nodes.push(Node { parent: Some(parent), text: Some(pending), ..Node::default() });
                let id = nodes.len() - 1;
                nodes[parent].children.insert(at, id);
            }
            NodeOrText::AppendNode(node) => {
                nodes[node.id].parent = Some(parent);
                nodes[parent].children.insert(at, node.id);
            }
        }
    }

    /// Find where `node` sits in its parent, charging the search for it.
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

    fn parse_error(&self, msg: Cow<'static, str>) {
        if msg == NOT_IN_SCOPE {
            self.left_in_play.set(true);
        } else if msg == UNEXPECTED {
            self.unexpected.set(true);
        }
    }

    fn get_document(&self) -> Handle {
        Rc::new(Data { id: 0, name: Self::unnamed(), integration_point: false })
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        self.cost.step(1);
        target.name.expanded()
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        self.cost.attributes(&attrs);
        if name.ns == ns!(html) && FORMATTING.contains(&name.local) {
            self.formatting_made.set(self.formatting_made.get() + 1);
        }
        if name.ns == ns!(html) && MARKERS.contains(&name.local) {
            self.markers_made.set(self.markers_made.get() + 1);
        }
        let selected = name.ns == ns!(html) && name.local == local_name!("selectedcontent");
        let contents = flags.template.then(|| self.add(Self::unnamed(), Node::default(), false).id);
        let node = Node { contents, selected, ..Node::default() };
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
