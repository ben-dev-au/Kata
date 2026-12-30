// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field as plain text: what a person would type or pick as its answer,
//! with the Markdown removed.

use std::borrow::Cow;

use comrak::Arena;
use comrak::arena_tree::NodeEdge;
use comrak::nodes::{AstNode, NodeValue};

use crate::markdown;

/// A field's text with its Markdown removed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plain {
    /// The words, a line for each line or paragraph, each trimmed; no
    /// empty lines.
    pub text: String,
    /// Whether the whole field is one span of inline code (its text is
    /// the code, without the backticks).
    pub code: bool,
}

/// `markdown` as plain text: emphasis, links and markup give their text,
/// entities their character, images nothing. Each line and paragraph is a
/// line of its own.
#[must_use]
pub fn plain_text(markdown: &str) -> Plain {
    if let Some(text) = already_plain(markdown) {
        return Plain { text: text.to_owned(), code: false };
    }
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, markdown, &markdown::options());
    // A block of HTML is markup, not an answer to type.
    Plain { text: written(root, |_| String::new()), code: all_code(root) }
}

/// The text `markdown` shows on a card: [`plain_text`], and that of its
/// blocks of HTML, each as `text_of` reads it.
#[must_use]
pub fn shown_text(markdown: &str, text_of: impl Fn(&str) -> String) -> String {
    if let Some(text) = already_plain(markdown) {
        return text.to_owned();
    }
    let arena = Arena::new();
    written(comrak::parse_document(&arena, markdown, &markdown::options()), text_of)
}

/// `text` trimmed, when Markdown would leave it as it is: one line, with
/// nothing that marks up text inline, and no start that opens a block.
/// Most short answers are like this, and skip the parse.
fn already_plain(text: &str) -> Option<&str> {
    const INLINE: &[char] =
        &['\\', '`', '*', '_', '~', '[', ']', '<', '>', '!', '&', '$', '|', '\n', '\r', '\0'];
    if text.contains(INLINE) {
        return None;
    }
    let trimmed = text.trim();
    let starts_block = trimmed.starts_with(['#', '-', '+', '=', '>'])
        || trimmed.trim_start_matches(|c: char| c.is_ascii_digit()).len() < trimmed.len();
    (!starts_block).then_some(trimmed)
}

/// The text under `root`, a line for each line or block, with blocks of HTML
/// read by `text_of`. Walked without recursion: a field can nest without end.
fn written<'a>(root: &'a AstNode<'a>, text_of: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut in_image = 0_usize;
    for edge in root.traverse() {
        match edge {
            NodeEdge::Start(node) => match &node.data().value {
                // An image has no text to type.
                NodeValue::Image(_) => in_image += 1,
                _ if in_image > 0 => {}
                NodeValue::Text(text) => out.push_str(text),
                NodeValue::Code(code) => out.push_str(&code.literal),
                NodeValue::Math(math) => out.push_str(&math.literal),
                NodeValue::CodeBlock(code) => out.push_str(&code.literal),
                NodeValue::HtmlBlock(html) => out.push_str(&text_of(&html.literal)),
                NodeValue::SoftBreak | NodeValue::LineBreak => out.push('\n'),
                _ => {}
            },
            NodeEdge::End(node) => match &node.data().value {
                NodeValue::Image(_) => in_image -= 1,
                _ if in_image > 0 => {}
                NodeValue::TableCell => out.push(' '),
                value if value.block() => out.push('\n'),
                _ => {}
            },
        }
    }
    out.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Whether the document is one paragraph holding only one inline code span.
fn all_code<'a>(root: &'a AstNode<'a>) -> bool {
    let mut blocks = root.children();
    let (Some(paragraph), None) = (blocks.next(), blocks.next()) else { return false };
    if !matches!(paragraph.data().value, NodeValue::Paragraph) {
        return false;
    }
    let mut inline = paragraph.children();
    matches!((inline.next().map(|n| n.data().value.clone()), inline.next()), (Some(NodeValue::Code(_)), None))
}

