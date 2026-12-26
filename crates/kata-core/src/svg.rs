// SPDX-License-Identifier: AGPL-3.0-or-later
//! SVG pictures, made safe to keep and to show. A picture is written anew
//! from what it draws: only the elements, attributes and styles named here
//! are kept, so whatever could run, or load something from elsewhere, is
//! left out whether or not it is known of. [`clean`] runs when a picture is
//! added and again each time one is shown, so a copy from another device is
//! never trusted, and a rule made stricter covers pictures kept before it.

use std::collections::{HashMap, HashSet};

use quick_xml::escape::{resolve_predefined_entity, unescape};
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// How deep elements may nest: no drawing comes near it, and a page drawn
/// from deeper ones could run out of stack.
const DEEPEST: usize = 256;

/// The most elements a picture may draw, each part counted every time it is
/// used: a few lines can otherwise ask for billions.
const MOST_DRAWN: u64 = 1_000_000;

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
    loop {
        rest = rest.trim_ascii_start();
        let end: &[u8] = if rest.starts_with(b"<!--") {
            b"-->"
        } else if rest.starts_with(b"<?") {
            b"?>"
        } else if rest.get(..9).is_some_and(|start| start.eq_ignore_ascii_case(b"<!doctype")) {
            // Its own entities, if it has any, are in square brackets.
            let (close, open) = (rest.iter().position(|&b| b == b'>'), rest.iter().position(|&b| b == b'['));
            if open.is_some_and(|open| close.is_none_or(|close| open < close)) { b"]>" } else { b">" }
        } else {
            break;
        };
        let Some(at) = find(rest, end) else { return false };
        rest = &rest[at + end.len()..];
    }
    let Some(name) = rest.strip_prefix(b"<") else { return false };
    let ends = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'>' | b'/');
    let Some(end) = name.iter().take(100).position(ends) else { return false };
    name[..end].rsplit(|&b| b == b':').next() == Some(b"svg")
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|w| w == what)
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
    let mut reader = NsReader::from_str(text.strip_prefix('\u{feff}').unwrap_or(text));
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
                }
            }
            Event::Eof => break,
            _ => {}
        }
        if cleaner.finished {
            break;
        }
    }
    (cleaner.finished && cleaner.drawn() <= MOST_DRAWN).then(|| cleaner.out.into_bytes())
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

/// An element written, as far as how much it draws goes.
struct Drawn {
    parent: usize,
    name: &'static str,
    classes: String,
    /// The parts of the picture it draws by name.
    parts: Vec<String>,
}

#[derive(Default)]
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
    /// The parts a style sheet's rules draw, by selector.
    ruled: HashMap<String, HashSet<String>>,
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
        let mut drawn = Drawn {
            parent: self.within.last().copied().unwrap_or(0),
            name,
            classes: String::new(),
            parts: Vec::new(),
        };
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
            let Some(value) = unescape(&attribute.value).ok().filter(|v| v.chars().all(in_xml)) else {
                continue;
            };
            let kept = match known {
                "href" if matches!(name, "image" | "feImage") => photo(&value),
                "href" => part(value.trim()).map(|part| {
                    drawn.parts.push(part.to_string());
                    format!("#{part}")
                }),
                "id" => part_name(value.trim()).then(|| value.trim().to_string()),
                "class" => {
                    value.chars().all(|c| in_name(c) || c.is_ascii_whitespace()).then(|| value.to_string())
                }
                "style" => Some(declarations(&value, true, &mut drawn.parts)).filter(|s| !s.is_empty()),
                _ => safe_value(&value, &mut drawn.parts),
            };
            let Some(kept) = kept else { continue };
            seen.insert(known);
            match known {
                "id" => id = Some(kept.clone()),
                "class" => drawn.classes.clone_from(&kept),
                _ => {}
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
            for one in each.iter().filter(|_| !parts.is_empty()) {
                self.ruled.entry((*one).to_string()).or_default().extend(parts.iter().cloned());
            }
            out.push_str(selector);
            out.push('{');
            out.push_str(&kept);
            out.push('}');
        }
        out
    }

    /// How many elements the picture draws, each part counted every time it
    /// is used; more than any picture may when one is drawn inside itself.
    fn drawn(&self) -> u64 {
        const ENDLESS: u64 = u64::MAX;
        let mut next: Vec<Vec<usize>> = vec![Vec::new(); self.drawn.len()];
        let mut ids: Vec<Vec<&str>> = vec![Vec::new(); self.drawn.len()];
        for (id, places) in &self.named {
            for &at in places {
                ids[at].push(id);
            }
        }
        let mut links = 0;
        for (at, one) in self.drawn.iter().enumerate() {
            if at > 0 {
                next[one.parent].push(at);
            }
            let selectors = one.classes.split_ascii_whitespace().map(|class| format!(".{class}"));
            let selectors = selectors.chain(ids[at].iter().map(|id| format!("#{id}")));
            let ruled = selectors.chain([one.name.to_string()]).filter_map(|s| self.ruled.get(&s));
            for part in one.parts.iter().chain(ruled.flatten()) {
                let places = self.named.get(part).map_or(&[][..], Vec::as_slice);
                links += 1 + places.len() as u64;
                if links > MOST_DRAWN {
                    return ENDLESS;
                }
                next[at].extend(places);
            }
        }
        // Each element's count once all those it draws have theirs.
        let mut counts: Vec<Option<u64>> = vec![None; self.drawn.len()];
        let mut open = vec![false; self.drawn.len()];
        let mut stack = vec![(0, 0)];
        while let Some((at, done)) = stack.pop() {
            open[at] = true;
            if let Some(&child) = next[at].get(done) {
                stack.push((at, done + 1));
                if open[child] && counts[child].is_none() {
                    return ENDLESS;
                }
                if counts[child].is_none() {
                    stack.push((child, 0));
                }
                continue;
            }
            let below = next[at].iter().filter_map(|&child| counts[child]);
            counts[at] = Some(below.fold(1, u64::saturating_add));
        }
        counts.first().copied().flatten().unwrap_or(ENDLESS)
    }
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
fn declarations(style: &str, may_name: bool, parts: &mut Vec<String>) -> String {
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
        let Some(value) = safe_value(value.trim(), &mut named) else { continue };
        if value.is_empty() || ((own || !may_name) && !named.is_empty()) {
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

/// `value` if it calls only what's known and loads nothing, each `url(...)`
/// written one way and naming a part of the picture, added to `parts`.
fn safe_value(value: &str, parts: &mut Vec<String>) -> Option<String> {
    if value.contains(['\\', '@', '{', '}', '<', ';']) || value.contains("/*") {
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
