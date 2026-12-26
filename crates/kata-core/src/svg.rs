// SPDX-License-Identifier: AGPL-3.0-or-later
//! SVG pictures, made safe to keep and to show. A picture is written anew
//! from what it draws: only the elements, attributes and styles named here
//! are kept, so whatever could run, or load something from elsewhere, is
//! left out whether or not it is known of. [`clean`] runs when a picture is
//! added and again each time one is shown, so a copy from another device is
//! never trusted, and a rule made stricter covers pictures kept before it.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quick_xml::escape::{EscapeError, resolve_predefined_entity, unescape};
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// How deep elements may nest: no drawing comes near it, and a page drawn
/// from deeper ones could run out of stack.
const DEEPEST: usize = 256;

/// How deep a picture may be once each part stands where it is used.
const DEEPEST_DRAWN: u64 = 512;

/// What a plain shape counts for. A letter and a gradient's stop count for
/// one.
const SHAPE: u64 = 10;

/// What a line through `points` counts for: a long one is drawn far slower
/// than as many short ones, as each part of it may cross any other. Past a
/// length it is an outline, as of a coast, which crosses itself little.
fn line_work(points: u64) -> u64 {
    points / 10 + (points.saturating_mul(points) / 6_000).min(points)
}

/// How much more than it writes out itself a picture may ask to be drawn,
/// each part counted every time it is used: a few lines can otherwise ask
/// for billions. Any may ask for so much, and for so many times what it
/// writes, but none for more than the most.
const ALWAYS_DRAWN: u64 = 25_000 * SHAPE;
const DRAWN_EACH: u64 = 2;
const MOST_DRAWN: u64 = 250_000 * SHAPE;

/// What a filter's step counts for: it works on every pixel of what it's on.
const FILTER_STEP: u64 = 10 * SHAPE;

/// Elements that only say how the filter's step around them works.
const STEP_PARTS: [&str; 8] = [
    "feMergeNode",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feDistantLight",
    "fePointLight",
    "feSpotLight",
];

/// What a mask counts for each time it is used, and what a see-through or
/// blended thing does: each is drawn apart, then laid on the rest.
const MASK: u64 = 10 * SHAPE;
const LAYER: u64 = 8 * SHAPE;

/// What may be drawn, or say how. Not `a`, whose contents alone are kept,
/// and nothing that animates: that can change an address after it's checked.
const ELEMENTS: [&str; 57] = [
    "svg",
    "g",
    "defs",
    "symbol",
    "use",
    "switch",
    "title",
    "desc",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "tspan",
    "textPath",
    "image",
    "style",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "pattern",
    "marker",
    "filter",
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDistantLight",
    "feDropShadow",
    "feFlood",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feGaussianBlur",
    "feImage",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "fePointLight",
    "feSpecularLighting",
    "feSpotLight",
    "feTile",
    "feTurbulence",
    "view",
    "hatch",
    "hatchpath",
    "solidcolor",
];

/// Elements whose words are kept.
const WORDS: [&str; 5] = ["text", "tspan", "textPath", "title", "desc"];

/// Attributes that are no style property.
const ATTRIBUTES: [&str; 93] = [
    "id",
    "class",
    "style",
    "href",
    "version",
    "viewBox",
    "preserveAspectRatio",
    "x1",
    "x2",
    "y1",
    "y2",
    "fx",
    "fy",
    "fr",
    "dx",
    "dy",
    "points",
    "pathLength",
    "rotate",
    "textLength",
    "lengthAdjust",
    "startOffset",
    "method",
    "spacing",
    "side",
    "offset",
    "gradientUnits",
    "gradientTransform",
    "spreadMethod",
    "clipPathUnits",
    "maskUnits",
    "maskContentUnits",
    "patternUnits",
    "patternContentUnits",
    "patternTransform",
    "markerUnits",
    "markerWidth",
    "markerHeight",
    "orient",
    "refX",
    "refY",
    "filterUnits",
    "primitiveUnits",
    "in",
    "in2",
    "result",
    "mode",
    "type",
    "values",
    "tableValues",
    "slope",
    "intercept",
    "amplitude",
    "exponent",
    "operator",
    "k1",
    "k2",
    "k3",
    "k4",
    "order",
    "kernelMatrix",
    "divisor",
    "bias",
    "targetX",
    "targetY",
    "edgeMode",
    "kernelUnitLength",
    "preserveAlpha",
    "surfaceScale",
    "diffuseConstant",
    "specularConstant",
    "specularExponent",
    "limitingConeAngle",
    "azimuth",
    "elevation",
    "z",
    "pointsAtX",
    "pointsAtY",
    "pointsAtZ",
    "scale",
    "xChannelSelector",
    "yChannelSelector",
    "stdDeviation",
    "radius",
    "baseFrequency",
    "numOctaves",
    "seed",
    "stitchTiles",
    "requiredFeatures",
    "requiredExtensions",
    "systemLanguage",
    "role",
    "lang",
];

