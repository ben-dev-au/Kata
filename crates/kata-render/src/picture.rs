// SPDX-License-Identifier: AGPL-3.0-or-later
//! Picture cards: a picture with boxes over the parts it asks.
//!
//! The front is Markdown. Its first line holding only an image is the
//! picture, each `{{c1::image-occlusion:rect:left=.1:…}}` is a box (the text
//! Anki keeps its shapes as, so its cards read as they are), and the rest is
//! the question. The page reads the same text (`app/src/card/picture.ts`);
//! both are held to `app/src/core/picture-cases.json`.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::num::NonZeroU16;

/// What makes a cloze a box.
const MARK: &str = "::image-occlusion:";
/// The most questions one box may be part of.
const MAX_NUMBERS: usize = 100;
/// A label's height when it doesn't say, as part of the picture's.
const LABEL_HEIGHT: f64 = 0.05;

/// A picture card's front, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture<'a> {
    /// The front's Markdown without its picture and boxes.
    pub question: String,
    pub image: Option<Image<'a>>,
    /// The boxes that could be read, in the order written.
    pub boxes: Vec<PictureBox<'a>>,
    /// The text of each box that couldn't: it asks nothing.
    pub broken: Vec<&'a str>,
}

/// The picture: a Markdown image alone on its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image<'a> {
    /// The line as written.
    pub line: &'a str,
    pub alt: String,
    pub src: &'a str,
}

/// One shape over the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureBox<'a> {
    /// The questions it is asked in; none for a label or a plain cover.
    pub numbers: BTreeSet<NonZeroU16>,
    pub form: Form,
    /// Left, top, width and height, as percentages of the picture's own
    /// width and height. A label has no width: its height is its letters'.
    pub at: [f64; 4],
    /// Degrees turned clockwise about its top left corner.
    pub turn: f64,
    /// Whether it stays covered while another box is asked.
    pub covers: bool,
    /// The part's name, or a label's words.
    pub name: String,
    /// The box as written.
    pub text: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    Rect,
    Ellipse,
    /// Its corners, across then down, as percentages of its own size.
    Polygon(Vec<f64>),
    Text,
}

impl Form {
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Polygon(_) => "polygon",
            Self::Text => "text",
        }
    }
}

impl<'a> Picture<'a> {
    #[must_use]
    pub fn read(front: &'a str) -> Self {
        let mut picture =
            Self { question: String::new(), image: None, boxes: Vec::new(), broken: Vec::new() };
        let mut kept: Vec<Cow<'a, str>> = Vec::new();
        // Whether a line was just taken out, so the blank ones around it close up.
        let mut taken = false;
        for line in front.lines() {
            if picture.image.is_none()
                && let Some(image) = image_line(line)
            {
                picture.image = Some(image);
                taken = true;
                continue;
            }
            let rest = picture.take_boxes(line);
            let blank = rest.trim().is_empty();
            if blank && matches!(rest, Cow::Owned(_)) {
                taken = true;
            } else if !(blank && taken && kept.last().is_none_or(|l| l.trim().is_empty())) {
                taken &= blank;
                kept.push(rest);
            }
        }
        let start = kept.iter().position(|l| !l.trim().is_empty()).unwrap_or(kept.len());
        kept[start..].join("\n").trim_end().clone_into(&mut picture.question);
        picture
    }

    /// `line` without its boxes, which are read on the way.
    fn take_boxes(&mut self, line: &'a str) -> Cow<'a, str> {
        let mut out = String::new();
        let mut at = 0;
        while let Some(found) = next_box(line, at) {
            out.push_str(&line[at..found.start]);
            match read_box(line, &found) {
                Some(shape) => self.boxes.push(shape),
                None => self.broken.push(&line[found.start..found.end]),
            }
            at = found.end;
        }
        if at == 0 {
            return Cow::Borrowed(line);
        }
        out.push_str(&line[at..]);
        Cow::Owned(out)
    }

    /// What the card says, for a search: its question, its picture's words,
    /// and its boxes' names, a line each.
    #[must_use]
    pub fn words(&self) -> String {
        let image = self.image.iter().map(|i| i.line);
        let names = self.boxes.iter().map(|b| b.name.as_str());
        std::iter::once(self.question.as_str()).chain(image).chain(names).collect::<Vec<_>>().join("\n")
    }

    /// The names of the boxes question `number` asks, each once, in order.
    #[must_use]
    pub fn names(&self, number: NonZeroU16) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for asked in self.boxes.iter().filter(|b| b.numbers.contains(&number)) {
            if !asked.name.is_empty() && !names.contains(&asked.name.as_str()) {
                names.push(&asked.name);
            }
        }
        names
    }
}

