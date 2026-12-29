// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field's HTML (as Anki and others store it) to Kata's Markdown, with a
//! count of what changed on the way so the import plan can say it plainly.
//! The HTML is parsed as a browser parses it; nothing in it runs, and
//! scripts, styles and event attributes never reach the Markdown.

mod code;
mod dom;
pub(crate) mod escape;
mod lines;
mod maths;
pub mod mochi;
pub mod occlusion;
mod typed;
mod walk;
mod written;

use std::collections::BTreeSet;

pub use code::{guess_language, language_from_deck};
pub(crate) use typed::Signs;
pub use walk::decode_base64;

use dom::Dom;
use escape::{decode_uri_component, space, trim};
use lines::{Fences, Place};
pub(crate) use maths::strip_tags;
use maths::{Kept, decode_entities, protect, tag_end, unmark, without_sounds};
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
    /// Maths turned into `$..$` or `$$..$$`, or there already.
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

    /// One card's changes, for a count of the cards that have each: the
    /// kinds the plan counts in cards, once each.
    #[must_use]
    pub fn once_a_card(mut self) -> Self {
        for n in [&mut self.maths, &mut self.colour, &mut self.kept_html, &mut self.removed] {
            *n = (*n).min(1);
        }
        self
    }

    /// Counts the code blocks `text` holds, and those that say their
    /// language; one whose language the importer found is counted so.
    fn count_code(&mut self, text: &str) {
        let (mut blocks, mut named) = (0, 0);
        let mut fences = Fences::default();
        for line in text.lines().filter(|line| fences.read(line) == Place::Opens) {
            blocks += 1;
            named += u32::from(!line.trim_end().ends_with(['`', '~']));
        }
        self.code_blocks = blocks;
        self.code_stated = named.saturating_sub(self.code_from_deck + self.code_guessed);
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
        let code = code_field(&protected, &kept, options, &mut changes);
        // Code can't hold its pictures, which go after it.
        let pictures = Dom::parse(&protected).map_or_else(String::new, |dom| {
            Walker::new(&dom, options, &mut changes, images, &kept).pictures_in(dom.body()).join(" ")
        });
        let parts = code.into_iter().chain((!pictures.is_empty()).then_some(pictures));
        let markdown = kept.restore(&parts.collect::<Vec<_>>().join("\n\n"), &mut changes.maths);
        return (markdown, changes);
    }
    let Some(dom) = Dom::parse(&protected) else {
        // HTML too costly to read as a browser would: its text, line by line.
        changes.read_as_text += 1;
        let text = strip_tags(&protected);
        let mut open = 0;
        let lines: Vec<String> =
            text.split('\n').map(|line| escape::escape_in(&escape::collapse(line), &mut open)).collect();
        return (kept.restore(trim(&tidy_lines(&lines.join("\n"))), &mut changes.maths), changes);
    };
    let markdown = Walker::new(&dom, options, &mut changes, images, &kept).block(dom.body());
    (kept.restore(trim(&tidy_lines(&markdown)), &mut changes.maths), changes)
}

/// A field that holds Markdown already, typed where HTML is saved: the
/// Markdown as it was typed. A field the note type shows as code is code,
/// unless it starts with a fence. Its inline images are added to `images`,
/// as [`to_markdown_after`] adds them.
pub fn markdown_as_written(
    html: &str,
    options: &ConvertOptions,
    images: &mut Vec<Vec<u8>>,
) -> (String, Changes) {
    if options.code_field && !starts_with_fence(html) {
        return to_markdown_after(html, options, images);
    }
    let mut changes = Changes::default();
    let page = without_sounds(&unmark(html), &mut changes);
    // Which text is maths and which is code is read from the Markdown.
    let kept = Kept::default();
    let text = if let Some(dom) = Dom::parse(&page) {
        written::written(&mut Walker::new(&dom, options, &mut changes, images, &kept), dom.body())
    } else {
        // HTML too costly to read as a browser would: its text, still Markdown.
        changes.read_as_text += 1;
        written::text(&strip_tags(&page))
    };
    let text = tidy_lines(&typed::finish(&text, options, &mut changes));
    changes.count_code(&text);
    (mochi::trim_blank_lines(&text).to_string(), changes)
}