/// Style properties, as attributes or in a style.
const PROPERTIES: [&str; 84] = [
    "alignment-baseline",
    "baseline-shift",
    "clip-path",
    "clip-rule",
    "color",
    "color-interpolation",
    "color-interpolation-filters",
    "color-rendering",
    "cx",
    "cy",
    "d",
    "direction",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flood-color",
    "flood-opacity",
    "font",
    "font-family",
    "font-feature-settings",
    "font-kerning",
    "font-size",
    "font-size-adjust",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "image-rendering",
    "isolation",
    "letter-spacing",
    "lighting-color",
    "line-height",
    "marker",
    "marker-end",
    "marker-mid",
    "marker-start",
    "mask",
    "mask-type",
    "mix-blend-mode",
    "opacity",
    "overflow",
    "paint-order",
    "r",
    "rx",
    "ry",
    "shape-rendering",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "text-align",
    "text-anchor",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-style",
    "text-indent",
    "text-orientation",
    "text-rendering",
    "text-transform",
    "transform",
    "transform-box",
    "transform-origin",
    "unicode-bidi",
    "vector-effect",
    "visibility",
    "white-space",
    "width",
    "word-spacing",
    "writing-mode",
    "x",
    "y",
    "inline-size",
    "shape-padding",
];

/// What a value may call. `url(...)` is read on its own.
const FUNCTIONS: [&str; 26] = [
    "color",
    "color-mix",
    "var",
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "matrix",
    "translate",
    "translatex",
    "translatey",
    "scale",
    "scalex",
    "scaley",
    "rotate",
    "skewx",
    "skewy",
    "calc",
    "min",
    "max",
    "clamp",
];

/// Whether `bytes` start as an SVG picture does: its element first, after
/// any declaration, comments and white space.
#[must_use]
pub fn is_one(bytes: &[u8]) -> bool {
    let mut rest = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut typed = false;
    loop {
        rest = rest.trim_ascii_start();
        let end = if rest.starts_with(b"<!--") {
            find(rest, b"-->").map(|at| at + 3)
        } else if rest.starts_with(b"<?") {
            find(rest, b"?>").map(|at| at + 2)
        } else if !typed && rest.get(..9).is_some_and(|start| start.eq_ignore_ascii_case(b"<!doctype")) {
            typed = true;
            doctype_end(rest)
        } else {
            break;
        };
        let Some(end) = end else { return false };
        rest = &rest[end..];
    }
    let Some(name) = rest.strip_prefix(b"<") else { return false };
    let ends = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'>' | b'/');
    let Some(end) = name.iter().take(100).position(ends) else { return false };
    name[..end].rsplit(|&b| b == b':').next() == Some(b"svg")
}

/// How long the quoted value, comment or instruction `rest` starts with is,
/// where a document type says nothing of its own. Zero for none; no length
/// for one that never ends.
fn unread(rest: &[u8]) -> Option<usize> {
    match *rest.first()? {
        quote @ (b'"' | b'\'') => Some(rest[1..].iter().position(|&b| b == quote)? + 2),
        b'<' if rest.starts_with(b"<!--") => Some(find(&rest[4..], b"-->")? + 7),
        b'<' if rest.starts_with(b"<?") => Some(find(rest, b"?>")? + 2),
        _ => Some(0),
    }
}

/// Where the document type `bytes` start with ends. Its own entities, if it
/// has any, are in square brackets.
fn doctype_end(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    let mut in_brackets = false;
    loop {
        let rest = &bytes[at..];
        let past = unread(rest)?;
        at += match *rest.first()? {
            _ if past > 0 => past,
            b'[' => {
                in_brackets = true;
                1
            }
            b']' => {
                let after = rest[1..].trim_ascii_start();
                if after.starts_with(b">") {
                    return Some(bytes.len() - after.len() + 1);
                }
                // Past the space just read, so none is read twice.
                rest.len() - after.len()
            }
            b'>' if !in_brackets => return Some(at + 1),
            _ => 1,
        };
    }
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|w| w == what)
}

/// The most names of its own a picture may give, how long what each stands
/// for may be, and how much longer all of it may make the picture.
const MOST_NAMES: usize = 1_000;
const LONGEST_NAMED: usize = 2_000;
const MOST_ADDED: usize = 4 << 20;

/// Whether an entity's `words` hold nothing to read in turn, but for letters
/// written as numbers, none of which could be a mark.
fn says_only_words(words: &str) -> bool {
    !words.contains(['<', '%'])
        && words.split('&').skip(1).all(|after| {
            let Some((number, _)) = after.strip_prefix('#').and_then(|after| after.split_once(';')) else {
                return false;
            };
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            code.is_ok_and(|code| code > 127)
        })
}

/// What follows each `<!ENTITY` a document type gives, as far as the next.
fn entities(doctype: &str) -> impl Iterator<Item = &str> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let rest = doctype.as_bytes().get(at..)?;
            let given = rest.starts_with(b"<!ENTITY");
            at += if given { "<!ENTITY".len() } else { unread(rest)?.max(1) };
            if given {
                return doctype.get(at..)?.split("<!ENTITY").next();
            }
        }
    })
}

