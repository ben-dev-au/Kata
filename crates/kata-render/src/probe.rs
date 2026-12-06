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
//! sanitiser's, charging each step what it costs there. Some costs never
//! reach the tree as steps, so the probe counts them itself: the tokenizer
//! comparing each attribute with the others of its tag (counted before
//! parsing); the parser's searches of what it holds (its open elements and
//! its list of formatting in play) at each formatting tag, charged by
//! what it holds, read from the parser itself; the moves of a tag that lets
//! go of formatting out of order over a deep stack, each element let go of
//! moving every one above it, judged before the tag runs when they could
//! cost the whole budget; attributes copied each time
//! formatting is reopened, by their length; attributes merged into the
//! root, whose names the tree copies on every merge; and the
//! sanitiser's climb above each `selectedcontent` (counted in the finished
//! tree). It feeds the HTML a little at a time and stops as soon as either
//! budget is passed, so a heavy field costs the probe little more than the
//! budget.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use html5ever::tree_builder::{
    ElementFlags, NodeOrText, QuirksMode, Tracer, TreeBuilder, TreeBuilderOpts, TreeSink, create_element,
};
use html5ever::{Attribute, ExpandedName, LocalName, QualName, TokenizerResult, local_name, ns};

use crate::clock::{Deadline, RenderClock};

/// The most steps the parser may take building a field's tree (about 0.15 s
/// in the sanitiser).
const MAX_STEPS: u64 = 50_000_000;

/// What the parser's search of what it holds costs, in steps, for each
/// element: little for one of another name; before making formatting, for
/// one of the same name it copies and sorts both tags' attributes.
const OTHER_NAME_STEPS: usize = 1;
const SAME_NAME_STEPS: usize = 16;
const ATTRIBUTE_STEPS: usize = 16;

/// What making a node costs the sanitiser, in steps: allocating it,
/// cleaning it and writing it out (about 0.5 microseconds).
const NODE_STEPS: usize = 64;

/// What an attribute of an element made costs, in steps, besides a step a
/// byte of its value: copied (twice for each copy of reopened formatting),
/// then cleaned.
const ATTRIBUTE_COPY_STEPS: usize = 12;

/// What merging attributes into the root costs the sanitiser's tree, in
/// steps, for each name the root already has: it copies every one into a
/// new set (about 40 nanoseconds a name).
const MERGE_NAME_STEPS: usize = 16;

/// Elements moved down the parser's open elements per step (about 0.2
/// nanoseconds each: a pointer copied).
const MOVES_PER_STEP: usize = 16;

/// `MAX_STEPS` as a count of elements' work.
#[allow(clippy::cast_possible_truncation)]
const MAX_STEPS_USIZE: usize = MAX_STEPS as usize;

/// The tokenizer's comparisons of an attribute's name with an earlier one
/// of its tag, per step.
const CHECKS_PER_STEP: u64 = 4;

/// What the sanitiser's climb past one element above a `selectedcontent`
/// costs, in steps.
const CLIMB_STEPS: u64 = 4;

/// The most bytes the writer may search in a field (about 0.1 s). Drop
/// this charge once html5ever ships a fix for its issue 810.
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
    /// It passed the probe's share of the time limit while being judged.
    TooLong,
}

/// Judge how hard `html` is for the sanitiser.
pub(crate) fn judge(html: &str, clock: Option<&dyn RenderClock>) -> Verdict {
    if html.len() < PROBE_FROM {
        return Verdict::Light;
    }
    let deadline = Deadline::start(clock);
    let cost = Rc::new(Cost::default());
    // Before the tokenizer, which makes these comparisons before any tag
    // reaches the tree.
    cost.steps.set(attribute_checks(html.as_bytes()) / CHECKS_PER_STEP);
    if cost.verdict() != Verdict::Light {
        return cost.verdict();
    }
    let tokenizer = tokenizer(&cost);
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
        if deadline.passed() {
            return Verdict::TooLong;
        }
        rest = after;
    }
    tokenizer.end();
    tokenizer.sink.builder.sink.charge_climbs();
    // Time can run out while the tree is finished, too. Work found too
    // much stays the verdict: rendering it again could never pass.
    match cost.verdict() {
        Verdict::Light if deadline.passed() => Verdict::TooLong,
        verdict => verdict,
    }
}

