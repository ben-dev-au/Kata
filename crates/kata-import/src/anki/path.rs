// SPDX-License-Identifier: AGPL-3.0-or-later
//! An SVG path's outline as points, its curves sampled: enough to cover a
//! part of a picture.

/// How many lines a curve becomes; even, so its middle is a point.
const STEPS: u32 = 12;
/// More points than this isn't a shape drawn by hand.
const MAX_POINTS: usize = 2_000;

pub(super) type Point = (f64, f64);

/// Each closed outline in `d`; `None` for one that can't be read, holds an
/// arc, or goes past [`MAX_POINTS`]. An outline with no inside is left out.
pub(super) fn outlines(d: &str) -> Option<Vec<Vec<Point>>> {
    let mut pen = Pen::default();
    let mut text = Text { bytes: d.as_bytes(), at: 0 };
    while let Some(command) = text.command()? {
        pen.draw(command, &mut text)?;
    }
    pen.lift();
    Some(pen.done)
}

/// The numbers of `points="1,2 3,4"`, in pairs.
pub(super) fn points(list: &str) -> Option<Vec<Point>> {
    let mut text = Text { bytes: list.as_bytes(), at: 0 };
    let mut points = Vec::new();
    while text.more() {
        points.push((text.number()?, text.number()?));
        if points.len() > MAX_POINTS {
            return None;
        }
    }
    text.ended().then_some(points)
}

/// Every number in `list`, which holds nothing else.
pub(super) fn numbers(list: &str) -> Option<Vec<f64>> {
    let mut text = Text { bytes: list.as_bytes(), at: 0 };
    let mut numbers = Vec::new();
    while text.more() {
        numbers.push(text.number()?);
        if numbers.len() > MAX_POINTS {
            return None;
        }
    }
    text.ended().then_some(numbers)
}

struct Text<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Text<'_> {
    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(|b| b.is_ascii_whitespace() || *b == b',') {
            self.at += 1;
        }
    }

    fn ended(&mut self) -> bool {
        self.space();
        self.at == self.bytes.len()
    }

    /// Whether a number comes next.
    fn more(&mut self) -> bool {
        self.space();
        self.bytes.get(self.at).is_some_and(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
    }

    /// The next command's letter: `Some(None)` at the end, `None` for
    /// anything else.
    #[allow(clippy::option_option, reason = "the end and a mistake are told apart")]
    fn command(&mut self) -> Option<Option<u8>> {
        if self.ended() {
            return Some(None);
        }
        let letter = self.bytes[self.at];
        self.at += 1;
        letter.is_ascii_alphabetic().then_some(Some(letter))
    }

    fn digits(&mut self) -> usize {
        let from = self.at;
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at - from
    }

    /// One number, which may touch the next (`1-2`, `.5.5`).
    fn number(&mut self) -> Option<f64> {
        self.space();
        let from = self.at;
        if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
            self.at += 1;
        }
        let mut digits = self.digits();
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            digits += self.digits();
        }
        if digits == 0 {
            return None;
        }
        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            let before = self.at;
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                self.at = before;
            }
        }
        let number: f64 = std::str::from_utf8(&self.bytes[from..self.at]).ok()?.parse().ok()?;
        number.is_finite().then_some(number)
    }
}

#[derive(Default)]
struct Pen {
    at: Point,
    start: Point,
    /// The last curve's second handle, which a smooth curve goes on from.
    handle: Option<(Curve, Point)>,
    outline: Vec<Point>,
    done: Vec<Vec<Point>>,
    drawn: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Curve {
    Cubic,
    Quadratic,
}

impl Pen {
    /// One command, and any more of it that follow without their letter.
    fn draw(&mut self, command: u8, text: &mut Text<'_>) -> Option<()> {
        let relative = command.is_ascii_lowercase();
        let mut kind = command.to_ascii_uppercase();
        if kind == b'Z' {
            self.lift();
            self.at = self.start;
            self.handle = None;
            return Some(());
        }
        loop {
            let from = if relative { self.at } else { (0.0, 0.0) };
            let mut point = || Some((from.0 + text.number()?, from.1 + text.number()?));
            match kind {
                b'M' => {
                    let to = point()?;
                    self.lift();
                    (self.at, self.start, self.handle) = (to, to, None);
                    // Further pairs are lines.
                    kind = b'L';
                }
                b'L' => {
                    let to = point()?;
                    self.line(to)?;
                }
                b'H' => {
                    let to = (from.0 + text.number()?, self.at.1);
                    self.line(to)?;
                }
                b'V' => {
                    let to = (self.at.0, from.1 + text.number()?);
                    self.line(to)?;
                }
                b'C' => {
                    let (a, b, to) = (point()?, point()?, point()?);
                    self.cubic(a, b, to)?;
                }
                b'S' => {
                    let (b, to) = (point()?, point()?);
                    self.cubic(self.reflected(Curve::Cubic), b, to)?;
                }
                b'Q' => {
                    let (a, to) = (point()?, point()?);
                    self.quadratic(a, to)?;
                }
                b'T' => {
                    let to = point()?;
                    self.quadratic(self.reflected(Curve::Quadratic), to)?;
                }
                _ => return None,
            }
            if !text.more() {
                return Some(());
            }
        }
    }