/// `text` with the words its document type gives a name in place of that
/// name: older drawing programs write a picture's namespaces and styles so.
/// None when that has no end.
fn with_names(text: &str) -> Option<Cow<'_, str>> {
    let Some(start) = text.find("<!DOCTYPE") else { return Some(Cow::Borrowed(text)) };
    let Some(end) = doctype_end(&text.as_bytes()[start..]).map(|end| start + end) else {
        return Some(Cow::Borrowed(text));
    };
    let mut names = HashMap::new();
    for entity in entities(&text[start..end]).take(MOST_NAMES) {
        let Some((name, rest)) = entity.trim_start().split_once(|c: char| c.is_ascii_whitespace()) else {
            continue;
        };
        let rest = rest.trim_start();
        let words = ['"', '\''].iter().find_map(|&q| rest.strip_prefix(q)?.split_once(q));
        let Some((words, _)) = words else { continue };
        if part_name(name) && words.len() <= LONGEST_NAMED && says_only_words(words) {
            // A quote in it would end the value it is put in.
            names.entry(name).or_insert_with(|| words.replace('"', "&quot;").replace('\'', "&apos;"));
        }
    }
    if names.is_empty() {
        return Some(Cow::Borrowed(text));
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    let mut rest = &text[end..];
    let mut added = 0;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let name = &after[..after.find(|c| !in_name(c)).unwrap_or(after.len())];
        let found = names.get(name).zip(after[name.len()..].strip_prefix(';'));
        rest = if let Some((words, after)) = found {
            out.push_str(words);
            added += words.len();
            if added > MOST_ADDED {
                return None;
            }
            after
        } else {
            out.push('&');
            &rest[at + 1..]
        };
    }
    out.push_str(rest);
    Some(Cow::Owned(out))
}

