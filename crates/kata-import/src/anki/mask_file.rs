// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shapes in one of Image Occlusion Enhanced's mask files: an SVG drawn
//! as wide as its picture, each shape named for the note that asks it.
//! Read all or nothing, since a card short of a shape would give an answer
//! away or lose a question without a word.

use std::fmt::Write as _;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::masks::NoteId;
use super::path::{Point, numbers, outlines, points};

/// More shapes than this isn't a picture marked by hand.
const MAX_SHAPES: usize = 2_000;
/// Groups inside one another past this aren't any editor's.
const MAX_DEPTH: usize = 100;
/// How many corners an oval that is turned or slanted becomes.
const CORNERS: u32 = 32;

/// How far a drawing's size may be from its view box's shape: whole pixels
/// round it.
const SHAPE_SLIP: f64 = 0.01;

/// One shape, as a box's text writes it: `rect:left=.1:…`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Mask {
    pub id: NoteId,
    pub shape: String,
}

/// Every shape in `svg`, in the order drawn; `None` when one of them can't
/// be read or belongs to no note, as a label drawn beside them does.
pub(super) fn read(svg: &str) -> Option<Vec<Mask>> {
    let mut reader = Reader::from_str(svg);
    let mut masks: Vec<Mask> = Vec::new();
    let mut frame: Option<Frame> = None;
    let mut open: Vec<Group> = Vec::new();
    let mut ended = false;
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let opens = matches!(event, Event::Start(_));
                let name = e.local_name();
                match (name.as_ref(), &frame) {
                    ("svg", None) if opens => {
                        frame = Some(Frame::of(e)?);
                        open.push(Group { id: None, place: Affine::NONE });
                    }
                    (_, None) => return None,
                    (_, Some(_)) if ended => return None,
                    ("g", Some(_)) => {
                        if opens {
                            if open.len() > MAX_DEPTH {
                                return None;
                            }
                            open.push(open.last()?.within(e)?);
                        }
                    }
                    ("defs" | "style", Some(_)) => {
                        if opens && moves(&reader.read_text(e.name()).ok()?) {
                            return None;
                        }
                    }
                    ("title" | "desc" | "metadata", Some(_)) => {
                        if opens {
                            reader.read_to_end(e.name()).ok()?;
                        }
                    }
                    (shape, Some(frame)) => {
                        let group = open.last()?.within(e)?;
                        let id = group.id?;
                        for shape in draw(shape, e, &group.place.then(&frame.0))? {
                            masks.push(Mask { id: id.clone(), shape });
                        }
                        if masks.len() > MAX_SHAPES {
                            return None;
                        }
                        if opens {
                            reader.read_to_end(e.name()).ok()?;
                        }
                    }
                }
            }
            Event::End(_) => {
                open.pop()?;
                ended = open.is_empty();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    ended.then_some(masks)
}

/// Whether `css` sets where a shape is or how large, which only the shape's
/// own attributes are read for; the add-on's styles, if any, only paint.
fn moves(css: &str) -> bool {
    const PLACES: [&str; 14] = [
        "x",
        "y",
        "width",
        "height",
        "cx",
        "cy",
        "r",
        "rx",
        "ry",
        "d",
        "translate",
        "rotate",
        "scale",
        "zoom",
    ];
    let css = uncommented(&unremarked(&css.to_ascii_lowercase()));
    css.contains("@import")
        || css.split(['{', '}', ';']).filter_map(|set| set.split_once(':')).any(|(name, _)| {
            let name = name.trim_end().rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).next();
            name.is_some_and(|name| {
                PLACES.contains(&name) || (name.ends_with("transform") && name != "text-transform")
            })
        })
}

/// `css` without the file's own remarks, which come out before it is read.
fn unremarked(css: &str) -> String {
    let mut parts = css.split("<!--");
    let first = parts.next().unwrap_or_default().to_owned();
    // Marked as text only, it has none.
    if first.contains("<![cdata[") {
        return css.to_owned();
    }
    parts.fold(first, |out, part| out + " " + part.split_once("-->").map_or("", |(_, after)| after))
}

/// `css` without its comments and what it has in quotes, neither of which
/// sets anything. Quotes left open end with their line.
fn uncommented(css: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(css.len()), css);
    while let Some(at) = rest.find(['/', '"', '\'']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        if let Some(comment) = from.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, after)| after);
        } else if let Some(after) = from.strip_prefix('/') {
            out.push('/');
            rest = after;
        } else {
            let (quote, quoted) = from.split_at(1);
            out.push_str(quote);
            let mut is_typed = false;
            let end = quoted.find(|c: char| {
                let ends = !is_typed && (quote.starts_with(c) || c == '\n');
                is_typed = c == '\\' && !is_typed;
                ends
            });
            rest = end.map_or("", |end| &quoted[end + 1..]);
        }
        out.push(' ');
    }
    out + rest
}

/// A group being read: the note it belongs to, and where it is moved to.
struct Group {
    id: Option<NoteId>,
    place: Affine,
}