/// The questions a picture card asks: the numbers of the boxes that can be
/// read.
#[must_use]
pub fn picture_numbers(front: &str) -> BTreeSet<NonZeroU16> {
    let mut numbers = BTreeSet::new();
    let mut pictured = false;
    for line in front.lines() {
        // The picture's own line is only its address and its words.
        if !pictured && image_line(line).is_some() {
            pictured = true;
            continue;
        }
        let mut at = 0;
        while let Some(found) = next_box(line, at) {
            if let Some(shape) = read_box(line, &found) {
                numbers.extend(shape.numbers);
            }
            at = found.end;
        }
    }
    numbers
}

/// `text` without its boxes, broken ones too, and the lines they leave
/// empty: what a list may show of a card without giving an answer away.
/// `cut`: the text is only the start of its field, so one still being
/// written at its end goes too.
#[must_use]
pub fn without_boxes(text: &str, cut: bool) -> Cow<'_, str> {
    let end = match text.rfind("{{c") {
        Some(at) if cut && !text[at..].contains("}}") => at,
        _ => text.len(),
    };
    let text = &text[..end];
    if !text.contains(MARK) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (from, mut at) = (out.len(), 0);
        while let Some(found) = next_box(line, at) {
            out.push_str(&line[at..found.start]);
            at = found.end;
        }
        out.push_str(&line[at..]);
        if at > 0 && out[from..].trim().is_empty() {
            out.truncate(from);
        }
    }
    let kept = out.trim_end_matches('\n').len();
    if !text.ends_with('\n') {
        out.truncate(kept);
    }
    Cow::Owned(out)
}

/// The picture with its boxes over it, from `img`, its image as the
/// sanitiser left it. Every value is a number Kata read or text it escapes.
pub(crate) fn picture_html(img: &str, boxes: &[PictureBox<'_>]) -> String {
    let mut out = String::with_capacity(img.len() + boxes.len() * 120 + 40);
    out.push_str("<div class=\"kata-picture\">");
    out.push_str(img);
    for shape in boxes {
        out.push_str("<span class=\"kata-box\"");
        if !shape.numbers.is_empty() {
            attribute(&mut out, "box", shape.numbers.iter());
        }
        attribute(&mut out, "form", [shape.form.name()]);
        attribute(&mut out, "at", shape.at);
        if shape.turn != 0.0 {
            attribute(&mut out, "turn", [shape.turn]);
        }
        if let Form::Polygon(points) = &shape.form {
            attribute(&mut out, "points", points);
        }
        if shape.covers {
            out.push_str(" data-covers=\"\"");
        }
        if !shape.name.is_empty() {
            out.push_str(" data-name=\"");
            // Writing to a String can't fail.
            let _ = crate::html::escape_into(&mut out, &shape.name);
            out.push('"');
        }
        out.push_str("></span>");
    }
    out.push_str("</div>\n");
    out
}

/// Adds ` data-<name>="<values, a space between>"`.
fn attribute(out: &mut String, name: &str, values: impl IntoIterator<Item: std::fmt::Display>) {
    let _ = write!(out, " data-{name}=\"");
    for (i, value) in values.into_iter().enumerate() {
        let _ = write!(out, "{}{value}", if i == 0 { "" } else { " " });
    }
    out.push('"');
}

/// `text` as a value in a box: on one line, with the marks that would end
/// the value or the box written after a backslash.
#[must_use]
pub fn box_value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.trim().chars() {
        match c {
            ':' | '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// `line` as the card's picture: `![alt](address)` and nothing else.
fn image_line(line: &str) -> Option<Image<'_>> {
    let line = line.trim();
    let rest = line.strip_prefix("![")?;
    let mut alt = String::new();
    let mut chars = rest.char_indices();
    let end = loop {
        match chars.next()? {
            (at, ']') => break at,
            (_, '\\') => {
                let (_, c) = chars.next()?;
                if !c.is_ascii_punctuation() {
                    alt.push('\\');
                }
                alt.push(c);
            }
            (_, c) => alt.push(c),
        }
    };
    let src = rest[end + 1..].strip_prefix('(')?.strip_suffix(')')?;
    let plain = !src.is_empty() && !src.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')'));
    plain.then_some(Image { line, alt, src })
}