/// The SVG picture `bytes` written anew with only what is safe, or none
/// when they aren't one, or ask to be drawn without end. Cleaning what this
/// gives changes nothing.
#[must_use]
pub fn clean(bytes: &[u8]) -> Option<Vec<u8>> {
    if !is_one(bytes) {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    if !text.chars().all(in_xml) {
        return None;
    }
    let text = with_names(text.strip_prefix('\u{feff}').unwrap_or(text))?;
    let mut reader = NsReader::from_str(&text);
    reader.config_mut().expand_empty_elements = false;
    let mut cleaner = Cleaner::default();
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) => cleaner.start(&reader, e, false)?,
            Event::Empty(e) => cleaner.start(&reader, e, true)?,
            Event::End(_) => cleaner.end(),
            Event::Text(t) => cleaner.words(&t.xml10_content()),
            Event::CData(t) => cleaner.words(&t.xml10_content()),
            Event::GeneralRef(r) => {
                if let Some(c) = r.resolve_char_ref().ok()? {
                    cleaner.words(c.encode_utf8(&mut [0; 4]));
                } else if let Some(known) = resolve_predefined_entity(&r.xml10_content()) {
                    cleaner.words(known);
                } else if cleaner.dropped == 0 {
                    cleaner.unnamed = true;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        if cleaner.finished {
            break;
        }
    }
    (cleaner.finished && !cleaner.unnamed && cleaner.can_be_drawn()).then(|| cleaner.out.into_bytes())
}

/// What an open element is to the picture written.
enum Open {
    /// Written, under this name.
    Written(&'static str),
    /// Left out, its contents kept.
    Through,
    /// Left out, contents and all.
    Dropped,
}

/// How an element draws a part of the picture it names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// Once, itself: a copy, a mask, a filter.
    Itself,
    /// Once for each shape in it, as its fill or its end.
    Paint,
    /// At each point of each line in it.
    Marker,
    /// No part: the element's own drawing, laid on the rest after.
    Layer,
}

impl By {
    fn property(name: &str) -> By {
        match name {
            // A line starts and ends once.
            "fill" | "stroke" | "marker-start" | "marker-end" => By::Paint,
            "marker" | "marker-mid" => By::Marker,
            _ => By::Itself,
        }
    }
}

type Part = (By, String);

/// An element written, as far as how much it draws goes.
struct Drawn {
    parent: usize,
    name: &'static str,
    classes: String,
    /// The parts of the picture it draws by name.
    parts: Vec<Part>,
    /// The part it is a copy of.
    copies: Option<String>,
    /// What drawing it alone counts for.
    work: u64,
    /// As much of that as is written out, not asked for by a number.
    written: u64,
    /// How many places in it are painted, one by one.
    painted: u64,
    /// How many points it may have a marker at.
    points: u64,
    /// The steps of its filter a step takes, by name, and what it is called.
    takes: [Option<String>; 2],
    result: Option<String>,
}

impl Drawn {
    fn new(name: &'static str, parent: usize) -> Drawn {
        let text = matches!(name, "text" | "tspan" | "textPath");
        let line = matches!(name, "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon");
        let work = match name {
            _ if name.starts_with("fe") && !STEP_PARTS.contains(&name) => FILTER_STEP,
            "image" => 10 * SHAPE,
            "mask" => MASK,
            "stop" => 1,
            _ => SHAPE,
        };
        Drawn {
            parent,
            name,
            classes: String::new(),
            parts: Vec::new(),
            copies: None,
            work,
            written: work,
            painted: u64::from(text || line),
            points: if line { 4 } else { 0 },
            takes: [None, None],
            result: None,
        }
    }

    /// Counts `more` letters or points written in it.
    fn holds(&mut self, more: u64) {
        self.work += more;
        self.written += more;
    }

    /// Counts what an attribute asks for.
    fn count(&mut self, attribute: &str, value: &str) {
        match (self.name, attribute) {
            ("path", "d") | ("polyline" | "polygon", "points") => {
                let points = numbers(value);
                self.points += points;
                self.holds(line_work(points));
            }
            // Each letter given a place of its own is drawn by itself.
            ("text" | "tspan", "x" | "y" | "dx" | "dy" | "rotate") => {
                let letters = numbers(value);
                self.painted += letters;
                self.holds(letters);
            }
            (_, "in") => self.takes[0] = Some(step_name(value)),
            (_, "in2") => self.takes[1] = Some(step_name(value)),
            (_, "result") => self.result = Some(step_name(value)),
            // The wider an outline grows, the longer it takes.
            ("feMorphology", "radius") => {
                let sides = value.split([' ', ',', '\t', '\n', '\r']).filter(|side| !side.is_empty());
                self.work = self.work.saturating_mul(sides.map(times).max().unwrap_or(1).min(100));
                self.written = self.work;
            }
            ("feTurbulence", "numOctaves") => self.work = self.work.saturating_mul(times(value)),
            ("feConvolveMatrix", "order") => {
                let sides = value.split([' ', ',', '\t', '\n', '\r']).filter(|side| !side.is_empty());
                let sides: Vec<u64> = sides.map(times).collect();
                let cells =
                    sides.first().unwrap_or(&1).saturating_mul(*sides.get(1).or(sides.first()).unwrap_or(&1));
                self.work = self.work.saturating_mul((cells / 9).max(1));
            }
            _ => {}
        }
    }
}

/// At least as many as the numbers in `list`, or, in a path, the points
/// they and its letters make.
fn numbers(list: &str) -> u64 {
    let mut found = 0;
    // A letter and its first number are one; so is a number and its fraction.
    let (mut lettered, mut in_number, mut dotted) = (false, false, false);
    for c in list.chars() {
        if c.is_ascii_alphabetic() {
            found += 1;
            (lettered, in_number) = (true, false);
        } else if c.is_ascii_digit() || c == '.' {
            if !in_number || (c == '.' && dotted) {
                found += u64::from(!lettered);
                (lettered, in_number, dotted) = (false, true, false);
            }
            dotted |= c == '.';
        } else {
            in_number = false;
        }
    }
    found
}

/// A filter step's name as a page reads it, once [`escape`]d: any white
/// space is a space.
fn step_name(value: &str) -> String {
    value.replace(['\t', '\n', '\r', '\u{2028}', '\u{2029}'], " ")
}

/// The whole number `value` starts as, at least one; more than any may be
/// when it isn't written plainly.
fn times(value: &str) -> u64 {
    value.trim().parse::<f64>().map_or(u64::MAX, |n| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it stops at either end")]
        let n = n.ceil() as u64;
        n.max(1)
    })
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is one thing seen on the way")]
struct Cleaner {
    out: String,
    open: Vec<Open>,
    /// How many of `open` are left out, contents and all.
    dropped: usize,
    /// Whether elements in no namespace are the picture's, as its root is.
    bare: bool,
    /// The style sheet being read.
    sheet: String,
    drawn: Vec<Drawn>,
    /// Where each open element that was written is in `drawn`.
    within: Vec<usize>,
    /// Each named element, by its `id`.
    named: HashMap<String, Vec<usize>>,
    /// The parts a style sheet's rules draw, by selector, each rule's kept once.
    ruled: HashMap<String, Vec<Rc<[Part]>>>,
    /// Whether a rule for elements that can't be told lays them on after.
    layered: bool,
    /// Whether a value holds a name the picture never says the meaning of:
    /// no page would show it.
    unnamed: bool,
    finished: bool,
}

impl Cleaner {
    fn start(&mut self, reader: &NsReader<&[u8]>, e: &BytesStart<'_>, empty: bool) -> Option<()> {
        if self.open.len() >= DEEPEST {
            return None;
        }
        if self.dropped > 0 {
            if !empty {
                self.open.push(Open::Dropped);
                self.dropped += 1;
            }
            return Some(());
        }
        let (namespace, local) = reader.resolver().resolve_element(e.name());
        let local = local.into_inner();
        let ours = match namespace {
            ResolveResult::Bound(Namespace(found)) => found == SVG,
            ResolveResult::Unbound => self.bare || self.open.is_empty(),
            ResolveResult::Unknown(_) => false,
        };
        if self.open.is_empty() {
            if !ours || local != "svg" {
                return None;
            }
            self.bare = matches!(namespace, ResolveResult::Unbound);
        }
        let opened = match ELEMENTS.iter().find(|&&known| known == local) {
            Some(known) if ours => self.write(reader, known, e, empty),
            _ if ours && local == "a" => Open::Through,
            _ => Open::Dropped,
        };
        if empty {
            self.finished = self.open.is_empty();
            return Some(());
        }
        self.dropped += usize::from(matches!(opened, Open::Dropped));
        self.open.push(opened);
        Some(())
    }

    /// Writes an element's start with the attributes it may have.
    fn write(
        &mut self,
        reader: &NsReader<&[u8]>,
        name: &'static str,
        e: &BytesStart<'_>,
        empty: bool,
    ) -> Open {
        let mut attributes = String::new();
        let mut drawn = Drawn::new(name, self.within.last().copied().unwrap_or(0));
        let mut id = None;
        let mut seen: HashSet<&'static str> = HashSet::new();
        for attribute in e.attributes().with_checks(false).flatten() {
            let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
            let local = local.into_inner();
            let ours = match namespace {
                ResolveResult::Unbound => true,
                ResolveResult::Bound(Namespace(found)) => found == XLINK && local == "href",
                ResolveResult::Unknown(_) => false,
            };
            let known = || ATTRIBUTES.iter().chain(&PROPERTIES).find(|&&known| known == local);
            let Some(&known) = ours.then(known).flatten() else { continue };
            if seen.contains(known) {
                continue;
            }
            // One `&#0;` stands for is out before anything is checked, or
            // leaving it out after could join what was apart.
            let value = unescape(&attribute.value);
            self.unnamed |= matches!(value, Err(EscapeError::UnrecognizedEntity(..)));
            let Some(value) = value.ok().filter(|v| v.chars().all(in_xml)) else { continue };
            let kept = match known {
                "href" if matches!(name, "image" | "feImage") => photo(&value),
                "href" => part(value.trim()).map(|part| {
                    drawn.copies = Some(part.to_string());
                    format!("#{part}")
                }),
                "id" => part_name(value.trim()).then(|| value.trim().to_string()),
                "class" => {
                    value.chars().all(|c| in_name(c) || c.is_ascii_whitespace()).then(|| value.to_string())
                }
                "style" => Some(declarations(&value, true, &mut drawn.parts)).filter(|s| !s.is_empty()),
                _ => property_value(known, &value, &mut drawn.parts),
            };
            let Some(kept) = kept else { continue };
            seen.insert(known);
            match known {
                "id" => id = Some(kept.clone()),
                "class" => drawn.classes.clone_from(&kept),
                _ => drawn.count(known, &kept),
            }
            attributes.push(' ');
            attributes.push_str(known);
            attributes.push_str("=\"");
            escape(&kept, &mut attributes);
            attributes.push('"');
        }
        // A photo with none to show, and a sheet of no rules, are nothing.
        if matches!(name, "image" | "feImage") && !seen.contains("href") {
            return Open::Dropped;
        }
        if name == "style" {
            self.sheet.clear();
            return if empty { Open::Dropped } else { Open::Written(name) };
        }
        self.out.push('<');
        self.out.push_str(name);
        if self.open.is_empty() {
            self.out.push_str(" xmlns=\"");
            self.out.push_str(SVG);
            self.out.push('"');
        }
        self.out.push_str(&attributes);
        self.out.push_str(if empty { "/>" } else { ">" });
        let at = self.drawn.len();
        if let Some(id) = id {
            self.named.entry(id).or_default().push(at);
        }
        self.drawn.push(drawn);
        if !empty {
            self.within.push(at);
        }
        Open::Written(name)
    }

    fn end(&mut self) {
        match self.open.pop() {
            Some(Open::Written("style")) => {
                let sheet = std::mem::take(&mut self.sheet);
                let rules = self.rules(&sheet);
                if !rules.is_empty() {
                    self.out.push_str("<style>");
                    escape(&rules, &mut self.out);
                    self.out.push_str("</style>");
                }
            }
            Some(Open::Written(name)) => {
                self.within.pop();
                self.out.push_str("</");
                self.out.push_str(name);
                self.out.push('>');
            }
            Some(Open::Dropped) => self.dropped -= 1,
            Some(Open::Through) | None => {}
        }
        self.finished = self.open.is_empty();
    }

    fn words(&mut self, words: &str) {
        let within = self.open.iter().rev().find(|open| !matches!(open, Open::Through));
        match within {
            Some(Open::Written("style")) if words.chars().all(in_xml) => self.sheet.push_str(words),
            Some(Open::Written(name)) if WORDS.contains(name) && words.chars().all(in_xml) => {
                escape(words, &mut self.out);
                if let Some(&at) = self.within.last() {
                    self.drawn[at].holds(words.chars().count() as u64);
                }
            }
            _ => {}
        }
    }

    /// A style sheet's plain rules. Those for a page's size, a font or
    /// another sheet are left out, with any selector past the simple ones.
    fn rules(&mut self, sheet: &str) -> String {
        let sheet = without_comments(sheet);
        let mut out = String::new();
        let mut rest = sheet.as_str();
        while let Some(at) = rest.find(['{', ';', '}']) {
            let selector = rest[..at].trim();
            let brace = rest[at..].starts_with('{');
            rest = &rest[at + 1..];
            if !brace {
                continue;
            }
            if selector.starts_with('@') {
                rest = after_block(rest);
                continue;
            }
            let end = rest.find('}').unwrap_or(rest.len());
            let block = &rest[..end];
            rest = rest.get(end + 1..).unwrap_or("");
            let plain = |c: char| in_name(c) || c.is_ascii_whitespace() || ".#*,>+~".contains(c);
            if selector.is_empty() || !selector.chars().all(plain) {
                continue;
            }
            // A rule may name a part only when each element it is for can
            // be told, to count what the picture draws.
            let each: Vec<&str> = selector.split(',').map(str::trim).collect();
            let told = each.iter().all(|one| {
                let name = one.strip_prefix(['.', '#']).unwrap_or(one);
                !name.is_empty() && name.chars().all(|c| in_name(c) && !matches!(c, '.' | ':'))
            });
            let mut parts = Vec::new();
            let kept = declarations(block, told, &mut parts);
            if kept.is_empty() {
                continue;
            }
            if !told && !parts.is_empty() {
                // It could be for any of them.
                self.layered = true;
            } else if !parts.is_empty() {
                let parts: Rc<[Part]> = parts.into();
                for one in each {
                    self.ruled.entry(one.to_string()).or_default().push(Rc::clone(&parts));
                }
            }
            out.push_str(selector);
            out.push('{');
            out.push_str(&kept);
            out.push('}');
        }
        out
    }

    /// Whether the picture asks for no more, and no deeper, than a page can
    /// draw. One drawn inside itself never ends.
    fn can_be_drawn(&self) -> bool {
        let Some(links) = self.links() else { return false };
        let all = self.drawn.len();
        // What a copy's own paint is on: the shapes, and the lines' points, in it.
        let within = |at: usize| links[at].inside.iter().chain(&links[at].copies).copied().collect();
        let Some(shapes) = settled(all, 0, within, |at, below| below.fold(self.drawn[at].painted, plus))
        else {
            return false;
        };
        let Some(points) = settled(all, 0, within, |at, below| below.fold(self.drawn[at].points, plus))
        else {
            return false;
        };
        let again: HashMap<usize, u64> = (0..all)
            .filter(|&at| self.drawn[at].name == "filter")
            .map(|at| (at, self.steps_again(&links, at)))
            .collect();
        let layers = |at: usize| links[at].layers.max(u64::from(self.layered)) * LAYER;
        // Three counts for each element: what drawing it takes, then its
        // paint and its marker, with those it has from around it.
        let kind = |node: usize| (node / all, node % all);
        let on = |at: usize| {
            links[at].copies.iter().fold((self.drawn[at].painted, self.drawn[at].points), |(s, p), &copy| {
                (plus(s, shapes[copy].0), plus(p, points[copy].0))
            })
        };
        let needs = |node: usize| {
            let (kind, at) = kind(node);
            let one = &links[at];
            if kind == 0 {
                let (shapes, points) = on(at);
                let mut needs: Vec<usize> =
                    one.inside.iter().chain(&one.copies).chain(&one.itself).copied().collect();
                // What it takes to paint comes first, in a place of its own.
                needs.extend((shapes > 0).then_some(all + at));
                needs.extend((points > 0).then_some(2 * all + at));
                return needs;
            }
            let named = if kind == 1 { &one.paint } else { &one.marker };
            let around = (at > 0).then(|| kind * all + self.drawn[at].parent);
            named.iter().copied().chain(around).collect()
        };
        let Some(counts) = settled(3 * all, 0, needs, |node, below| {
            let (kind, at) = kind(node);
            if kind > 0 {
                return below.fold(0, plus);
            }
            let (shapes, points) = on(at);
            let mut below: Vec<u64> = below.collect();
            let marker = if points > 0 { below.pop().unwrap_or(0) } else { 0 };
            let paint = if shapes > 0 { below.pop().unwrap_or(0) } else { 0 };
            let own = plus(
                plus(plus(self.drawn[at].work, again.get(&at).copied().unwrap_or(0)), layers(at)),
                plus(shapes.saturating_mul(paint), points.saturating_mul(marker)),
            );
            below.into_iter().fold(own, plus)
        }) else {
            return false;
        };
        let written = (0..all).fold(0, |sum, at| plus(sum, plus(self.drawn[at].written, layers(at))));
        let more = plus(ALWAYS_DRAWN, DRAWN_EACH.saturating_mul(written)).min(MOST_DRAWN);
        counts[0].0 <= plus(written, more) && counts[0].1 <= DEEPEST_DRAWN
    }

    /// What the steps of `filter` count for past once each: one is worked out
    /// again for every step that takes it.
    fn steps_again(&self, links: &[Links], filter: usize) -> u64 {
        let mut called: HashMap<&str, u64> = HashMap::new();
        let (mut last, mut once) = (0, 0);
        for &at in &links[filter].inside {
            let step = &self.drawn[at];
            if !step.name.starts_with("fe") || STEP_PARTS.contains(&step.name) {
                continue;
            }
            let from = |name: &Option<String>| match name.as_deref() {
                // The picture itself, before any step.
                Some("SourceGraphic" | "SourceAlpha") => 0,
                Some(name) => called.get(name).copied().unwrap_or(last),
                None => last,
            };
            let takes = match step.name {
                "feFlood" | "feTurbulence" | "feImage" => 0,
                "feMerge" => {
                    let nodes = links[at].inside.iter().map(|&node| &self.drawn[node]);
                    let nodes = nodes.filter(|node| node.name == "feMergeNode");
                    nodes.fold(0, |sum, node| plus(sum, from(&node.takes[0])))
                }
                "feBlend" | "feComposite" | "feDisplacementMap" => {
                    plus(from(&step.takes[0]), from(&step.takes[1]))
                }
                _ => from(&step.takes[0]),
            };
            last = plus(step.work, takes);
            once = plus(once, step.work);
            if let Some(name) = step.result.as_ref().filter(|name| !name.is_empty()) {
                called.insert(name, last);
            }
        }
        last.saturating_sub(once)
    }

    /// The elements each one draws; none when there are too many to count.
    fn links(&self) -> Option<Vec<Links>> {
        let mut links: Vec<Links> = Vec::new();
        links.resize_with(self.drawn.len(), Links::default);
        let mut ids: Vec<Vec<&str>> = vec![Vec::new(); self.drawn.len()];
        for (id, places) in &self.named {
            for &at in places {
                ids[at].push(id);
            }
        }
        let places = |part: &String| self.named.get(part).map_or(&[][..], Vec::as_slice);
        let mut count = 0;
        for (at, one) in self.drawn.iter().enumerate() {
            if at > 0 {
                links[one.parent].inside.push(at);
            }
            if let Some(copied) = &one.copies {
                count += places(copied).len();
                if count > MOST_LINKS {
                    return None;
                }
                links[at].copies.extend(places(copied));
            }
            let selectors = one.classes.split_ascii_whitespace().map(|class| format!(".{class}"));
            let selectors = selectors.chain(ids[at].iter().map(|id| format!("#{id}")));
            let ruled = selectors.chain([one.name.to_string()]).filter_map(|s| self.ruled.get(&s));
            let ruled = ruled.flatten().flat_map(|parts| parts.iter());
            for (by, part) in one.parts.iter().chain(ruled) {
                count += 1 + places(part).len();
                if count > MOST_LINKS {
                    return None;
                }
                let to = match by {
                    By::Itself => &mut links[at].itself,
                    By::Paint => &mut links[at].paint,
                    By::Marker => &mut links[at].marker,
                    By::Layer => {
                        links[at].layers = 1;
                        continue;
                    }
                };
                to.extend(places(part));
            }
        }
        (count <= MOST_LINKS).then_some(links)
    }
}

/// The most times a picture's elements may name its parts.
const MOST_LINKS: usize = 1_000_000;

/// The elements one draws, each by where it is in the picture.
#[derive(Default)]
struct Links {
    inside: Vec<usize>,
    copies: Vec<usize>,
    itself: Vec<usize>,
    paint: Vec<usize>,
    marker: Vec<usize>,
    /// One, if it is drawn apart.
    layers: u64,
}

fn plus(a: u64, b: u64) -> u64 {
    a.saturating_add(b)
}

/// The value of each of `all` nodes that `root` comes to need, given those
/// of the nodes it needs in turn, and how many deep those go; none when one
/// needs itself.
fn settled(
    all: usize,
    root: usize,
    needs: impl Fn(usize) -> Vec<usize>,
    value: impl Fn(usize, &mut dyn Iterator<Item = u64>) -> u64,
) -> Option<Vec<(u64, u64)>> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        New,
        Open,
        Done,
    }
    let mut state = vec![State::New; all];
    let mut found = vec![(0, 0); all];
    let mut stack = vec![(root, needs(root), 0)];
    state[root] = State::Open;
    while let Some((at, below, done)) = stack.last_mut() {
        if let Some(&next) = below.get(*done) {
            *done += 1;
            match state[next] {
                State::Open => return None,
                State::Done => {}
                State::New => {
                    state[next] = State::Open;
                    stack.push((next, needs(next), 0));
                }
            }
            continue;
        }
        let deep = below.iter().map(|&one| found[one].1).max().unwrap_or(0);
        found[*at] = (value(*at, &mut below.iter().map(|&one| found[one].0)), deep + 1);
        state[*at] = State::Done;
        stack.pop();
    }
    Some(found)
}

