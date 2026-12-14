// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field's HTML (as Anki and others store it) to Kata's Markdown, with a
//! count of what changed on the way so the import plan can say it plainly.
//! The HTML is parsed as a browser parses it; nothing in it runs, and
//! scripts, styles and event attributes never reach the Markdown.

mod code;
mod dom;
pub(crate) mod escape;
mod maths;
pub mod mochi;
mod walk;

use std::collections::BTreeSet;

pub use code::{guess_language, language_from_deck};

use dom::Dom;
use escape::{space, trim};
use maths::{Kept, as_written, protect, strip_tags, tag_end};
use walk::{Walker, stated_language};

/// The most one image written into a field may hold.
pub const INLINE_IMAGE_BYTES: usize = 20 << 20;

/// What a field is converted with.
#[derive(Debug, Clone, Copy)]
pub struct ConvertOptions<'a> {
    /// The package's media names, to tell which images are missing.
    pub media: &'a BTreeSet<String>,
    /// The note type shows this field as code: keep its lines exactly.
    pub code_field: bool,
    /// The language the deck's name says, for code that doesn't say its own.
    pub language_hint: Option<&'a str>,
}

/// What converting a field changed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Changes {
    /// Code blocks written, and how each one's language was found: stated
    /// in the HTML, taken from the deck, guessed from the code, or none.
    pub code_blocks: u32,
    pub code_stated: u32,
    pub code_from_deck: u32,
    pub code_guessed: u32,
    /// Maths turned into `$..$` or `$$..$$`.
    pub maths: u32,
    /// Coloured text, shown as bold.
    pub colour: u32,
    /// Tables kept as plain HTML because Markdown can't hold them.
    pub kept_html: u32,
    /// Sounds, removed.
    pub sounds: u32,
    /// Elements that run, play or take input, and unreadable inline images: removed.
    pub removed: u32,
    pub images: u32,
    /// Images written into the field larger than [`INLINE_IMAGE_BYTES`]: left out.
    pub inline_too_large: u32,
    pub links: u32,
    /// Fields whose HTML would cost too much to read as a browser does
    /// (thousands of tags nested, or of attributes on one tag): kept as
    /// their text.
    pub read_as_text: u32,
    /// Images the field shows that the package doesn't hold.
    pub missing: Vec<String>,
    /// The package's images the field shows, by name, linked as
    /// `![alt](<name, URI-encoded>)` for the import to store and relink.
    pub linked: Vec<String>,
}

impl Changes {
    /// Adds another field's changes to these.
    pub fn add(&mut self, other: Changes) {
        self.code_blocks += other.code_blocks;
        self.code_stated += other.code_stated;
        self.code_from_deck += other.code_from_deck;
        self.code_guessed += other.code_guessed;
        self.maths += other.maths;
        self.colour += other.colour;
        self.kept_html += other.kept_html;
        self.sounds += other.sounds;
        self.removed += other.removed;
        self.images += other.images;
        self.inline_too_large += other.inline_too_large;
        self.links += other.links;
        self.read_as_text += other.read_as_text;
        self.missing.extend(other.missing);
        self.linked.extend(other.linked);
    }

    /// Code blocks with no language.
    #[must_use]
    pub fn code_without_language(&self) -> u32 {
        self.code_blocks.saturating_sub(self.code_stated + self.code_from_deck + self.code_guessed)
    }
}

/// A field as Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub markdown: String,
    pub changes: Changes,
    /// Images written into the field, in order; the Markdown links each as
    /// `inline:<n>`, for the import to store and relink.
    pub inline_images: Vec<Vec<u8>>,
}

/// The field's HTML as Markdown.
#[must_use]
pub fn to_markdown(html: &str, options: &ConvertOptions) -> Converted {
    let mut inline_images = Vec::new();
    let (markdown, changes) = to_markdown_after(html, options, &mut inline_images);
    Converted { markdown, changes, inline_images }
}