/// A tokenizer feeding a counting tree, as the sanitiser parses: a
/// fragment, inside a `div`.
fn tokenizer(cost: &Rc<Cost>) -> Tokenizer<Watch> {
    let tree = Tree::new(Rc::clone(cost));
    let context = create_element(&tree, QualName::new(None, ns!(html), local_name!("div")), vec![]);
    let builder = TreeBuilder::new_for_fragment(tree, context, None, TreeBuilderOpts::default());
    let opts = TokenizerOpts {
        initial_state: Some(builder.tokenizer_state_for_context_elem(false)),
        ..TokenizerOpts::default()
    };
    let watch = Watch { builder, cost: Rc::clone(cost), searches: Cell::new(0) };
    Tokenizer::new(watch, opts)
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

/// Return where the tokenizer goes from `state` on byte `b`, as the HTML
/// standard says (`None` once the tag ends), and whether `b` starts an
/// attribute.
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
        // After a stray `/`, the tokenizer goes back to before a name, so a
        // space there starts nothing.
        (Unquoted | AfterQuoted | SelfClosing, _) if space => Some(BeforeAttribute),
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

/// Count, at most, the comparisons the tokenizer makes between each
/// attribute's name and those before it in its tag. Which `<` start the
/// tags the tokenizer sees depends on the tree (text in a `style` holds
/// none) and on quotes before it, so a tag is lexed from every `<` before a
/// letter. Tags lexed alike from a byte on go on alike, so they are lexed
/// as one group, keeping the count linear. The tokenizer is inside one tag
/// at a time, so each attribute is charged as in the group's tag with the
/// most attributes, not in every tag of the group.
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
    // For each state: the tags in it, and the most attributes one has so far.
    let (mut tags, mut most) = ([0u64; LEX_STATES], [0u64; LEX_STATES]);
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
        let (mut next_tags, mut next_most) = ([0u64; LEX_STATES], [0u64; LEX_STATES]);
        for (s, &state) in STATES.iter().enumerate() {
            if tags[s] == 0 {
                continue;
            }
            let (next, starts) = lex(state, b);
            if starts {
                // The new name is compared with every one before it.
                checks = checks.saturating_add(most[s]);
                most[s] += 1;
            }
            if let Some(next) = next {
                next_tags[next as usize] += tags[s];
                next_most[next as usize] = next_most[next as usize].max(most[s]);
            }
        }
        (tags, most) = (next_tags, next_most);
    }
    checks
}

/// The parser's tree builder, with each formatting tag seen on its way in.
/// Before making formatting, and at each formatting end tag, the parser
/// searches its list of formatting in play without asking the tree, once
/// more for each round of moving elements at an end tag, and once more when
/// a start tag reopens formatting. The list can be read only by walking
/// every element the parser holds, open elements first, so each search is
/// charged by all of them, which pays for the walk too: before an end tag,
/// and after a start tag, by when the parser has reopened all the formatting
/// it compares the new element with. The list's markers (an `object`, a
/// table cell) can't be read this way, and aren't charged.
struct Watch {
    builder: TreeBuilder<Handle, Tree>,
    cost: Rc<Cost>,
    /// Searches charged so far, numbering each.
    searches: Cell<u64>,
}

impl Watch {
    /// Charge and pass on a formatting tag.
    fn formatting(&self, tag: &Tag, token: Token, line: u64) -> TokenSinkResult<Handle> {
        let start = tag.kind == TagKind::StartTag;
        let tree = &self.builder.sink;
        let made = tree.formatting_made.get();
        let before = (!start).then(|| self.search(tag));
        // An `<a>` or `<nobr>` start tag first lets go of an open one, as an
        // end tag does.
        let adopts = start && matches!(tag.name, local_name!("a") | local_name!("nobr"));
        // Such a start tag's count is a walk no search pays for: charged. An
        // end tag's count after it is no longer than the search before it,
        // charged for its walk, and is left uncharged, so pastes holding
        // many open elements stay HTML.
        let held = before.map(|(_, held)| held).or_else(|| {
            adopts.then(|| {
                let held = self.held();
                self.cost.step(held);
                held
            })
        });
        // One tag letting go of all it holds could cost more than the whole
        // budget by itself: judge it before it runs.
        if let Some(held) = held
            && held.saturating_mul(held) / (2 * MOVES_PER_STEP) > MAX_STEPS_USIZE
        {
            self.cost.step(held.saturating_mul(held) / (2 * MOVES_PER_STEP));
            return TokenSinkResult::Continue;
        }
        let result = self.builder.process_token(token, line);
        // A start tag's search comes after it, and counts what's left.
        let after = start.then(|| self.search(tag));
        if let Some(held) = held {
            let left = after.map_or_else(|| self.held(), |(_, left)| left);
            // A start tag's own element is open and in the list too.
            self.charge_shifts(held + if adopts { 2 } else { 0 }, left);
        }
        // Every round of moving elements makes a copy of formatting, after a
        // search of its own; a start tag makes its own element, and reopens
        // formatting after one search of the list in all.
        let copies = (tree.formatting_made.get() - made).saturating_sub(usize::from(start));
        let searches = if start { 1 + copies.min(1) } else { 1 + copies };
        let (steps, _) = before.or(after).unwrap_or_default();
        self.cost.step(steps.saturating_mul(searches));
        result
    }