/// Whether XML can hold `c`: a picture with one it can't is none to a page.
fn in_xml(c: char) -> bool {
    !matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// Writes `text` escaped.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push('\n'),
            // Some versions of `WebKit` stop working on one in a text.
            '\u{2028}' | '\u{2029}' => out.push(' '),
            c => out.push(c),
        }
    }
}

/// A character a part's name, a class or a selector may hold.
fn in_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')
}

fn part_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(in_name)
}

/// The part of the picture that `address`, `#name`, is.
fn part(address: &str) -> Option<&str> {
    address.strip_prefix('#').filter(|name| part_name(name))
}

/// The address of a photo kept inside the picture: its bytes themselves, of
/// a kind that can hold no script.
fn photo(address: &str) -> Option<String> {
    let (kind, data) = address.trim().split_once(";base64,")?;
    let kind = ["data:image/png", "data:image/jpeg", "data:image/jpg", "data:image/gif", "data:image/webp"]
        .into_iter()
        .find(|known| known.eq_ignore_ascii_case(kind))?;
    let data: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    (!data.is_empty() && data.bytes().all(plain)).then(|| format!("{kind};base64,{data}"))
}

/// A style's known properties, each with a value that loads nothing.
/// `parts` gains those of the picture they name, where they may.
fn declarations(style: &str, may_name: bool, parts: &mut Vec<Part>) -> String {
    let style = without_comments(style);
    let mut out = String::new();
    for one in style.split(';') {
        let Some((name, value)) = one.split_once(':') else { continue };
        // One the picture names itself, as `--ink`, may be any plain value.
        let own = name.trim().strip_prefix("--").is_some_and(part_name);
        let name = if own { name.trim().to_string() } else { name.trim().to_ascii_lowercase() };
        if !own && !PROPERTIES.contains(&name.as_str()) {
            continue;
        }
        let mut named = Vec::new();
        let Some(value) = property_value(&name, value.trim(), &mut named) else { continue };
        let draws = named.iter().any(|(by, _)| *by != By::Layer);
        if value.is_empty() || ((own || !may_name) && draws) {
            continue;
        }
        parts.append(&mut named);
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(&name);
        out.push(':');
        out.push_str(&value);
    }
    out
}