impl Group {
    /// The element `e` inside this one: a name of its own wins.
    fn within(&self, e: &BytesStart<'_>) -> Option<Group> {
        if value(e, "style")?.is_some_and(|css| moves(&css)) {
            return None;
        }
        let id = value(e, "id")?.and_then(|id| NoteId::read(&id)).or_else(|| self.id.clone());
        let place = match value(e, "transform")? {
            Some(list) => Affine::read(&list)?.then(&self.place),
            None => self.place,
        };
        Some(Group { id, place })
    }
}

/// What makes a place in the file a part of the picture's width and height.
struct Frame(Affine);

impl Frame {
    /// None for a drawing moved whole, or shown with space beside it as its
    /// size and its view box differ in shape: the add-on's lie over the
    /// picture edge to edge.
    fn of(svg: &BytesStart<'_>) -> Option<Frame> {
        if value(svg, "transform")?.is_some() || value(svg, "style")?.is_some_and(|css| moves(&css)) {
            return None;
        }
        let [x, y, width, height] = match value(svg, "viewBox")? {
            Some(list) => numbers(&list)?.try_into().ok()?,
            None => [0.0, 0.0, length(svg, "width")??, length(svg, "height")??],
        };
        let is_stretched =
            value(svg, "preserveAspectRatio")?.is_some_and(|fit| fit.trim_start().starts_with("none"));
        // One in parts of the page (`100%`) says nothing of its shape.
        let size = (length(svg, "width").flatten(), length(svg, "height").flatten());
        if let (Some(across), Some(down)) = size
            && !is_stretched
            && (across * height - down * width).abs() > SHAPE_SLIP * (down * width).abs()
        {
            return None;
        }
        (width > 0.0 && height > 0.0)
            .then(|| Frame(Affine([1.0 / width, 0.0, 0.0, 1.0 / height, -x / width, -y / height])))
    }
}

/// An attribute's text: `Some(None)` when there is none, `None` when it
/// can't be read.
#[allow(clippy::option_option, reason = "none there and one that can't be read are told apart")]
fn value(e: &BytesStart<'_>, name: &str) -> Option<Option<String>> {
    let Some(attribute) = e.try_get_attribute(name).ok()? else { return Some(None) };
    let text = quick_xml::escape::unescape(&attribute.value).ok()?.into_owned();
    Some(Some(text))
}

/// A length in the file's own units.
#[allow(clippy::option_option, reason = "as `value`")]
fn length(e: &BytesStart<'_>, name: &str) -> Option<Option<f64>> {
    let Some(text) = value(e, name)? else { return Some(None) };
    let text = text.trim();
    let number: f64 = text.strip_suffix("px").unwrap_or(text).trim_end().parse().ok()?;
    number.is_finite().then_some(Some(number))
}

/// The boxes an element makes: one, or one for each outline of a path.
#[allow(clippy::many_single_char_names, reason = "as SVG and its maths name them")]
fn draw(name: &str, e: &BytesStart<'_>, place: &Affine) -> Option<Vec<String>> {
    let at = |name| Some(length(e, name)?.unwrap_or(0.0));
    let size = |name| length(e, name)?.filter(|n| *n > 0.0);
    match name {
        "rect" => {
            let (x, y, width, height) = (at("x")?, at("y")?, size("width")?, size("height")?);
            if place.square() {
                let (a, b) = (place.of((x, y)), place.of((x + width, y + height)));
                return Some(vec![written(
                    "rect",
                    &[
                        ("left", a.0.min(b.0)),
                        ("top", a.1.min(b.1)),
                        ("width", (a.0 - b.0).abs()),
                        ("height", (a.1 - b.1).abs()),
                    ],
                )]);
            }
            Some(vec![polygon(&[(x, y), (x + width, y), (x + width, y + height), (x, y + height)], place)])
        }
        "ellipse" | "circle" => {
            let centre = (at("cx")?, at("cy")?);
            let (rx, ry) =
                if name == "circle" { (size("r")?, size("r")?) } else { (size("rx")?, size("ry")?) };
            if place.square() {
                let (a, b) =
                    (place.of((centre.0 - rx, centre.1 - ry)), place.of((centre.0 + rx, centre.1 + ry)));
                return Some(vec![written(
                    "ellipse",
                    &[
                        ("left", a.0.min(b.0)),
                        ("top", a.1.min(b.1)),
                        ("rx", (a.0 - b.0).abs() / 2.0),
                        ("ry", (a.1 - b.1).abs() / 2.0),
                    ],
                )]);
            }
            let corner = |i: u32| {
                let turn = std::f64::consts::TAU * f64::from(i) / f64::from(CORNERS);
                (centre.0 + rx * turn.cos(), centre.1 + ry * turn.sin())
            };
            Some(vec![polygon(&(0..CORNERS).map(corner).collect::<Vec<_>>(), place)])
        }
        "polygon" | "polyline" => Some(vec![polygon(&points(&value(e, "points")??)?, place)]),
        "path" => {
            let outlines = outlines(&value(e, "d")??)?;
            (!outlines.is_empty()).then(|| outlines.iter().map(|o| polygon(o, place)).collect())
        }
        _ => None,
    }
}