/// Where a box sits in its line.
struct Found {
    start: usize,
    /// Just after `{{c`.
    numbers: usize,
    /// Just after [`MARK`].
    content: usize,
    /// Where its content ends, if the box is closed.
    close: Option<usize>,
    end: usize,
}

/// The next box in `line` from `from`. Another opener, or the end of the
/// line, before its `}}` leaves it unclosed.
fn next_box(line: &str, from: usize) -> Option<Found> {
    let bytes = line.as_bytes();
    let mut at = from;
    loop {
        let start = at + line[at..].find("{{c")?;
        let numbers = start + 3;
        let digits = bytes[numbers..].iter().take_while(|b| b.is_ascii_digit() || **b == b',').count();
        if !line[numbers + digits..].starts_with(MARK) {
            at = numbers + digits;
            continue;
        }
        let content = numbers + digits + MARK.len();
        let mut i = content;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 1,
                b'}' if bytes.get(i + 1) == Some(&b'}') => {
                    return Some(Found { start, numbers, content, close: Some(i), end: i + 2 });
                }
                b'{' if bytes.get(i + 1) == Some(&b'{') => break,
                _ => {}
            }
            i += 1;
        }
        return Some(Found { start, numbers, content, close: None, end: i.min(bytes.len()) });
    }
}

/// The box found, or `None` when it can't be read.
fn read_box<'a>(line: &'a str, found: &Found) -> Option<PictureBox<'a>> {
    let numbers = read_numbers(&line[found.numbers..found.content - MARK.len()])?;
    let mut parts = split_values(&line[found.content..found.close?]).into_iter();
    let form = parts.next()?;
    let mut values = Values::default();
    let mut last: Option<&'static str> = None;
    for part in parts {
        // A colon written plainly, as older cards have them, is part of the
        // words it stands in.
        match part.split_once('=') {
            Some((name, value)) if Values::NAMES.contains(&name) => {
                last = Values::NAMES.into_iter().find(|n| *n == name);
                values.set(name, value.to_owned());
            }
            Some((name, _)) if is_name(name) => last = None,
            _ => {
                if let Some(name @ ("text" | "name")) = last {
                    values.add(name, part);
                }
            }
        }
    }
    let within = |name| values.number(name).filter(|n| (-1.0..=2.0).contains(n));
    let size = |name| values.number(name).filter(|n| *n > 0.0 && *n <= 3.0);
    let (left, top) = (within("left")?, within("top")?);
    let (form, width, height) = match form {
        "rect" => (Form::Rect, size("width")?, size("height")?),
        "ellipse" => (Form::Ellipse, size("rx")? * 2.0, size("ry")? * 2.0),
        "polygon" => corners(values.get("points")?)?,
        "text" => {
            let height = if values.get("fs").is_some() { size("fs")? } else { LABEL_HEIGHT };
            let scale = if values.get("scale").is_some() { size("scale")? } else { 1.0 };
            (Form::Text, 0.0, height * scale)
        }
        _ => return None,
    };
    let turn = if values.get("angle").is_some() { values.number("angle")? % 10_000.0 } else { 0.0 };
    let name =
        values.get(if form == Form::Text { "text" } else { "name" }).map_or_else(String::new, unescape);
    Some(PictureBox {
        numbers: if form == Form::Text { BTreeSet::new() } else { numbers },
        form,
        at: [left, top, width, height].map(percent),
        turn: percent(turn * 0.000_36),
        covers: values.get("oi") == Some("1"),
        name: name.trim().to_owned(),
        text: &line[found.start..found.end],
    })
}

/// `1`, `1,2`, or `0` for a box that asks nothing.
fn read_numbers(text: &str) -> Option<BTreeSet<NonZeroU16>> {
    if text == "0" {
        return Some(BTreeSet::new());
    }
    if text.bytes().filter(|b| *b == b',').count() >= MAX_NUMBERS {
        return None;
    }
    text.split(',').map(|n| n.parse().ok()).collect()
}