/// As [`to_markdown`], adding the field's inline images to `images`, which
/// a card's earlier fields began, so each `inline:<n>` names its place there
/// whichever of the card's fields it's in.
pub fn to_markdown_after(
    html: &str,
    options: &ConvertOptions,
    images: &mut Vec<Vec<u8>>,
) -> (String, Changes) {
    let mut changes = Changes::default();
    let mut kept = Kept::default();
    let protected = protect(html, &mut kept, &mut changes);
    if options.code_field {
        let markdown = code_field(&protected, options, &mut changes)
            .map_or_else(String::new, |m| kept.restore(&m, &mut changes.maths));
        return (markdown, changes);
    }
    let Some(dom) = Dom::parse(&protected) else {
        // HTML too costly to read as a browser would: its text, line by line.
        changes.read_as_text += 1;
        let text = strip_tags(&protected);
        let cloze = escape::holds_cloze(&text);
        let lines: Vec<String> =
            text.split('\n').map(|line| escape::escape_in(&escape::collapse(line), cloze)).collect();
        return (kept.restore(trim(&tidy_lines(&lines.join("\n"))), &mut changes.maths), changes);
    };
    // Decided on the text as shown, entities read.
    let cloze = escape::holds_cloze(&dom.text_content(dom.body(), false));
    let markdown = Walker::new(&dom, options, &mut changes, images, cloze).block(dom.body());
    (kept.restore(trim(&tidy_lines(&markdown)), &mut changes.maths), changes)
}

/// A field the note type shows as code: its lines and indents kept exactly.
fn code_field(html: &str, options: &ConvertOptions, changes: &mut Changes) -> Option<String> {
    let text = as_written(&strip_tags(&divs_as_lines(html))).replace('\u{a0}', " ");
    let code = text.trim_start_matches('\n').trim_end_matches(space);
    if trim(code).is_empty() {
        return None;
    }
    changes.code_blocks += 1;
    let stated = Dom::parse(html)
        .and_then(|dom| dom.descendants(dom.body()).into_iter().find_map(|e| stated_language(&dom, e)));
    let language = if stated.is_some() {
        changes.code_stated += 1;
        stated
    } else if let Some(hint) = options.language_hint {
        changes.code_from_deck += 1;
        Some(hint)
    } else {
        let guess = guess_language(code);
        if guess.is_some() {
            changes.code_guessed += 1;
        }
        guess
    };
    Some(code::fence(code, language.unwrap_or("")))
}

/// Each `</div><div>` and then each `<div ...>` as a line break.
fn divs_as_lines(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut joined = String::with_capacity(html.len());
    let mut at = 0;
    while let Some(found) = lower[at..].find("</div>") {
        let start = at + found;
        let mut j = start + "</div>".len();
        while let Some(c) = lower[j..].chars().next().filter(|&c| space(c)) {
            j += c.len_utf8();
        }
        if lower[j..].starts_with("<div")
            && let Some(close) = tag_end(&lower[j..])
        {
            joined.push_str(&html[at..start]);
            joined.push('\n');
            at = j + close + 1;
        } else {
            joined.push_str(&html[at..start + "</div>".len()]);
            at = start + "</div>".len();
        }
    }
    joined.push_str(&html[at..]);
    let lower = joined.to_ascii_lowercase();
    let mut out = String::with_capacity(joined.len());
    let mut at = 0;
    while let Some(found) = lower[at..].find("<div") {
        let start = at + found;
        let Some(close) = tag_end(&lower[start..]) else { break };
        out.push_str(&joined[at..start]);
        out.push('\n');
        at = start + close + 1;
    }
    out.push_str(&joined[at..]);
    out
}

/// At most one blank line in a row, then no space or tab at any line's
/// end (in that order, as the prototype does it). Fenced code is left as
/// it is.
fn tidy_lines(md: &str) -> String {
    let mut lines = Vec::new();
    let mut fence = None;
    let mut after_empty = false;
    for line in md.split('\n') {
        if let Some(ticks) = fence {
            if !closes_fence(line, ticks) {
                lines.push(line);
                continue;
            }
            fence = None;
        } else {
            if line.is_empty() && after_empty {
                continue;
            }
            after_empty = line.is_empty();
            fence = opens_fence(line);
        }
        lines.push(line.trim_end_matches([' ', '\t']));
    }
    lines.join("\n")
}

/// A line without its indent, quote marks and list markers.
fn past_markers(line: &str) -> &str {
    line.trim_start_matches(|c: char| matches!(c, ' ' | '>' | '-' | '.') || c.is_ascii_digit())
}

/// How many backticks open the fence `line` starts, if it starts one (its
/// language never holds a backtick).
fn opens_fence(line: &str) -> Option<usize> {
    let rest = past_markers(line);
    let ticks = rest.len() - rest.trim_start_matches('`').len();
    (ticks >= 3 && !rest[ticks..].contains('`')).then_some(ticks)
}

/// Whether `line` closes a fence `ticks` backticks long.
fn closes_fence(line: &str, ticks: usize) -> bool {
    let rest = past_markers(line);
    let n = rest.len() - rest.trim_start_matches('`').len();
    n >= ticks && rest[n..].trim_matches([' ', '\t']).is_empty()
}