fn polygon(corners: &[Point], place: &Affine) -> String {
    let corners: Vec<Point> = corners.iter().map(|&p| place.of(p)).collect();
    let least = |of: fn(&Point) -> f64| corners.iter().map(of).fold(f64::MAX, f64::min);
    let mut out = written("polygon", &[("left", least(|p| p.0)), ("top", least(|p| p.1))]);
    out.push_str(":points=");
    for (i, (x, y)) in corners.iter().enumerate() {
        let _ = write!(out, "{}{},{}", if i == 0 { "" } else { " " }, part(*x), part(*y));
    }
    out
}

fn written(form: &str, values: &[(&str, f64)]) -> String {
    let mut out = form.to_owned();
    for (name, value) in values {
        let _ = write!(out, ":{name}={}", part(*value));
    }
    out
}

/// A part of one to four places, as the source writes its own shapes: `.042`.
fn part(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text.strip_prefix("-0") {
        Some("") => "0".into(),
        Some(rest) if rest.starts_with('.') => format!("-{rest}"),
        _ => text.strip_prefix('0').filter(|rest| rest.starts_with('.')).unwrap_or(text).to_owned(),
    }
}

/// A move, turn, stretch or slant: SVG's `matrix(a b c d e f)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine([f64; 6]);

#[allow(clippy::many_single_char_names, reason = "as SVG and its maths name them")]
impl Affine {
    const NONE: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn of(&self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// This, then `next`.
    fn then(&self, next: &Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [na, nb, nc, nd, ..] = next.0;
        let (x, y) = next.of((e, f));
        Affine([na * a + nc * b, nb * a + nd * b, na * c + nc * d, nb * c + nd * d, x, y])
    }

    /// Whether a box keeps its sides upright: at most a quarter turned.
    fn square(&self) -> bool {
        let [a, b, c, d, ..] = self.0.map(f64::abs);
        let small = 1e-9 * a.max(b).max(c).max(d);
        (b <= small && c <= small) || (a <= small && d <= small)
    }

    /// `transform="translate(1,2) rotate(45 5 5)"`: the last is done first.
    fn read(list: &str) -> Option<Affine> {
        let mut all = Affine::NONE;
        let mut rest = list.trim();
        while !rest.is_empty() {
            let (name, after) = rest.split_once('(')?;
            let (values, after) = after.split_once(')')?;
            all = Affine::one(name.trim(), &numbers(values)?)?.then(&all);
            rest = after.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        }
        Some(all)
    }

    fn one(name: &str, values: &[f64]) -> Option<Affine> {
        let turned = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            Affine([cos, sin, -sin, cos, 0.0, 0.0])
        };
        Some(match (name, values) {
            ("matrix", &[a, b, c, d, e, f]) => Affine([a, b, c, d, e, f]),
            ("translate", &[x]) => Affine([1.0, 0.0, 0.0, 1.0, x, 0.0]),
            ("translate", &[x, y]) => Affine([1.0, 0.0, 0.0, 1.0, x, y]),
            ("scale", &[s]) => Affine([s, 0.0, 0.0, s, 0.0, 0.0]),
            ("scale", &[x, y]) => Affine([x, 0.0, 0.0, y, 0.0, 0.0]),
            ("rotate", &[degrees]) => turned(degrees),
            ("rotate", &[degrees, x, y]) => Affine([1.0, 0.0, 0.0, 1.0, -x, -y])
                .then(&turned(degrees))
                .then(&Affine([1.0, 0.0, 0.0, 1.0, x, y])),
            ("skewX", &[degrees]) => Affine([1.0, 0.0, degrees.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", &[degrees]) => Affine([1.0, degrees.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_written_as_the_source_writes_one() {
        let cases = [
            (0.042, ".042"),
            (0.5, ".5"),
            (1.0, "1"),
            (0.0, "0"),
            (-0.000_01, "0"),
            (-0.1, "-.1"),
            (1.25, "1.25"),
            (10.0, "10"),
        ];
        for (value, text) in cases {
            assert_eq!(part(value), text);
        }
    }

    #[test]
    fn moves_are_done_last_first() {
        let read = |list: &str| Affine::read(list).unwrap().of((1.0, 0.0));
        assert_eq!(read("translate(10) scale(2)"), (12.0, 0.0));
        assert_eq!(read("scale(2), translate(10,1)"), (22.0, 2.0));
        assert_eq!(read("matrix(1 0 0 1 3 4)"), (4.0, 4.0));
        let (x, y) = read("rotate(90, 1, 1)");
        assert!((x - 2.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9, "{x} {y}");
        for bad in ["rotate(1 2)", "spin(3)", "scale(2", "scale(a)"] {
            assert_eq!(Affine::read(bad), None, "{bad}");
        }
    }
}
