// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a cloze hides, lifted out of its card: its text, and whether the
//! card reads that text as Markdown or shows it as it is written.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroU16;

use comrak::Arena;
use comrak::nodes::NodeValue;
use html5ever::TokenizerResult;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};

use crate::cloze::{self, Found, HINT, Marker, kept_hints, next_marker, scan};
use crate::markdown;
use crate::plain::{Plain, already_plain, answer_alone, plain_text, trimmed_lines};

/// The hidden text of one cloze. On its own the text doesn't say what it
/// was in, and `a*b*c` is one thing in a sentence and another in code.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ClozeAnswer<'a> {
    pub text: Cow<'a, str>,
    pub reads: Reads,
}

/// How a card shows the text of an answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reads {
    /// As Markdown, inside its line.
    Markdown,
    /// Sign for sign, as code and maths are.
    AsWritten,
    /// As HTML, in a block of it: its tags and entities count, and no sign
    /// of Markdown does.
    Html,
}

impl ClozeAnswer<'_> {
    /// The answer as plain text: what a person would type.
    #[must_use]
    pub fn plain(&self) -> Plain {
        match self.reads {
            Reads::Markdown => plain_text(&answer_alone(&self.text)),
            Reads::AsWritten => Plain { text: trimmed_lines(&self.text), code: false },
            Reads::Html => Plain { text: trimmed_lines(&html_text(&self.text)), code: false },
        }
    }
}

/// The hidden text of each cloze `number` in a field, in order, without
/// its hint where the card shows one: what the prompt for that number asks
/// for. Where the card shows no hint (the `::` sits in code or maths, or
/// the hint can't stand on its own), the `::` and what follows are part of
/// what the card shows, so they are part of the answer.
#[must_use]
pub fn cloze_answers(text: &str, number: NonZeroU16) -> Vec<ClozeAnswer<'_>> {
    answers(text, Some(number)).remove(&number).unwrap_or_default()
}

/// [`cloze_answers`] for every cloze number in a field, by number, from
/// one reading of it.
#[must_use]
pub fn all_cloze_answers(text: &str) -> BTreeMap<NonZeroU16, Vec<ClozeAnswer<'_>>> {
    answers(text, None)
}

/// The answers of cloze `only`, or of every cloze. The field is rendered
/// only when an answer asked has a hint to judge, and parsed only when one
/// would read another way in code.
fn answers(text: &str, only: Option<NonZeroU16>) -> BTreeMap<NonZeroU16, Vec<ClozeAnswer<'_>>> {
    let clozes = scan(text);
    let asked = |c: &&Found| only.is_none_or(|n| c.number == n);
    let has_hint = clozes.iter().filter(asked).any(|c| c.hint.is_some());
    let kept = if has_hint { kept_hints(text) } else { BTreeSet::new() };
    let has_signs = || {
        clozes.iter().filter(asked).any(|c| already_plain(&text[c.content_start..c.close_start]).is_none())
    };
    let mut written = if may_hold_code(text) && has_signs() { written(text, &kept) } else { HashMap::new() };
    let mut out: BTreeMap<NonZeroU16, Vec<ClozeAnswer<'_>>> = BTreeMap::new();
    for (c, occurrence) in clozes.iter().zip(1u32..).filter(|(c, _)| asked(c)) {
        let (text, reads) = written.remove(&occurrence).unwrap_or_else(|| {
            let end = c.hint.filter(|_| kept.contains(&occurrence)).unwrap_or(c.close_start);
            (Cow::Borrowed(&text[c.content_start..end]), Reads::Markdown)
        });
        out.entry(c.number).or_default().push(ClozeAnswer { text, reads });
    }
    out
}

/// Whether a field could hold code, maths or a block of HTML: one with none
/// of the signs they need isn't parsed to look.
fn may_hold_code(text: &str) -> bool {
    text.contains(['`', '~', '$', '<', '\t']) || text.contains("    ")
}

/// Each cloze that sits whole in code, maths or a block of HTML, by its
/// occurrence, and how that reads: taken from the parsed field, so without
/// the marks of a quote or list the code is in. `kept` are the occurrences
/// whose hint the card shows.
fn written(text: &str, kept: &BTreeSet<u32>) -> HashMap<u32, (Cow<'static, str>, Reads)> {
    let marked = cloze::mark(text);
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, &marked.text, &markdown::options());
    let mut found = HashMap::new();
    for node in root.descendants() {
        let node = node.data();
        let (literal, reads) = match &node.value {
            NodeValue::Code(code) => (&code.literal, Reads::AsWritten),
            NodeValue::CodeBlock(code) => (&code.literal, Reads::AsWritten),
            NodeValue::Math(math) => (&math.literal, Reads::AsWritten),
            NodeValue::MathBlock(math) => (&math.literal, Reads::AsWritten),
            NodeValue::HtmlBlock(html) => (&html.literal, Reads::Html),
            _ => continue,
        };
        for (occurrence, inside) in clozes_in(literal) {
            let answer = if kept.contains(&occurrence) {
                inside.rsplit_once(HINT).map_or(inside, |(answer, _)| answer)
            } else {
                inside
            };
            let answer = cloze::strip(answer).into_owned();
            // An answer that is all maths is the maths, not its dollars.
            let reads = if reads == Reads::Html && is_maths(&answer) { Reads::Markdown } else { reads };
            found.insert(occurrence, (Cow::Owned(answer), reads));
        }
    }
    found
}

