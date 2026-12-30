// SPDX-License-Identifier: AGPL-3.0-or-later
//! Maths among words that aren't read as Markdown, as in a block of HTML,
//! found by Markdown's own rules, so prices like `$5 and $10` stay words. As
//! in Markdown, the dollars of an address are its own.

use std::ops::Range;

/// A part of a text: words, or maths between its dollars.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Piece<'a> {
    Words(&'a str),
    /// The dollars, one or two, that stand on each side of the maths.
    Maths {
        dollars: &'a str,
        maths: &'a str,
    },
}

/// `text` as its words and maths, in order.
#[must_use]
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let (mut words_from, mut at) = (0, 0);
    // Where the last search for one closing dollar, or two, came to nothing:
    // one begun before there would too, so a text is read through only once.
    let mut dead_ends = [0, 0];
    let mut addresses = addresses(text).peekable();
    while let Some(ahead) = text[at..].find('$') {
        let open = at + ahead;
        let run = text[open..].bytes().take_while(|b| *b == b'$').count();
        while addresses.next_if(|address| address.end <= open).is_some() {}
        if let Some(address) = addresses.next_if(|address| address.start <= open) {
            at = address.end;
            continue;
        }
        at = open + run;
        let Some(dead_end) = dead_ends.get_mut(run - 1).filter(|end| **end <= at) else { continue };
        match closing(text, at, run) {
            Ok(close) => {
                if open > words_from {
                    found.push(Piece::Words(&text[words_from..open]));
                }
                found.push(Piece::Maths { dollars: &text[open..at], maths: &text[at..close] });
                at = close + run;
                words_from = at;
            }
            Err(end) => *dead_end = end,
        }
    }
    if words_from < text.len() {
        found.push(Piece::Words(&text[words_from..]));
    }
    found
}

/// Where the addresses in `text` are, each up to the next space or end of a tag.
fn addresses(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = 0;
    text.split_inclusive(|c: char| c.is_whitespace() || matches!(c, '<' | '>')).filter_map(move |word| {
        let start = from;
        from += word.len();
        let lower = word.to_ascii_lowercase();
        let address = ["http://", "https://", "www."].iter().filter_map(|opens| lower.find(opens)).min()?;
        Some(start + address..from)
    })
}

/// Where the maths that starts at `from`, after `run` dollars, ends; or where
/// the search for its end stopped.
fn closing(text: &str, from: usize, run: usize) -> Result<usize, usize> {
    let inside = &text[from..];
    if run == 1 && inside.starts_with(is_space) {
        return Err(from);
    }
    let bytes = inside.as_bytes();
    let (mut at, mut slashes) = (0, 0);
    while at < bytes.len() {
        if bytes[at] != b'$' || slashes % 2 == 1 {
            slashes = if bytes[at] == b'\\' { slashes + 1 } else { 0 };
            at += 1;
            continue;
        }
        let closers = bytes[at..].iter().take(run).take_while(|b| **b == b'$').count();
        let after = bytes.get(at + closers);
        if run == 1 && (inside[..at].ends_with(is_space) || after.is_some_and(u8::is_ascii_digit)) {
            return Err(from + at);
        }
        if closers == run {
            // A backtick is a sign of code, not of maths.
            return if inside[..at].contains('`') { Err(from + at) } else { Ok(from + at) };
        }
        at += closers;
    }
    Err(text.len())
}

/// Whether Markdown takes `c` for space beside a dollar: a hard one isn't.
const fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}

#[cfg(test)]
mod tests {
    use comrak::Arena;
    use comrak::nodes::NodeValue;

    use super::*;

    fn maths(text: &str) -> Vec<(usize, &str)> {
        let maths = |piece| match piece {
            Piece::Maths { dollars, maths } => Some((dollars.len(), maths)),
            Piece::Words(_) => None,
        };
        pieces(text).into_iter().filter_map(maths).collect()
    }

    #[test]
    fn the_pieces_are_the_text() {
        for text in ["", "a", "$x$", "a $x$ b $$y$$", "$5 or $6", "$$$", "a$"] {
            let whole: String = pieces(text)
                .into_iter()
                .map(|piece| match piece {
                    Piece::Words(words) => words.to_owned(),
                    Piece::Maths { dollars, maths } => format!("{dollars}{maths}{dollars}"),
                })
                .collect();
            assert_eq!(whole, text);
        }
    }

    #[test]
    fn a_price_is_no_maths() {
        for text in ["$5 or $6", "$ 5 $", "$5-$6", "$`a`$", "`$a` or `$b`", "$", "$$", "$$$$"] {
            assert_eq!(maths(text), [], "{text:?}");
        }
        assert_eq!(maths(r"$5\$ x$ and $$ y $$"), [(1, r"5\$ x"), (2, " y ")]);
    }

    #[test]
    fn an_address_keeps_its_dollars() {
        let long = format!("https://a.org/{}/$x$", "a".repeat(5000));
        for text in ["https://a.org/?$f=a&$t=5", "(WWW.a.org/?q=$x$", "a http://b.c/$x$/$y$", &long] {
            assert_eq!(maths(text), [], "{text:?}");
        }
        assert_eq!(maths("$x$ https://a.org/$b $y$"), [(1, "x"), (1, "y")]);
        assert_eq!(maths("$x$www.a.org"), [(1, "x")], "one after it");
    }

    /// Every short text of the signs that matter, read as Markdown reads it.
    #[test]
    fn maths_is_found_where_markdown_finds_it() {
        const SIGNS: [char; 5] = ['$', 'x', '5', ' ', '\\'];
        for n in 0..SIGNS.len().pow(8) {
            let mut left = n;
            // Between letters, no space is trimmed and no first sign is escaped.
            let mut text = String::from("x");
            for _ in 0..8 {
                text.push(SIGNS[left % SIGNS.len()]);
                left /= SIGNS.len();
            }
            text.push('x');
            // Only Markdown reads a backslash before a dollar outside maths.
            let outside = pieces(&text).into_iter().any(|p| matches!(p, Piece::Words(w) if w.contains('\\')));
            if outside {
                continue;
            }
            let arena = Arena::new();
            let root = comrak::parse_document(&arena, &text, &crate::markdown::options());
            let read: Vec<(usize, String)> = root
                .descendants()
                .filter_map(|node| match &node.data().value {
                    NodeValue::Math(math) => Some((1 + usize::from(math.display_math), math.literal.clone())),
                    _ => None,
                })
                .collect();
            let found: Vec<(usize, String)> =
                maths(&text).into_iter().map(|(n, m)| (n, m.to_owned())).collect();
            assert_eq!(found, read, "{text:?}");
        }
    }
}
