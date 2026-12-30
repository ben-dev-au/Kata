// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a cloze hides, lifted out of its card: its text, and whether the
//! card reads that text as Markdown or shows it as it is written.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroU16;

use comrak::Arena;
use comrak::nodes::NodeValue;
use html5ever::TokenizerResult;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

use crate::cloze::{self, Found, HINT, Marker, kept_hints, next_marker, scan};
use crate::dollars::{Piece, pieces};
use crate::highlight::Highlighter;
use crate::markdown::{self, Raw};
use crate::math::is_maths;
use crate::plain::{Plain, already_plain, answer_alone, plain_text, trimmed_lines};
use crate::sanitise::CLEARED;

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
            Reads::Html => {
                let alone = dollars_alone(&self.text);
                let shown = html_text(&with_signs(&self.text, alone.is_some()));
                let maths = alone.and_then(|dollars| {
                    shown.trim().strip_prefix(dollars).and_then(|rest| rest.strip_suffix(dollars))
                });
                Plain { text: trimmed_lines(maths.unwrap_or(&shown)), code: false }
            }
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
        let maths = match &node.value {
            NodeValue::Math(_) | NodeValue::MathBlock(_) => true,
            NodeValue::CodeBlock(code) => is_maths(&code.info),
            _ => false,
        };
        for (occurrence, inside) in clozes_in(literal) {
            let answer = if kept.contains(&occurrence) {
                inside.rsplit_once(HINT).map_or(inside, |(answer, _)| answer)
            } else {
                inside
            };
            let answer = cloze::strip(answer);
            let answer = if maths { signs_of_maths(&answer) } else { answer.into_owned() };
            found.insert(occurrence, (Cow::Owned(answer), reads));
        }
    }
    found
}

/// `maths` with each sign that has a backslash only to be shown, as `50\%`
/// has, as the sign it shows.
fn signs_of_maths(maths: &str) -> String {
    let mut shown = String::with_capacity(maths.len());
    let mut signs = maths.chars();
    while let Some(sign) = signs.next() {
        let after = if sign == '\\' { signs.next() } else { None };
        if !after.is_some_and(|c| "%{}$&#_|".contains(c)) {
            shown.push(sign);
        }
        shown.extend(after);
    }
    shown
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

/// The dollars around the maths HTML shows, when it shows nothing else.
fn dollars_alone(html: &str) -> Option<&str> {
    let mut alone = None;
    for piece in pieces(html) {
        match piece {
            Piece::Maths { dollars, .. } if alone.is_none() => alone = Some(dollars),
            Piece::Words(words) if html_text(words).trim().is_empty() => {}
            _ => return None,
        }
    }
    alone
}

/// `html` with each `<` in its maths written as a sign, but where a tag could
/// end in the maths too. In maths `alone`, `a<b>c` is taken for signs: a tag
/// there is one that ends an element, or a line.
fn with_signs(html: &str, alone: bool) -> String {
    let tags: &[&str] = if alone { &["</", "<br>", "<br/", "<br "] } else { &[">"] };
    let has_tags = |maths: &str| tags.iter().any(|tag| maths.contains(tag));
    let written = |piece| match piece {
        Piece::Words(words) => words.to_owned(),
        Piece::Maths { dollars, maths } if has_tags(maths) => format!("{dollars}{maths}{dollars}"),
        Piece::Maths { dollars, maths } => format!("{dollars}{}{dollars}", maths.replace('<', "&lt;")),
    };
    pieces(html).into_iter().map(written).collect()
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

/// How comrak writes `'` in HTML.
const APOSTROPHE: &str = "&#x27;";

/// Whether all of `markdown` is one block of HTML.
#[must_use]
pub fn is_html(markdown: &str) -> bool {
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, markdown, &markdown::options());
    let mut blocks = root.children().map(|block| matches!(block.data().value, NodeValue::HtmlBlock(_)));
    blocks.next() == Some(true) && blocks.next().is_none()
}

/// `markdown`, the text of one answer, as HTML that shows in a block of it, where
/// Markdown isn't read, what it shows in its line. An answer of several lines is
/// left as it is: they may hold blocks, whose own lines could end that of HTML.
#[must_use]
pub fn as_html(markdown: &str) -> String {
    if already_plain(markdown).is_some() || markdown.contains(['\n', '\r']) {
        return markdown.to_owned();
    }
    // Read as a cloze's, so a sign it starts with opens no list or heading.
    let marked = cloze::mark(&format!("{{{{c1::{markdown}}}}}"));
    let html = markdown::to_html(&marked.text, &markdown::options(), Raw::Html, &Highlighter::new()).html;
    let mut html = cloze::strip(html.trim());
    // comrak writes `'` as an entity, which a search for a picture's name isn't
    // made for. An answer that holds one itself keeps it.
    if !markdown.contains(APOSTROPHE) {
        html = Cow::Owned(html.replace(APOSTROPHE, "'"));
    }
    html.strip_prefix("<p>").and_then(|rest| rest.strip_suffix("</p>")).unwrap_or(&html).to_owned()
}

/// The text HTML shows: its entities their characters, and its tags gone, a
/// new line where one starts or ends a line of its own.
#[must_use]
pub fn html_text(html: &str) -> String {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(TextOnly::default(), TokenizerOpts::default());
    while !matches!(tokenizer.feed(&input), TokenizerResult::Done) {}
    tokenizer.end();
    tokenizer.sink.text.into_inner()
}

/// Gathers the text among the tokens of HTML, less what a card leaves out.
#[derive(Default)]
struct TextOnly {
    text: RefCell<String>,
    /// How many templates are open here, and whether another element left out
    /// with all it holds is.
    templates: Cell<usize>,
    in_cleared: Cell<bool>,
    /// How many drawings or formulas are open here, in which a tag may close
    /// itself.
    foreign: Cell<usize>,
}

impl TokenSink for TextOnly {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let shows = self.templates.get() == 0 && !self.in_cleared.get();
        match token {
            Token::TagToken(tag) if matches!(&*tag.name, "svg" | "math") && !tag.self_closing => {
                let open = self.foreign.get();
                let opens = tag.kind == TagKind::StartTag;
                self.foreign.set(if opens { open + 1 } else { open.saturating_sub(1) });
            }
            Token::TagToken(tag) if CLEARED.contains(&&*tag.name) => return self.clear(&tag),
            Token::CharacterTokens(text) if shows => self.text.borrow_mut().push_str(&text),
            Token::TagToken(tag) if shows && breaks_line(&tag.name) => self.text.borrow_mut().push('\n'),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl TextOnly {
    /// Leave out what is in this element. Only a template holds tags: in the
    /// others all is text, up to the end tag.
    fn clear(&self, tag: &Tag) -> TokenSinkResult<()> {
        let opens = tag.kind == TagKind::StartTag;
        if tag.self_closing && self.foreign.get() > 0 {
            return TokenSinkResult::Continue;
        }
        if &*tag.name == "template" {
            let open = self.templates.get();
            self.templates.set(if opens { open + 1 } else { open.saturating_sub(1) });
            return TokenSinkResult::Continue;
        }
        self.in_cleared.set(opens);
        match &*tag.name {
            _ if !opens => TokenSinkResult::Continue,
            "script" => TokenSinkResult::RawData(RawKind::ScriptData),
            "textarea" | "title" => TokenSinkResult::RawData(RawKind::Rcdata),
            _ => TokenSinkResult::RawData(RawKind::Rawtext),
        }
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