/// Each cloze that opens and closes in `literal`, marked, and what is
/// between.
fn clozes_in(literal: &str) -> Vec<(u32, &str)> {
    let mut found = Vec::new();
    let mut open: Option<(u32, usize)> = None;
    let mut rest = literal;
    while let Some((before, marker, after)) = next_marker(rest) {
        let marker_start = literal.len() - rest.len() + before.len();
        match marker {
            Marker::Open(occurrence) => open = Some((occurrence, literal.len() - after.len())),
            Marker::Close(occurrence) => {
                if let Some((_, start)) = open.take_if(|(opened, _)| *opened == occurrence) {
                    found.push((occurrence, &literal[start..marker_start]));
                }
            }
            Marker::Hint | Marker::Stray => {}
        }
        rest = after;
    }
    found
}

/// Whether `text` is one piece of maths, dollars and all.
fn is_maths(text: &str) -> bool {
    let inside = |fence: &str| text.trim().strip_prefix(fence)?.strip_suffix(fence);
    inside("$$").or_else(|| inside("$")).is_some_and(|maths| !maths.is_empty() && !maths.contains('$'))
}

/// Whether `markdown` starts with a block of HTML, in which nothing else is
/// read as Markdown.
#[must_use]
pub fn opens_html(markdown: &str) -> bool {
    if !markdown.trim_start().starts_with('<') {
        return false;
    }
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, markdown, &markdown::options());
    root.first_child().is_some_and(|first| matches!(first.data().value, NodeValue::HtmlBlock(_)))
}

/// The text HTML shows: its entities their characters, and its tags gone, a
/// new line where one starts or ends a line of its own.
fn html_text(html: &str) -> String {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(TextOnly::default(), TokenizerOpts::default());
    while !matches!(tokenizer.feed(&input), TokenizerResult::Done) {}
    tokenizer.end();
    tokenizer.sink.0.into_inner()
}

/// Gathers the text among the tokens of HTML.
#[derive(Default)]
struct TextOnly(RefCell<String>);

impl TokenSink for TextOnly {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            Token::CharacterTokens(text) => self.0.borrow_mut().push_str(&text),
            Token::TagToken(tag) if breaks_line(&tag.name) => self.0.borrow_mut().push('\n'),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// Whether what follows a tag of this name stands on a line of its own, or
/// in another cell. Of the tags a card may hold.
fn breaks_line(tag: &str) -> bool {
    matches!(
        tag,
        "blockquote"
            | "br"
            | "dd"
            | "details"
            | "div"
            | "dl"
            | "dt"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "li"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(String, Reads)> {
        all_cloze_answers(text).into_values().flatten().map(|a| (a.text.into_owned(), a.reads)).collect()
    }

    #[test]
    fn an_answer_says_whether_its_card_reads_it_as_markdown() {
        use Reads::{AsWritten, Html, Markdown};
        for (field, text, reads) in [
            ("{{c1::*a*}}", "*a*", Markdown),
            ("`x` {{c1::*a*}}", "*a*", Markdown),
            ("`{{c1::*a*}}`", "*a*", AsWritten),
            ("```\n{{c1::*a*}}\n```", "*a*", AsWritten),
            ("${{c1::*a*}}$", "*a*", AsWritten),
            // The code's own lines, without the marks of the quote it is in.
            ("> ```\n> {{c1::*a*\n> *b*}}\n> ```", "*a*\n*b*", AsWritten),
            ("<div>\n{{c1::<i>*a*</i> &lt;}}\n</div>", "<i>*a*</i> &lt;", Html),
            // A hint goes where the card shows one, as it does in HTML but not in code.
            ("<div>\n{{c1::*a*::hint}}\n</div>", "*a*", Html),
            ("`{{c1::*a*::b}}`", "*a*::b", AsWritten),
            // One that starts or ends outside the code isn't in it.
            ("{{c1::`*a*`}}", "`*a*`", Markdown),
            ("`a {{c1::b` *c*}}", "b` *c*", Markdown),
        ] {
            assert_eq!(read(field), [(text.to_owned(), reads)], "{field:?}");
        }
    }

    #[test]
    fn each_answer_is_judged_where_it_stands() {
        let field = "{{c1::*a*}} `{{c2::*b*}}` {{c3::*c*}} `{{c4::*d*}} {{c5::*e*}}`";
        let as_written: Vec<bool> = read(field).iter().map(|(_, reads)| *reads == Reads::AsWritten).collect();
        assert_eq!(as_written, [false, true, false, true, true]);
    }
}