/// `value` as [`safe_value`] gives it for a property, or an attribute that
/// is one, with how each part in it is drawn.
fn property_value(name: &str, value: &str, parts: &mut Vec<Part>) -> Option<String> {
    // Taken from the element around, a part would be drawn uncounted.
    let alone = matches!(name, "filter" | "mask" | "clip-path");
    if alone && value.to_ascii_lowercase().contains("inherit") {
        return None;
    }
    let mut named = Vec::new();
    let value = safe_value(value, &mut named)?;
    parts.extend(named.into_iter().map(|part| (By::property(name), part)));
    let plain = ["", "1", "1.0", "100%", "normal", "auto"].contains(&value.trim());
    if matches!(name, "opacity" | "mix-blend-mode" | "isolation") && !plain {
        parts.push((By::Layer, String::new()));
    }
    Some(value)
}

/// Whether each quote and bracket `value` opens is closed in it, as CSS
/// reads them. One left open would take in what is written after it.
fn closes(value: &str) -> bool {
    let mut quote = None;
    let mut open = Vec::new();
    for c in value.chars() {
        match (quote, c) {
            (Some(_), '\n' | '\r' | '\u{c}') => return false,
            (Some(q), _) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => open.push(')'),
            (None, '[') => open.push(']'),
            (None, ')' | ']') if open.pop() != Some(c) => return false,
            _ => {}
        }
    }
    quote.is_none() && open.is_empty()
}