/// The signs of Markdown in a field's text, but not in what the field shows
/// as code already.
pub(crate) fn markdown_signs(html: &str) -> Signs {
    let Some(dom) = Dom::parse(html) else {
        return typed::signs(&strip_tags(&divs_as_lines(html)).replace('\u{a0}', " "));
    };
    let (mut changes, mut images) = (Changes::default(), Vec::new());
    let (media, kept) = (BTreeSet::new(), Kept::default());
    let options = ConvertOptions { media: &media, code_field: false, language_hint: None };
    typed::signs(&written::typed_text(
        &Walker::new(&dom, &options, &mut changes, &mut images, &kept),
        dom.body(),
    ))
}

/// The names of the images `html` shows.
pub(crate) fn image_names(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    for (at, _) in lower.match_indices("<img") {
        let end = lower[at..].find('>').map_or(html.len(), |end| at + end);
        let Some(src) = lower[at..end].find("src=") else { continue };
        let value = &html[at + src + "src=".len()..end];
        let name = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next(),
            _ => value.split(|c: char| c.is_ascii_whitespace() || c == '/').next(),
        };
        let decoded = name.map(decode_entities);
        out.extend(decoded.map(|name| decode_uri_component(&name).unwrap_or(name)));
    }
    out
}

/// Whether `html` holds something to play, which Kata can't.
pub(crate) fn plays(html: &str) -> bool {
    let html = html.to_ascii_lowercase();
    ["[sound:", "<audio", "<video", "<iframe", "<object", "<embed"].iter().any(|tag| html.contains(tag))
}

/// The words a field shows, without reading it all: its sounds, comments and
/// the elements never kept are dropped with what they hold.
pub(crate) fn seen_text(html: &str) -> String {
    strip_tags(&without_dropped(&without_sounds(html, &mut Changes::default())))
}

/// `html` without its comments and the elements in [`walk::DROP`]. One never
/// closed is left, as its tag alone.
fn without_dropped(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut unclosed: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(tag) = lower[at..].find('<').map(|found| at + found) {
        out.push_str(&html[at..tag]);
        let inside = &lower[tag + 1..];
        let name = &inside[..inside.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(inside.len())];
        let close = match name {
            "" if inside.starts_with("!--") => Some("-->".to_string()),
            _ if walk::DROP.contains(&name) && !unclosed.contains(&name) => Some(format!("</{name}>")),
            _ => None,
        };
        let end = close.as_ref().and_then(|close| Some(lower[tag..].find(close.as_str())? + close.len()));
        at = tag + end.unwrap_or(1);
        if end.is_none() {
            out.push('<');
            if close.is_some() {
                unclosed.push(name);
            }
        }
    }
    out.push_str(&html[at..]);
    out
}

/// Whether a field has words or a picture, without reading it all: an
/// editor leaves a break or a space in one emptied.
pub(crate) fn shows_something(html: &str) -> bool {
    let picture = html.as_bytes().windows(4).any(|tag| tag.eq_ignore_ascii_case(b"<img"));
    picture || !seen_text(html).trim().is_empty()
}

/// Whether a field a note type shows as code reads as Markdown all the same,
/// as one does that a template keeps in a `<pre>` for its lines: it holds a
/// fence, or signs of Markdown and nothing of a program. Short words round
/// a fence read as a program's own lines, so they aren't asked.
pub(crate) fn is_markdown_in_pre(html: &str) -> bool {
    let text = strip_tags(&divs_as_lines(html)).replace('\u{a0}', " ");
    lines::holds_fence(&text) || typed::typed_markdown(&text)
}

/// Whether a field a note type shows as code is typed as a fence, so that
/// it is Markdown and not the code itself: its first line opens one. A
/// fence further in may be part of the code, in a comment say.
pub(crate) fn starts_with_fence(html: &str) -> bool {
    if !["```", "~~~"].iter().any(|mark| html.contains(mark)) {
        return false;
    }
    let text = strip_tags(&divs_as_lines(html)).replace('\u{a0}', " ");
    text.lines().find(|line| !line.trim().is_empty()).is_some_and(lines::holds_fence)
}

/// A field the note type shows as code: its lines and indents kept exactly.
fn code_field(html: &str, kept: &Kept, options: &ConvertOptions, changes: &mut Changes) -> Option<String> {
    let text = kept.written(&strip_tags(&divs_as_lines(html))).replace('\u{a0}', " ");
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
    let mut fences = Fences::default();
    let mut after_empty = false;
    for line in md.split('\n') {
        match fences.read(line) {
            Place::Inside => {
                lines.push(line);
                continue;
            }
            Place::Closes => {}
            Place::Outside | Place::Opens => {
                if line.is_empty() && after_empty {
                    continue;
                }
                after_empty = line.is_empty();
            }
        }
        lines.push(line.trim_end_matches([' ', '\t']));
    }
    lines.join("\n")
}