    /// Charge a tag that let go of many of the `held` elements, `left` of
    /// them still held after it (an end tag, or an `<a>` or `<nobr>` start
    /// tag letting go of an open one): the parser takes each out of its open
    /// elements one by one, moving every element above it down. A tag
    /// closing its own formatting lets go of one or two, at no charge; one
    /// closing out of order over a deep stack can let go of thousands, the
    /// square of them in moves, all in one tag, where no check between
    /// chunks can stop it.
    fn charge_shifts(&self, held: usize, left: usize) {
        let gone = held.saturating_sub(left).saturating_sub(2);
        self.cost.step(gone.saturating_mul(held) / MOVES_PER_STEP);
    }

    /// Return how many elements the parser holds, open and in the list of
    /// formatting.
    fn held(&self) -> usize {
        let count = Count(Cell::new(0));
        self.builder.trace_handles(&count);
        count.0.get()
    }

    /// Return the cost of one search of what the parser holds for `tag`,
    /// and how many elements it holds.
    fn search(&self, tag: &Tag) -> (usize, usize) {
        self.searches.set(self.searches.get() + 1);
        let search = Search {
            name: &tag.name,
            attributes: tag.attrs.len(),
            compare: tag.kind == TagKind::StartTag,
            number: self.searches.get(),
            steps: Cell::new(0),
            held: Cell::new(0),
        };
        self.builder.trace_handles(&search);
        (search.steps.get(), search.held.get())
    }
}

/// Counts what the parser holds.
struct Count(Cell<usize>);

impl Tracer for Count {
    type Handle = Handle;

    fn trace_handle(&self, _: &Handle) {
        self.0.set(self.0.get() + 1);
    }
}

/// The cost of one search of what the parser holds, for a tag named `name`
/// with `attributes` attributes.
struct Search<'a> {
    name: &'a LocalName,
    attributes: usize,
    /// Whether formatting of the same name compares attributes, as before
    /// making formatting.
    compare: bool,
    /// This search's number, marked on each element it meets. One met again
    /// is both open and in the list, where its attributes are compared.
    number: u64,
    steps: Cell<usize>,
    /// Elements met.
    held: Cell<usize>,
}

impl Tracer for Search<'_> {
    type Handle = Handle;

    fn trace_handle(&self, node: &Handle) {
        let alike = self.compare && node.name.ns == ns!(html) && node.name.local == *self.name;
        self.held.set(self.held.get() + 1);
        let again = node.met.replace(self.number) == self.number;
        let compared = alike && again;
        let steps = if compared {
            SAME_NAME_STEPS + ATTRIBUTE_STEPS * (self.attributes + node.attributes)
        } else {
            OTHER_NAME_STEPS
        };
        self.steps.set(self.steps.get().saturating_add(steps));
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
                let tag = tag.clone();
                self.formatting(&tag, token, line)
            }
            _ => self.builder.process_token(token, line),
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

    /// Charge an element's attributes: copying and cleaning each, by its
    /// length, and the writer's search of its value, which stops at a quote
    /// too.
    fn attributes(&self, attrs: &[Attribute]) {
        let mut steps = 0usize;
        for attr in attrs {
            let value = attr.value.as_bytes();
            self.search(value, b"\"<>", 0);
            steps = steps.saturating_add(ATTRIBUTE_COPY_STEPS).saturating_add(value.len());
        }
        self.step(steps);
    }
}

/// A node as the parser holds it: its place in `Tree::nodes`, its name
/// (empty for a node that isn't an element), and the attributes it was made
/// with.
struct Data {
    id: usize,
    name: QualName,
    attributes: usize,
    integration_point: bool,
    /// The last search of what the parser holds that met it.
    met: Cell<u64>,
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
    /// The attributes it has, counting those merged in since it was made.
    attributes: usize,
    /// For the root, which the parser merges attributes into: the names of
    /// its attributes. (A fragment's parser never merges into its body.)
    names: Option<HashSet<QualName>>,
}

/// A tree shaped like the sanitiser's, which joins text the same way, so
/// the writer's search is charged on the texts the sanitiser would write.
struct Tree {
    nodes: RefCell<Vec<Node>>,
    cost: Rc<Cost>,
    /// Formatting elements made so far.
    formatting_made: Cell<usize>,
}