/// `value` if it calls only what's known and loads nothing, each `url(...)`
/// written one way and naming a part of the picture, added to `parts`.
fn safe_value(value: &str, parts: &mut Vec<String>) -> Option<String> {
    if value.contains(['\\', '@', '{', '}', '<', ';']) || value.contains("/*") || !closes(value) {
        return None;
    }
    let mut out = String::with_capacity(value.len());
    let mut named = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.find('(') {
        let word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
        // A drawing's `translate (1)` calls it too.
        let before = rest[..at].trim_end();
        let called = &before[before.trim_end_matches(word).len()..];
        let start = before.len() - called.len();
        if called.eq_ignore_ascii_case("url") {
            let end = at + rest[at..].find(')')?;
            let address = rest[at + 1..end].trim();
            let quoted = ['"', '\''].iter().find_map(|&q| address.strip_prefix(q)?.strip_suffix(q));
            let name = part(quoted.unwrap_or(address).trim())?;
            out.push_str(&rest[..start]);
            out.push_str("url(#");
            out.push_str(name);
            out.push(')');
            named.push(name.to_string());
            rest = &rest[end + 1..];
            continue;
        }
        // Brackets alone are a sum's.
        if !called.is_empty() && !FUNCTIONS.iter().any(|known| known.eq_ignore_ascii_case(called)) {
            return None;
        }
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
    parts.append(&mut named);
    Some(out)
}

/// `css` with each comment as a space, as CSS reads one.
fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        out.push(' ');
        rest = rest[at + 2..].find("*/").map_or("", |end| &rest[at + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// What follows a block already opened, past the blocks within it.
fn after_block(css: &str) -> &str {
    let mut depth = 1;
    for (at, c) in css.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &css[at + 1..];
        }
    }
    ""
}