    /// The last handle turned about where the pen is, if the last piece was
    /// such a curve; else where the pen is.
    fn reflected(&self, curve: Curve) -> Point {
        match self.handle {
            Some((last, at)) if last == curve => (2.0 * self.at.0 - at.0, 2.0 * self.at.1 - at.1),
            _ => self.at,
        }
    }

    #[allow(clippy::many_single_char_names, reason = "as SVG and its maths name them")]
    fn cubic(&mut self, a: Point, b: Point, to: Point) -> Option<()> {
        let from = self.at;
        for step in 1..=STEPS {
            let t = f64::from(step) / f64::from(STEPS);
            let u = 1.0 - t;
            let (p, q, r, s) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.line((
                p * from.0 + q * a.0 + r * b.0 + s * to.0,
                p * from.1 + q * a.1 + r * b.1 + s * to.1,
            ))?;
        }
        (self.at, self.handle) = (to, Some((Curve::Cubic, b)));
        Some(())
    }

    #[allow(clippy::many_single_char_names, reason = "as SVG and its maths name them")]
    fn quadratic(&mut self, a: Point, to: Point) -> Option<()> {
        let from = self.at;
        for step in 1..=STEPS {
            let t = f64::from(step) / f64::from(STEPS);
            let u = 1.0 - t;
            let (p, q, r) = (u * u, 2.0 * u * t, t * t);
            self.line((p * from.0 + q * a.0 + r * to.0, p * from.1 + q * a.1 + r * to.1))?;
        }
        (self.at, self.handle) = (to, Some((Curve::Quadratic, a)));
        Some(())
    }

    fn line(&mut self, to: Point) -> Option<()> {
        if self.outline.is_empty() {
            self.outline.push(self.at);
        }
        self.outline.push(to);
        (self.at, self.handle) = (to, None);
        self.drawn += 1;
        (self.drawn <= MAX_POINTS).then_some(())
    }

    /// Ends the outline being drawn, its last point dropped where it only
    /// comes back to the first.
    fn lift(&mut self) {
        let mut outline = std::mem::take(&mut self.outline);
        if outline.len() > 1 && outline.first() == outline.last() {
            outline.pop();
        }
        if outline.len() > 2 {
            self.done.push(outline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_command_moves_the_pen_as_svg_says() {
        let square = vec![(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)];
        for d in [
            "M1 1 3 1 3 3 1 3Z",
            "m1,1 2,0 0,2 -2,0z",
            "M1 1H3V3H1Z",
            "m1 1h2v2h-2v-2",
            "M1 1L3 1L3 3L1 3L1 1Z",
            "M1,1L3,1,3,3,1,3",
        ] {
            assert_eq!(outlines(d), Some(vec![square.clone()]), "{d}");
        }
        // After a close, the next piece starts where the outline did.
        assert_eq!(outlines("m1 1h2v2zl1 0 0 1").unwrap()[1], [(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)]);
        assert_eq!(numbers("1.5.5-2e1,3"), Some(vec![1.5, 0.5, -20.0, 3.0]));
    }

    #[test]
    fn smooth_curves_go_on_from_the_last_handle() {
        let near = |d: &str, same: &str| {
            let (a, b) = (outlines(d).unwrap(), outlines(same).unwrap());
            let close = |(p, q): (&Point, &Point)| (p.0 - q.0).abs() < 1e-9 && (p.1 - q.1).abs() < 1e-9;
            assert!(a[0].len() == b[0].len() && a[0].iter().zip(&b[0]).all(close), "{d}");
        };
        near("M0 0C0 1 2 1 2 0S4 -1 4 0Z", "M0 0C0 1 2 1 2 0C2 -1 4 -1 4 0Z");
        near("M0 0Q1 2 2 0T4 0Z", "M0 0Q1 2 2 0Q3 -2 4 0Z");
        near("M0 0L2 0S4 1 4 4Z", "M0 0L2 0C2 0 4 1 4 4Z");
    }

    #[test]
    fn what_is_not_a_shape_is_refused() {
        for d in ["M0 0A5 5 0 0 1 9 9Z", "M0", "1 1", "M0 0L1", "M0 0L1 x", "M1e999 0L1 1", "M0 0 # 1 1"] {
            assert_eq!(outlines(d), None, "{d}");
        }
        assert_eq!(outlines(""), Some(vec![]));
        assert_eq!(outlines("M0 0L1 1Z"), Some(vec![]), "a line has no inside");
        assert_eq!(outlines(&format!("M0 0{}", "L1 1".repeat(MAX_POINTS + 1))), None);
        assert_eq!(points("1,2 3"), None);
        assert_eq!(points("1,2 3,4x"), None);
    }
}