impl Tree {
    fn new(cost: Rc<Cost>) -> Self {
        // Node 0 is the document.
        let nodes = RefCell::new(vec![Node::default()]);
        Self { nodes, cost, formatting_made: Cell::new(0) }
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
        let attributes = node.attributes;
        nodes.push(node);
        self.cost.step(NODE_STEPS);
        Rc::new(Data { id: nodes.len() - 1, name, attributes, integration_point, met: Cell::new(0) })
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

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        Rc::new(Data {
            id: 0,
            name: Self::unnamed(),
            attributes: 0,
            integration_point: false,
            met: Cell::new(0),
        })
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
        let selected = name.ns == ns!(html) && name.local == local_name!("selectedcontent");
        let contents = flags.template.then(|| self.add(Self::unnamed(), Node::default(), false).id);
        let root = name.ns == ns!(html) && name.local == local_name!("html");
        let names = root.then(|| attrs.iter().map(|a| a.name.clone()).collect());
        let node = Node { contents, selected, attributes: attrs.len(), names, ..Node::default() };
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
        Rc::new(Data {
            id,
            name: Self::unnamed(),
            attributes: 0,
            integration_point: false,
            met: Cell::new(0),
        })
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

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        // The sanitiser's tree copies the names already there, every time.
        let mut nodes = self.nodes.borrow_mut();
        let node = &mut nodes[target.id];
        self.cost.step(node.attributes.saturating_mul(MERGE_NAME_STEPS));
        // Only names it hasn't got are added.
        let names = node.names.get_or_insert_with(HashSet::new);
        let added: Vec<Attribute> = attrs.into_iter().filter(|a| names.insert(a.name.clone())).collect();
        node.attributes += added.len();
        self.cost.attributes(&added);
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

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Feed `html` to `tokenizer` whole, and return how many elements its
    /// parser then holds.
    fn feed(tokenizer: &Tokenizer<Watch>, html: &str) -> usize {
        let input = BufferQueue::default();
        input.push_back(StrTendril::from_slice(html));
        while !matches!(tokenizer.feed(&input), TokenizerResult::Done) {}
        let count = Count(Cell::new(0));
        tokenizer.sink.builder.trace_handles(&count);
        count.0.get()
    }

    /// An `<a>` start tag counts what the parser holds before it, a walk no
    /// search pays for, so it is charged on top of its search (found by
    /// review: untested).
    #[test]
    fn an_adopting_start_tag_pays_for_its_count() {
        let cost = Rc::new(Cost::default());
        let tokenizer = tokenizer(&cost);
        let held = feed(&tokenizer, &"<span>".repeat(5_000));
        let before = cost.steps.get();
        feed(&tokenizer, "<a>");
        let charged = usize::try_from(cost.steps.get() - before).unwrap();
        assert!(charged >= 2 * held, "charged {charged} for {held} held");
    }

    /// An end tag whose moves could cost the whole budget by themselves is
    /// judged before it runs, since nothing can stop it part way (found by
    /// review: untested).
    #[test]
    fn a_tag_that_could_cost_the_budget_is_judged_before_it_runs() {
        for (open, close) in [("<b>", "</b>"), ("<a>", "<a>"), ("<nobr>", "<nobr>")] {
            let cost = Rc::new(Cost::default());
            let tokenizer = tokenizer(&cost);
            let run = format!("{}<i>", "<span>".repeat(200)).repeat(250);
            let held = feed(&tokenizer, &format!("<div>{open}{run}<div>{run}"));
            assert_eq!(cost.verdict(), Verdict::Light, "{close}: judged before the tag");
            assert_eq!(feed(&tokenizer, close), held, "{close}: the tag ran");
            assert_eq!(cost.verdict(), Verdict::SlowToParse, "{close}");
        }
    }

    /// A space after a stray `/` starts no attribute: the tokenizer skips
    /// it, so a `="` after it begins a name, not a quote that would hide the
    /// tag's other attributes from the count (found by review).
    #[test]
    fn a_space_after_a_stray_slash_starts_no_attribute() {
        let names = (0..100).fold(String::new(), |mut names, i| {
            let _ = write!(names, " a{i}");
            names
        });
        // `="` and the 100 names: each compared with every one before it.
        let checks = attribute_checks(format!("<a / =\"{names}>").as_bytes());
        assert!(checks >= 101 * 100 / 2, "counted {checks}");
    }

    /// Reads 0 for the first `reads` calls, then far past the probe's
    /// share of the time limit.
    struct Jumps {
        reads: AtomicU32,
        until: u32,
    }

    impl RenderClock for Jumps {
        fn now(&self) -> std::time::Duration {
            let read = self.reads.fetch_add(1, Ordering::Relaxed);
            if read < self.until { std::time::Duration::ZERO } else { std::time::Duration::from_secs(60) }
        }
    }

    /// Time that runs out while the probe finishes the tree counts too, so
    /// a field judged past its share never reaches the sanitiser as light
    /// (found by review).
    #[test]
    fn time_running_out_while_finishing_counts() {
        let html = "x".repeat(CHUNK);
        // The start and the check after the one chunk read 0.
        let clock = Jumps { reads: AtomicU32::new(0), until: 2 };
        assert_eq!(judge(&html, Some(&clock)), Verdict::TooLong);
        assert_eq!(judge(&html, None), Verdict::Light);
    }
}