/// `text` at each colon not after a backslash.
fn split_values(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut i) = (0, 0);
    let bytes = text.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b':' => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&text[start..]);
    parts
}

/// Whether `text` could name a property, one Kata doesn't know among them.
fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 32 && text.bytes().all(|b| b.is_ascii_lowercase())
}

/// The properties Kata reads, as written.
#[derive(Default)]
struct Values([Option<String>; 13]);

impl Values {
    const NAMES: [&'static str; 13] = [
        "left", "top", "width", "height", "rx", "ry", "points", "angle", "fs", "scale", "text", "name", "oi",
    ];

    fn place(name: &str) -> Option<usize> {
        Self::NAMES.iter().position(|n| *n == name)
    }

    fn set(&mut self, name: &str, value: String) {
        if let Some(at) = Self::place(name) {
            self.0[at] = Some(value);
        }
    }

    fn add(&mut self, name: &str, more: &str) {
        if let Some(value) = Self::place(name).and_then(|at| self.0[at].as_mut()) {
            value.push(':');
            value.push_str(more);
        }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0[Self::place(name)?].as_deref()
    }

    fn number(&self, name: &str) -> Option<f64> {
        number(self.get(name)?)
    }
}

/// A plain decimal, `.25` or `-3.5`: no exponent, no words such as `inf`.
fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let plain = text.len() <= 32
        && digits.bytes().any(|b| b.is_ascii_digit())
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if plain { text.parse().ok() } else { None }
}

/// A shape's corners as parts of its own size, and that size.
fn corners(text: &str) -> Option<(Form, f64, f64)> {
    let mut points: Vec<(f64, f64)> = Vec::new();
    for pair in text.split_ascii_whitespace() {
        let (x, y) = pair.split_once(',')?;
        let near = |n: &f64| (-3.0..=3.0).contains(n);
        points.push((number(x).filter(near)?, number(y).filter(near)?));
    }
    if points.len() < 3 {
        return None;
    }
    let least = points.iter().fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
    let most = points.iter().fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
    let (width, height) = (most.0 - least.0, most.1 - least.1);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let within = points
        .iter()
        .flat_map(|(x, y)| [percent((x - least.0) / width), percent((y - least.1) / height)])
        .collect();
    Some((Form::Polygon(within), width, height))
}

/// A part of one as a percentage, to three places: finer than a pixel on
/// any screen, and the same digits on every device.
fn percent(part: f64) -> f64 {
    (part * 100_000.0).round() / 1_000.0 + 0.0
}

/// A value as meant: only a mark [`box_value`] writes after a backslash
/// loses it, as older cards hold backslashes written plainly.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(&next @ (':' | '\\' | '{' | '}')) if c == '\\' => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_reads_back() {
        for name in ["Nucleus", "a:b", "{{c1::x}}", "}}", "\\", "a\\:b", "é 日本 🙂", "=", "c1,2"] {
            let front = format!(
                "{{{{c1::image-occlusion:rect:left=0:top=0:width=.1:height=.1:name={}}}}}",
                box_value(name)
            );
            let picture = Picture::read(&front);
            assert_eq!(picture.boxes.len(), 1, "{front}");
            assert_eq!(picture.boxes[0].name, name, "{front}");
            assert_eq!(picture.boxes[0].text, front);
        }
        assert_eq!(box_value(" two\nlines\u{2028}here "), "two lines here");
    }

    #[test]
    fn names_are_each_said_once() {
        let at = "left=0:top=0:width=.1:height=.1";
        let front = format!(
            "{{{{c1::image-occlusion:rect:{at}:name=A}}}}{{{{c1::image-occlusion:rect:{at}:name=A}}}}{{{{c1::image-occlusion:rect:{at}}}}}{{{{c1,2::image-occlusion:rect:{at}:name=B}}}}"
        );
        let picture = Picture::read(&front);
        assert_eq!(picture.names(NonZeroU16::new(1).unwrap()), ["A", "B"]);
        assert_eq!(picture.names(NonZeroU16::new(2).unwrap()), ["B"]);
    }
}