/// Where the first line of `text` has the character that would open a list,
/// a heading or a quote, or underline the line above into a heading: escaped,
/// the line shows as it is written.
pub(crate) fn block_marker(text: &str) -> Option<usize> {
    let line = text.split(['\n', '\r', '\u{2028}', '\u{2029}']).next().unwrap_or("");
    let start = line.len() - line.trim_start().len();
    let line = &line[start..];
    let after_run = |of: fn(char) -> bool| line.trim_start_matches(of);
    // A marker with nothing after it opens an empty list or heading.
    let ends = |rest: &str| rest.chars().next().is_none_or(char::is_whitespace);
    let only = |m: char| line.chars().all(|c| c == m || c.is_whitespace());
    let at = match line.chars().next()? {
        '>' => 0,
        sign @ ('-' | '=') if only(sign) => 0,
        '-' | '+' | '*' if ends(&line[1..]) => 0,
        '#' => {
            let rest = after_run(|c| c == '#');
            (line.len() - rest.len() <= 6 && ends(rest)).then_some(0)?
        }
        '0'..='9' => {
            let rest = after_run(|c| c.is_ascii_digit());
            (rest.starts_with(['.', ')']) && ends(&rest[1..])).then_some(line.len() - rest.len())?
        }
        _ => return None,
    };
    Some(start + at)
}

/// `text` as Markdown that shows it as it does inside a line, where nothing
/// opens a list, a heading or a quote. Its first line only.
#[must_use]
pub fn inside_a_line(text: &str) -> Cow<'_, str> {
    match block_marker(text) {
        Some(at) => Cow::Owned(format!("{}\\{}", &text[..at], &text[at..])),
        None => Cow::Borrowed(text),
    }
}

/// The answer of a cloze as Markdown that shows it, on its own, as it does
/// inside its line. Spaces before a sign go too, as they would make the two
/// a block of code; before anything else they may be code's own indent, which
/// keeps what follows as it is.
#[must_use]
pub fn answer_alone(answer: &str) -> Cow<'_, str> {
    match block_marker(answer) {
        Some(_) => inside_a_line(answer.trim_start_matches([' ', '\t'])),
        None => Cow::Borrowed(answer),
    }
}

/// The bidirectional embeddings, overrides and isolates, and the
/// invisible U+FEFF (which `trim` keeps, as it isn't whitespace).
/// Right-to-left letters, and the plain direction marks, are fine.
#[must_use]
pub const fn hides(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Characters that show nothing (Unicode's default ignorables, less those
/// that [`hides`] finds). Fine inside words (joiners make emoji and Persian
/// words), but text of only these looks empty. The app's form for a name
/// holds the same list.
#[must_use]
pub const fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2060}'..='\u{2065}'
            | '\u{206A}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FFA0}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The parse, without the shortcut.
    fn parsed(text: &str) -> String {
        let arena = Arena::new();
        let root = comrak::parse_document(&arena, text, &markdown::options());
        written(root, |_| String::new())
    }

    #[test]
    fn the_shortcut_takes_only_text_markdown_leaves_alone() {
        assert_eq!(already_plain("  Paris "), Some("Paris"));
        assert_eq!(already_plain("New York, NY."), Some("New York, NY."));
        for marked in
            ["*a*", "a_b_", "# a", "- a", "1. a", "> a", "a\nb", "&amp;", "[a]", "<b>", "$x$", "a|b"]
        {
            assert_eq!(already_plain(marked), None, "{marked:?}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4_000))]

        /// Wherever the shortcut is taken, the parse gives the same text.
        #[test]
        fn the_shortcut_agrees_with_the_parse(text in "[ a-zA-Z0-9.,;:'\"()?/=#+*_\\-\u{E9}\u{3000}\u{65E5}]{0,24}") {
            if let Some(short) = already_plain(&text) {
                prop_assert_eq!(short, parsed(&text));
            }
        }
    }
}
