// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns the cloze sentinels in sanitised HTML into marked spans.
//!
//! Each run of text inside a cloze gets its own
//! `<span class="kata-cloze" data-cloze="N">`, so a cloze that crosses
//! markup (bold, paragraphs, list items, code tokens) stays well-formed. The
//! first run of each cloze also carries `data-first` and, when there is one,
//! `data-hint`. The review screen hides or shows clozes by number.
//!
//! This runs after sanitising, on HTML the sanitiser serialised itself: tags
//! are well-formed, attribute values are double-quoted, and text never holds
//! a raw `<`. It only adds spans it builds itself.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::cloze::{CLOSE, HINT, OPEN};
use crate::math;

/// One piece of the HTML: a whole tag, or the text between tags.
enum Piece<'a> {
    Tag(&'a str),
    Text(&'a str),
}

/// What a sentinel in the text stands for.
#[derive(Clone, Copy)]
enum Event {
    Open(u16),
    Hint,
    Close,
}

/// What the first pass learns about each opener.
struct Cloze<'a> {
    number: u16,
    /// The event index of its closing sentinel.
    close: usize,
    /// The event index of its hint separator and the hint text, if the text
    /// after it becomes a `data-hint` (prose only, plain text up to the close).
    hint: Option<(usize, &'a str)>,
}

pub(crate) fn segment(html: &str) -> String {
    let pieces = split(html);
    let clozes = pair(&pieces);
    let mut out = String::with_capacity(html.len() + html.len() / 4);
    let mut event = 0;
    let mut active: Option<Active> = None;
    let mut at = 0;
    while at < pieces.len() {
        let piece = &pieces[at];
        at += 1;
        match piece {
            Piece::Tag(tag) if is_maths(tag) => {
                let end = element_end(&pieces, at - 1);
                write_maths(&mut out, &pieces[at - 1..=end], &clozes, &mut event, &mut active);
                at = end + 1;
            }
            Piece::Tag(tag) => push_tag(&mut out, tag),
            Piece::Text(text) => {
                let mut run = String::new();
                let mut rest = *text;
                while let Some((before, ev, after)) = next_event(rest) {
                    run.push_str(before);
                    let index = event;
                    event += 1;
                    rest = after;
                    match ev {
                        Event::Open(_) => {
                            if let Some(c) = clozes.get(&index) {
                                flush(&mut out, &mut run, active.as_mut());
                                active = Some(Active::new(c));
                            }
                        }
                        Event::Hint => match active.as_mut() {
                            Some(a) if a.hint_event == Some(index) => {
                                flush(&mut out, &mut run, Some(a));
                                a.skipping = true;
                            }
                            _ => run.push_str("::"),
                        },
                        Event::Close => {
                            if active.as_ref().is_some_and(|a| a.close_event == index) {
                                let mut a = active.take().expect("checked above");
                                flush(&mut out, &mut run, Some(&mut a));
                                if a.first_pending {
                                    a.open_span(&mut out);
                                    out.push_str("</span>");
                                }
                            }
                        }
                    }
                }
                run.push_str(rest);
                flush(&mut out, &mut run, active.as_mut());
            }
        }
    }
    out
}

/// Writes a maths element as one unit: TeX can't be split into spans, so
/// every cloze active anywhere inside it wraps the whole element, and the
/// sentinels leave the TeX.
fn write_maths(
    out: &mut String,
    element: &[Piece<'_>],
    clozes: &HashMap<usize, Cloze<'_>>,
    event: &mut usize,
    active: &mut Option<Active>,
) {
    let mut wrappers = String::new();
    let mut opened = 0;
    if let Some(a) = active.as_mut() {
        a.open_span(&mut wrappers);
        opened += 1;
    }
    let mut body = String::new();
    for piece in element {
        let text = match piece {
            Piece::Tag(tag) => {
                push_tag(&mut body, tag);
                continue;
            }
            Piece::Text(text) => *text,
        };
        let mut rest = text;
        while let Some((before, ev, after)) = next_event(rest) {
            body.push_str(before);
            let index = *event;
            *event += 1;
            rest = after;
            match ev {
                Event::Open(_) => {
                    if let Some(c) = clozes.get(&index) {
                        let mut a = Active::new(c);
                        a.open_span(&mut wrappers);
                        opened += 1;
                        *active = Some(a);
                    }
                }
                Event::Hint => body.push_str("::"),
                Event::Close => {
                    if active.as_ref().is_some_and(|a| a.close_event == index) {
                        *active = None;
                    }
                }
            }
        }
        body.push_str(rest);
    }
    out.push_str(&wrappers);
    out.push_str(&body);
    for _ in 0..opened {
        out.push_str("</span>");
    }
}

/// A cloze whose runs are being wrapped.
struct Active {
    number: u16,
    close_event: usize,
    hint_event: Option<usize>,
    hint: Option<String>,
    first_pending: bool,
    /// After a hint separator: the hint text is dropped from the output.
    skipping: bool,
}

impl Active {
    fn new(c: &Cloze<'_>) -> Self {
        Self {
            number: c.number,
            close_event: c.close,
            hint_event: c.hint.map(|(at, _)| at),
            hint: c.hint.map(|(_, text)| text.to_owned()),
            first_pending: true,
            skipping: false,
        }
    }

    fn open_span(&mut self, out: &mut String) {
        let _ = write!(out, r#"<span class="kata-cloze" data-cloze="{}""#, self.number);
        if self.first_pending {
            out.push_str(r#" data-first="""#);
            if let Some(hint) = &self.hint {
                let _ = write!(out, r#" data-hint="{}""#, hint.replace('"', "&quot;"));
            }
            self.first_pending = false;
        }
        out.push('>');
    }
}

/// Writes the pending text: wrapped when inside a cloze (unless it is only
/// whitespace across a line break, which sits between block tags), dropped
/// when it is a hint.
fn flush(out: &mut String, run: &mut String, active: Option<&mut Active>) {
    if run.is_empty() {
        return;
    }
    match active {
        Some(a) if a.skipping => {}
        // Whitespace with a line break sits between blocks; a span there
        // would be misplaced. Spaces between words or tokens are hidden too.
        Some(a) if !(run.trim().is_empty() && run.contains('\n')) => {
            a.open_span(out);
            out.push_str(run);
            out.push_str("</span>");
        }
        _ => out.push_str(run),
    }
    run.clear();
}

/// The first pass: pairs each opener with the next sentinel if it is a close,
/// and decides whether its hint separator starts a `data-hint`. An opener
/// whose close was lost (moved into an attribute, or removed with unsafe
/// markup) is dropped, so it can never wrap the rest of the card. Keyed by
/// the opener's event index.
fn pair<'a>(pieces: &[Piece<'a>]) -> HashMap<usize, Cloze<'a>> {
    struct Seen<'a> {
        piece: usize,
        event: Event,
        in_code: bool,
        /// For a hint: the text after it, up to a close in the same piece.
        tail: Option<&'a str>,
    }
    let mut events: Vec<Seen<'a>> = Vec::new();
    let mut code_depth = 0usize;
    // Inside maths, as inside code, `::` is part of the answer.
    let mut maths_until: Option<usize> = None;
    for (piece, p) in pieces.iter().enumerate() {
        if maths_until.is_some_and(|end| piece > end) {
            maths_until = None;
        }
        match p {
            Piece::Tag(tag) if maths_until.is_none() && is_maths(tag) => {
                maths_until = Some(element_end(pieces, piece));
            }
            Piece::Tag(tag) => code_depth = next_code_depth(code_depth, tag),
            Piece::Text(text) => {
                let mut rest: &'a str = text;
                while let Some((_, event, after)) = next_event(rest) {
                    let tail = matches!(event, Event::Hint)
                        .then(|| after.find(CLOSE).map(|end| &after[..end]))
                        .flatten();
                    events.push(Seen {
                        piece,
                        event,
                        in_code: code_depth > 0 || maths_until.is_some(),
                        tail,
                    });
                    rest = after;
                }
            }
        }
    }
    let mut clozes = HashMap::new();
    let mut open: Option<(usize, u16)> = None;
    let mut hint: Option<(usize, &Seen<'a>)> = None;
    for (i, seen) in events.iter().enumerate() {
        match seen.event {
            Event::Open(number) => {
                open = Some((i, number));
                hint = None;
            }
            Event::Hint => hint = Some((i, seen)),
            Event::Close => {
                if let Some((at, number)) = open.take() {
                    let hint = hint
                        .take()
                        .filter(|(_, h)| !h.in_code && h.piece == seen.piece)
                        .and_then(|(h, seen_hint)| seen_hint.tail.map(|text| (h, text)));
                    clozes.insert(at, Cloze { number, close: i, hint });
                }
            }
        }
    }
    clozes
}

/// The next sentinel in `text`: the text before it, what it stands for, and
/// the text after it.
fn next_event(text: &str) -> Option<(&str, Event, &str)> {
    let at = text.find([OPEN, HINT, CLOSE])?;
    let (before, rest) = text.split_at(at);
    let mut chars = rest.chars();
    let event = match chars.next()? {
        OPEN => {
            let after_first = chars.as_str();
            let digits = after_first.find(OPEN).unwrap_or(after_first.len());
            let number = after_first[..digits].parse().unwrap_or(0);
            let skip = (digits + OPEN.len_utf8()).min(after_first.len());
            return Some((before, Event::Open(number), &after_first[skip..]));
        }
        HINT => Event::Hint,
        _ => Event::Close,
    };
    Some((before, event, chars.as_str()))
}

/// Inside a tag's attributes a cloze can't be shown, so its sentinels go:
/// the opener and its number vanish, a hint separator is `::` again.
fn push_tag(out: &mut String, tag: &str) {
    if !tag.contains([OPEN, HINT, CLOSE]) {
        out.push_str(tag);
        return;
    }
    let mut rest = tag;
    while let Some((before, ev, after)) = next_event(rest) {
        out.push_str(before);
        if matches!(ev, Event::Hint) {
            out.push_str("::");
        }
        rest = after;
    }
    out.push_str(rest);
}

/// Whether `tag` opens a maths element (its class list holds `kata-math`).
fn is_maths(tag: &str) -> bool {
    !tag.starts_with("</")
        && tag
            .split_once(r#" class=""#)
            .and_then(|(_, rest)| rest.split_once('"'))
            .is_some_and(|(classes, _)| classes.split_ascii_whitespace().any(|c| c == math::CLASS))
}

/// The index of the tag that closes the element `pieces[start]` opens,
/// counting nested tags of the same name; the last piece if it never closes.
fn element_end(pieces: &[Piece<'_>], start: usize) -> usize {
    let name = tag_name(match pieces[start] {
        Piece::Tag(t) | Piece::Text(t) => t,
    });
    let mut depth = 0usize;
    for (i, piece) in pieces.iter().enumerate().skip(start) {
        let Piece::Tag(tag) = piece else { continue };
        if tag_name(tag) != name || tag.ends_with("/>") {
            continue;
        }
        if tag.starts_with("</") {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return i;
            }
        } else {
            depth += 1;
        }
    }
    pieces.len() - 1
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
