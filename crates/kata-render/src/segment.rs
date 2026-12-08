// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns the cloze sentinels in sanitised HTML into marked spans.
//!
//! Each run of text inside a cloze gets its own
//! `<span class="kata-cloze" data-cloze="N">`, so a cloze that crosses
//! markup (bold, paragraphs, list items, code tokens) stays well-formed. The
//! first run of each cloze also carries `data-first` and, when there is one,
//! `data-hint`. The review screen hides or shows clozes by number. A maths
//! element is one unit: every cloze active inside it wraps the whole element.
//! An inline element that sits wholly inside a cloze (an image, a link, a
//! checkbox, bold text) is wrapped whole too, so its attributes hide with it.
//!
//! This runs after sanitising, on HTML the sanitiser serialised itself: tags
//! are well-formed, attribute values are double-quoted, and text never holds
//! a raw `<`. It only adds spans it builds itself and removes marker
//! characters; it never removes anything else.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::cloze::{self, CLOSE, HINT, Marker, OPEN};
use crate::math;
use crate::sanitise::ID_PREFIX;

/// One piece of the HTML: a whole tag, or the text between tags.
enum Piece<'a> {
    Tag(&'a str),
    Text(&'a str),
}

/// What the first pass learns about each opener that has a close.
struct Cloze {
    number: u16,
    /// Its place among the field's clozes, from 1.
    occurrence: u32,
    /// The marker index of its close.
    close: usize,
    /// The index of the piece that holds its close.
    close_piece: usize,
    /// The marker index of its hint separator and the hint text, if the text
    /// after it becomes a `data-hint`.
    hint: Option<(usize, String)>,
}

/// The occurrences of the clozes in `html` whose hint the card shows, by
/// the same pairing `segment` uses.
pub(crate) fn kept_hints(html: &str, numbers: &[u16]) -> BTreeSet<u32> {
    let pieces = split(html);
    let ends = element_ends(&pieces);
    pair(&pieces, &ends, numbers).into_values().filter(|c| c.hint.is_some()).map(|c| c.occurrence).collect()
}

/// The HTML with clozes as spans, and how many times each cloze number was
/// placed. Occurrence `n`'s cloze number is `numbers[n - 1]`.
pub(crate) fn segment(html: &str, numbers: &[u16]) -> (String, BTreeMap<u16, usize>) {
    let pieces = split(html);
    let ends = element_ends(&pieces);
    let clozes = pair(&pieces, &ends, numbers);
    let mut placed = BTreeMap::new();
    for c in clozes.values() {
        *placed.entry(c.number).or_insert(0) += 1;
    }
    let mut writer = Writer {
        clozes,
        out: String::with_capacity(html.len() + html.len() / 4),
        marker: 0,
        active: None,
        wrapped_until: None,
        pre_depth: 0,
        open: Vec::new(),
    };
    let mut at = 0;
    while at < pieces.len() {
        match pieces[at] {
            Piece::Tag(tag) if is_maths(tag) => {
                let end = ends[at];
                writer.maths(&pieces[at..=end]);
                at = end;
            }
            Piece::Tag(tag) => writer.tag(tag, at, ends[at]),
            Piece::Text(text) => writer.text(text),
        }
        if writer.wrapped_until.take_if(|until| *until <= at).is_some() {
            writer.out.push_str("</span>");
        }
        at += 1;
    }
    (writer.out, placed)
}

/// The second pass: writes the HTML with clozes as spans.
struct Writer {
    clozes: HashMap<usize, Cloze>,
    out: String,
    /// The index of the next marker, counted as in `pair`.
    marker: usize,
    active: Option<Active>,
    /// The piece that ends the element a cloze span wraps whole, if any.
    wrapped_until: Option<usize>,
    /// How deep inside `<pre>` the next piece is.
    pre_depth: usize,
    /// The names of the elements open around the next piece, innermost last.
    open: Vec<String>,
}

impl Writer {
    /// Write a tag. Wrap an inline element whole when it starts and ends
    /// inside the active cloze, so whatever its attributes hold is hidden too.
    fn tag(&mut self, tag: &str, at: usize, end: usize) {
        // A hint's own tags go: a hint is plain text.
        if self.active.as_ref().is_some_and(|a| a.skipping) {
            return;
        }
        let name = tag_name(tag);
        let closing = tag.starts_with("</");
        if let Some(a) = self.active.as_mut().filter(|a| !a.skipping)
            && self.wrapped_until.is_none()
            && !closing
            && end < a.close_piece
            && is_inline(&name, self.pre_depth)
        {
            a.open(&mut self.out, "span");
            self.wrapped_until = Some(end.max(at));
        }
        if name == "pre" {
            self.pre_depth = if closing { self.pre_depth.saturating_sub(1) } else { self.pre_depth + 1 };
        }
        if closing {
            self.open.pop();
        } else if !VOID.contains(&name.as_str()) {
            self.open.push(name);
        }
        self.out.push_str(&cloze::strip(tag));
    }

    fn text(&mut self, text: &str) {
        // Inside an element already wrapped whole, the text needs no spans.
        let wrapped = self.wrapped_until.is_some();
        let place = Place {
            in_pre: self.pre_depth > 0,
            in_table: self
                .open
                .last()
                .is_some_and(|n| matches!(n.as_str(), "table" | "thead" | "tbody" | "tfoot" | "tr")),
        };
        let mut run = String::new();
        let mut rest = text;
        while let Some((before, marker, after)) = cloze::next_marker(rest) {
            run.push_str(before);
            rest = after;
            let index = self.next_index();
            match marker {
                Marker::Open(_) => {
                    if let Some(c) = self.clozes.get(&index) {
                        flush(&mut self.out, &mut run, self.active.as_mut().filter(|_| !wrapped), place);
                        self.active = Some(Active::new(c));
                    }
                }
                Marker::Hint => match self.active.as_mut() {
                    Some(a) if a.hint_marker == Some(index) => {
                        flush(&mut self.out, &mut run, Some(a), place);
                        a.skipping = true;
                    }
                    _ => run.push_str("::"),
                },
                Marker::Close(_) => {
                    if let Some(mut a) = self.take_if_closed_by(index) {
                        flush(&mut self.out, &mut run, Some(&mut a), place);
                        if a.first_pending {
                            a.open(&mut self.out, "span");
                            self.out.push_str("</span>");
                        }
                    }
                }
                Marker::Stray => {}
            }
        }
        run.push_str(rest);
        flush(&mut self.out, &mut run, self.active.as_mut().filter(|_| !wrapped), place);
    }

    /// Writes a maths element as one unit: TeX can't be split into spans, so
    /// every cloze active anywhere inside it wraps the whole element.
    fn maths(&mut self, element: &[Piece<'_>]) {
        // Display maths in a div is a block, so its wrappers are blocks too.
        let wrapper = match element.first() {
            Some(Piece::Tag(tag)) if tag_name(tag) == "div" => "div",
            _ => "span",
        };
        let mut wrappers = String::new();
        let mut opened = 0;
        if let Some(a) = self.active.as_mut() {
            a.open(&mut wrappers, wrapper);
            opened += 1;
        }
        let mut body = String::new();
        for piece in element {
            let mut rest = match piece {
                Piece::Tag(tag) => {
                    body.push_str(&cloze::strip(tag));
                    continue;
                }
                Piece::Text(text) => *text,
            };
            while let Some((before, marker, after)) = cloze::next_marker(rest) {
                body.push_str(before);
                rest = after;
                let index = self.next_index();
                match marker {
                    Marker::Open(_) => {
                        if let Some(c) = self.clozes.get(&index) {
                            let mut a = Active::new(c);
                            a.open(&mut wrappers, wrapper);
                            opened += 1;
                            self.active = Some(a);
                        }
                    }
                    // Inside maths `::` is TeX.
                    Marker::Hint => body.push_str("::"),
                    Marker::Close(_) => {
                        self.take_if_closed_by(index);
                    }
                    Marker::Stray => {}
                }
            }
            body.push_str(rest);
        }
        self.out.push_str(&wrappers);
        self.out.push_str(&body);
        for _ in 0..opened {
            self.out.push_str("</");
            self.out.push_str(wrapper);
            self.out.push('>');
        }
    }

    fn next_index(&mut self) -> usize {
        self.marker += 1;
        self.marker - 1
    }

    /// Ends the active cloze if the close at `index` is its own.
    fn take_if_closed_by(&mut self, index: usize) -> Option<Active> {
        self.active.take_if(|a| a.close_marker == index)
    }
}

/// A cloze whose runs are being wrapped.
struct Active {
    number: u16,
    close_marker: usize,
    close_piece: usize,
    hint_marker: Option<usize>,
    hint: Option<String>,
    first_pending: bool,
    /// After a hint separator: the hint text is dropped from the output.
    skipping: bool,
}

impl Active {
    fn new(c: &Cloze) -> Self {
        Self {
            number: c.number,
            close_marker: c.close,
            close_piece: c.close_piece,
            hint_marker: c.hint.as_ref().map(|(at, _)| *at),
            hint: c.hint.as_ref().map(|(_, text)| text.clone()),
            first_pending: true,
            skipping: false,
        }
    }

    /// Write the opening tag of a wrapper (`span`, or `div` around display
    /// maths). The first one carries `data-first` and the hint.
    fn open(&mut self, out: &mut String, tag: &str) {
        let _ = write!(out, r#"<{tag} class="kata-cloze" data-cloze="{}""#, self.number);
        if self.first_pending {
            out.push_str(r#" data-first="""#);
            if let Some(hint) = &self.hint {
                // The hint is serialised text: `&`, `<` and `>` are already
                // escaped, so only the quote is left.
                let _ = write!(out, r#" data-hint="{}""#, hint.replace('"', "&quot;"));
            }
            self.first_pending = false;
        }
        out.push('>');
    }
}

/// Where a run of text sits, for deciding whether its whitespace may be
/// wrapped.
#[derive(Clone, Copy)]
struct Place {
    in_pre: bool,
    in_table: bool,
}

/// Whether a whitespace-only run must stay unwrapped: between table parts no
/// span may go, and outside `<pre>` whitespace across a line break sits
/// between blocks. Inside `<pre>` it is part of the answer's shape, so it is
/// hidden with the rest.
fn bare_whitespace(run: &str, place: Place) -> bool {
    run.trim().is_empty() && (place.in_table || (run.contains('\n') && !place.in_pre))
}

/// Write the pending text: wrapped when inside a cloze, dropped when it is a
/// hint.
fn flush(out: &mut String, run: &mut String, active: Option<&mut Active>, place: Place) {
    if run.is_empty() {
        return;
    }
    match active {
        Some(a) if a.skipping => {}
        Some(a) if !bare_whitespace(run, place) => {
            a.open(out, "span");
            out.push_str(run);
            out.push_str("</span>");
        }
        _ => out.push_str(run),
    }
    run.clear();
}

/// The first pass: pairs each opener with its own close, and decides
/// whether its hint separator starts a `data-hint`. An opener whose close was
/// lost (moved into an attribute, or removed with unsafe markup) is dropped,
/// so it can never wrap the rest of the card. So is one whose close Markdown
/// moved elsewhere with a footnote's text, which would wrap whatever lies
/// between. Keyed by the opener's marker index. Linear: each hint's text is
/// read only up to the next marker.
fn pair<'a>(pieces: &[Piece<'a>], ends: &[usize], numbers: &[u16]) -> HashMap<usize, Cloze> {
    struct Seen<'a> {
        piece: usize,
        marker: Marker,
        /// Inside code or maths, where `::` is part of the answer.
        literal: bool,
        /// For a hint: the text after it, up to the next marker.
        tail: Option<&'a str>,
        /// The text before it, back to the previous marker or its piece's start.
        lead: &'a str,
        /// The footnote it sits in, by the piece that starts it, if any.
        footnote: Option<usize>,
    }
    let footnote_id = format!("{ID_PREFIX}fn-");
    let mut seen: Vec<Seen<'a>> = Vec::new();
    let mut code_depth = 0usize;
    let mut maths_until: Option<usize> = None;
    // The footnotes open around the next piece: where each starts and ends.
    let mut footnotes: Vec<(usize, usize)> = Vec::new();
    for (piece, p) in pieces.iter().enumerate() {
        if maths_until.is_some_and(|end| piece > end) {
            maths_until = None;
        }
        while footnotes.last().is_some_and(|&(_, end)| piece > end) {
            footnotes.pop();
        }
        if let Piece::Tag(tag) = p
            && tag.starts_with("<li")
            && tag_name(tag) == "li"
            && attribute(tag, "id").is_some_and(|id| id.starts_with(&footnote_id))
        {
            footnotes.push((piece, ends[piece]));
        }
        match p {
            Piece::Tag(tag) if maths_until.is_none() && is_maths(tag) => {
                maths_until = Some(ends[piece]);
            }
            Piece::Tag(tag) => code_depth = next_code_depth(code_depth, tag),
            Piece::Text(text) => {
                let mut rest: &'a str = text;
                while let Some((lead, marker, after)) = cloze::next_marker(rest) {
                    let tail = (marker == Marker::Hint)
                        .then(|| &after[..after.find([OPEN, HINT, CLOSE]).unwrap_or(after.len())]);
                    let literal = code_depth > 0 || maths_until.is_some();
                    let footnote = footnotes.last().map(|&(start, _)| start);
                    seen.push(Seen { piece, marker, literal, tail, lead, footnote });
                    rest = after;
                }
            }
        }
    }
    let mut clozes = HashMap::new();
    let mut open: Option<(usize, u32)> = None;
    let mut hint: Option<usize> = None;
    for (i, s) in seen.iter().enumerate() {
        match s.marker {
            Marker::Open(number) => {
                open = Some((i, number));
                hint = None;
            }
            Marker::Hint => hint = Some(i),
            Marker::Close(occurrence) => {
                let Some((at, _)) = open.take_if(|(_, n)| *n == occurrence) else { continue };
                let number = usize::try_from(occurrence - 1).ok().and_then(|n| numbers.get(n));
                let Some(&number) = number.filter(|_| seen[at].footnote == s.footnote) else { continue };
                // A hint counts in prose when its close comes straight after
                // it, past nothing but text and inline tags it closes itself.
                let hint = hint.take().filter(|h| h + 1 == i).and_then(|h| {
                    let h_seen = &seen[h];
                    let tail = h_seen.tail.filter(|_| !h_seen.literal)?;
                    let text = if h_seen.piece == s.piece {
                        tail.to_owned()
                    } else {
                        hint_across(pieces, h_seen.piece, s.piece, tail, s.lead)?
                    };
                    Some((h, text))
                });
                clozes.insert(at, Cloze { number, occurrence, close: i, close_piece: s.piece, hint });
            }
            Marker::Stray => {}
        }
    }
    clozes
}

/// The text of a hint running from piece `from` (whose text after the
/// marker is `tail`) to its close in piece `to` (whose text before it is
/// `lead`), if every element between opens and closes between them, none is
/// maths and none carries an `id`. Otherwise the hint can't stand: an
/// element left open or closed past it (a line break or an image never
/// closes; a paragraph ends past it), maths, or the target of a link
/// elsewhere (a footnote reference, whose note links back to it). The
/// pieces between hold no marker, so each is read by one hint at most.
fn hint_across(pieces: &[Piece<'_>], from: usize, to: usize, tail: &str, lead: &str) -> Option<String> {
    let mut text = tail.to_owned();
    let mut depth = 0usize;
    for piece in pieces.iter().take(to).skip(from + 1) {
        match piece {
            Piece::Text(t) => text.push_str(t),
            Piece::Tag(tag) if is_maths(tag) || attribute(tag, "id").is_some() || never_closes(tag) => {
                return None;
            }
            Piece::Tag(tag) if tag.starts_with("</") => depth = depth.checked_sub(1)?,
            Piece::Tag(_) => depth += 1,
        }
    }
    text.push_str(lead);
    (depth == 0).then_some(text)
}

/// Whether `tag` opens a maths element (its class list holds `kata-math`).
fn is_maths(tag: &str) -> bool {
    !tag.starts_with("</")
        && attribute(tag, "class")
            .is_some_and(|classes| classes.split_ascii_whitespace().any(|c| c == math::CLASS))
}

/// The value of the attribute `name` in a serialised start tag, in one
/// pass. The serialiser lowercases names, double-quotes every value and
/// escapes a `"` in one, so a space outside quotes starts a name, never
/// text inside another attribute's value.
fn attribute<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let mut quoted = false;
    for (at, byte) in tag.bytes().enumerate() {
        match byte {
            b'"' => quoted = !quoted,
            // A space is one byte, so `at + 1` is a character boundary.
            b' ' if !quoted => {
                if let Some(value) =
                    tag[at + 1..].strip_prefix(name).and_then(|rest| rest.strip_prefix("=\""))
                {
                    return value.split_once('"').map(|(value, _)| value);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `tag` opens an element with no end tag (a line break, an image).
/// Counted as open, it could be balanced by the close of an element opened
/// before a hint, and the hint would then drop both.
fn never_closes(tag: &str) -> bool {
    !tag.starts_with("</") && VOID.contains(&tag_name(tag).as_str())
}

/// For each piece, the index of the piece that ends it: an element's closing
/// tag, or the piece itself for text, void elements and closing tags. An
/// element that never closes runs to the last piece. One pass with a stack,
/// so every lookup after it is O(1).
fn element_ends(pieces: &[Piece<'_>]) -> Vec<usize> {
    let mut ends: Vec<usize> = (0..pieces.len()).collect();
    let mut open: Vec<(String, usize)> = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        let Piece::Tag(tag) = piece else { continue };
        let name = tag_name(tag);
        if tag.starts_with("</") {
            // Sanitised HTML is balanced, so this pops only the matching tag;
            // anything left open above it closes here too.
            while let Some((top, at)) = open.pop() {
                ends[at] = i;
                if top == name {
                    break;
                }
            }
        } else if !VOID.contains(&name.as_str()) {
            open.push((name, i));
        }
    }
    for (_, at) in open {
        ends[at] = pieces.len().saturating_sub(1);
    }
    ends
}

/// Elements with no closing tag: every one the serialiser writes without
/// one, whether or not the sanitiser allows it today.
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "img", "input", "keygen",
    "link", "meta", "param", "source", "track", "wbr",
];

/// Whether a span may wrap the element whole: inline elements only. `code`
/// counts only outside `<pre>`, where it is inline code rather than a block.
fn is_inline(name: &str, pre_depth: usize) -> bool {
    const INLINE: &[&str] = &[
        "a", "abbr", "b", "br", "del", "em", "i", "img", "input", "ins", "kbd", "mark", "q", "s", "samp",
        "small", "span", "strong", "sub", "sup", "u", "var",
    ];
    INLINE.contains(&name) || (name == "code" && pre_depth == 0)
}

/// A tag's name, lowercased.
fn tag_name(tag: &str) -> String {
    tag.trim_start_matches('<')
        .trim_start_matches('/')
        .split(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// How deep inside `<code>` or `<pre>` the text after `tag` is.
fn next_code_depth(depth: usize, tag: &str) -> usize {
    if !matches!(tag_name(tag).as_str(), "code" | "pre") {
        depth
    } else if tag.starts_with("</") {
        depth.saturating_sub(1)
    } else {
        depth + 1
    }
}

/// Splits serialised HTML into tags and text. A `>` inside a double-quoted
/// attribute value doesn't end the tag.
fn split(html: &str) -> Vec<Piece<'_>> {
    let bytes = html.as_bytes();
    let mut pieces = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            let mut quoted = false;
            while j < bytes.len() && (quoted || bytes[j] != b'>') {
                if bytes[j] == b'"' {
                    quoted = !quoted;
                }
                j += 1;
            }
            let end = (j + 1).min(bytes.len());
            pieces.push(Piece::Tag(&html[i..end]));
            i = end;
        } else {
            let end = html[i..].find('<').map_or(html.len(), |k| i + k);
            pieces.push(Piece::Text(&html[i..end]));
            i = end;
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Segmenting deep nesting in a cloze grows linearly, whatever is done
    /// at each level: tags alone, text, one hint across every level, or a
    /// cloze at each. Timed here, on HTML as the sanitiser writes it,
    /// because a field this deep shows its raw HTML as text, so `segment`
    /// never sees the nesting (found by review).
    #[test]
    fn deep_elements_inside_a_cloze_are_linear() {
        let inputs: [fn(usize) -> String; 5] = [
            |n| format!("<p>{OPEN}1{OPEN}{}x{}{CLOSE}1{CLOSE}</p>", "<em>".repeat(n), "</em>".repeat(n)),
            |n| format!("<p>{OPEN}1{OPEN}{}x{CLOSE}1{CLOSE}{}</p>", "<em>".repeat(n), "</em>".repeat(n)),
            |n| format!("<p>{OPEN}1{OPEN}{}{CLOSE}1{CLOSE}{}</p>", "<em>x".repeat(n), "</em>".repeat(n)),
            |n| {
                format!(
                    "<p>{OPEN}1{OPEN}a{HINT}{}{CLOSE}1{CLOSE}{}</p>",
                    "<em>x".repeat(n),
                    "</em>".repeat(n)
                )
            },
            |n| {
                format!(
                    "<p>{}{}</p>",
                    format!("<em>{OPEN}1{OPEN}x{CLOSE}1{CLOSE}").repeat(n),
                    "</em>".repeat(n)
                )
            },
        ];
        for input in inputs {
            let (small, large) = (input(2_500), input(20_000));
            let (html, placed) = crate::timing::assert_grows_linearly(&small, &large, |h| segment(h, &[1]));
            assert!(html.contains("kata-cloze") && !placed.is_empty(), "no cloze made");
        }
    }

    /// Many clozes whose hints cross tags grow linearly: each hint reads
    /// only its own pieces.
    #[test]
    fn many_hints_across_tags_are_linear() {
        let input = |n: usize| {
            format!("<p>{}</p>", format!("{OPEN}1{OPEN}a{HINT}<em>b</em>c{CLOSE}1{CLOSE} ").repeat(n))
        };
        let (html, _) =
            crate::timing::assert_grows_linearly(&input(2_500), &input(20_000), |h| segment(h, &[1]));
        assert!(html.contains(r#"data-hint="bc""#), "no hint made");
    }

    #[test]
    fn many_hints_are_linear() {
        let html = HINT.to_string().repeat(200_000);
        let start = crate::timing::Stopwatch::now();
        assert_eq!(segment(&html, &[]).0, "::".repeat(200_000));
        assert!(start.elapsed() < Duration::from_secs(1), "took {:?}", start.elapsed());
    }

    /// Every element the sanitiser lets through, written where it may
    /// stand, comes out; one written with no end tag is known to have none,
    /// so a hint never counts it as still open.
    #[test]
    fn every_allowed_element_without_an_end_tag_is_known() {
        let sanitiser = crate::sanitise::Sanitiser::new();
        for &name in crate::sanitise::TAGS {
            let within = match name {
                "td" | "th" => "<table><tbody><tr>",
                "tr" => "<table><tbody>",
                "col" => "<table><colgroup>",
                "thead" | "tbody" | "tfoot" | "caption" | "colgroup" => "<table>",
                _ => "",
            };
            let html = sanitiser.clean(&format!("{within}<{name}>x"));
            let (start, with_attributes) = (format!("<{name}>"), format!("<{name} "));
            assert!(html.contains(&start) || html.contains(&with_attributes), "{name} went: {html}");
            if !html.contains(&format!("</{name}>")) {
                assert!(VOID.contains(&name), "{name}: {html}");
            }
        }
    }

    #[test]
    fn a_stray_marker_in_a_tag_keeps_the_tag_whole() {
        let html = format!(r#"<a title="{OPEN}">x</a> " onclick="y""#);
        assert_eq!(segment(&html, &[]).0, r#"<a title="">x</a> " onclick="y""#);
    }
}
