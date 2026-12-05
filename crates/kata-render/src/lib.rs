// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns the text of a card field into safe HTML.
//!
//! The pipeline: clozes become sentinel characters, Markdown becomes HTML
//! (comrak), the HTML is sanitised (ammonia), then the sentinels become
//! cloze spans. Everything a card contains passes the allowlist; the only
//! markup added after it is the cloze spans this crate builds itself.

mod cloze;
mod highlight;
mod html;
mod markdown;
mod math;
mod probe;
mod sanitise;
mod segment;
mod watch;

pub use cloze::cloze_numbers;
pub use watch::{MAX_FIELD_TIME, RenderWatch, SLOW_FIELD_TIME};

use std::cell::Cell;
use std::collections::BTreeSet;
use std::num::NonZeroU16;

use comrak::Options;
use highlight::Highlighter;
use markdown::Raw;
use probe::Verdict;
use sanitise::Sanitiser;
use watch::Deadline;

/// Goes up by one whenever the HTML for any input changes, so stored
/// renders from an older version can be found and redone.
pub const RENDER_VERSION: u32 = 2;

/// Renders card fields. Build one and reuse it: setting up is the costly part.
pub struct Renderer {
    markdown: Options<'static>,
    sanitiser: Sanitiser,
    watch: Option<Box<dyn RenderWatch>>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    #[must_use]
    pub fn new() -> Self {
        Self { markdown: markdown::options(), sanitiser: Sanitiser::new(), watch: None }
    }

    /// A renderer that times each field by `watch`: raw HTML still being
    /// judged at `MAX_FIELD_TIME` shows as text, and fields over
    /// `SLOW_FIELD_TIME` are reported to it. Without a watch, fields are
    /// judged by the work they need alone, the same on every device.
    #[must_use]
    pub fn with_watch(watch: Box<dyn RenderWatch>) -> Self {
        Self { watch: Some(watch), ..Self::new() }
    }

    /// Start rendering one card. Render all its fields through the result,
    /// so they share one allowance of highlighted code.
    #[must_use]
    pub fn card(&self) -> CardRenderer<'_> {
        CardRenderer { renderer: self, highlighter: Highlighter::new() }
    }

    /// Render a field that stands alone, as a card of its own. With `clozes`
    /// off, cloze syntax is plain text.
    #[must_use]
    pub fn render(&self, markdown: &str, clozes: bool) -> String {
        self.card().render(markdown, clozes)
    }

    /// Render a field that stands alone and report the clozes it couldn't
    /// hide.
    #[must_use]
    pub fn render_field(&self, markdown: &str, clozes: bool) -> Rendered {
        self.card().render_field(markdown, clozes)
    }
}

/// HTML any field may grow to, and how many times its text's length a
/// longer field's may.
const MAX_HTML_FLOOR: usize = 1_000_000;
const MAX_GROWTH: usize = 64;

/// Whether `html` is far longer than any field of `text` bytes needs.
/// Highlighted code grows about 15 times; a table header a thousand columns
/// wide, or formatting reopened in every block, grows hundreds of times,
/// and every card's HTML is stored.
fn is_bloated(html: usize, text: usize) -> bool {
    html > MAX_HTML_FLOOR.max(text.saturating_mul(MAX_GROWTH))
}

/// What a paragraph holding only cloze markers becomes.
const EMPTY_PARAGRAPH: &str = "<p></p>\n";

/// Renders the fields of one card. They share one allowance of highlighted
/// code, so a card full of long code blocks still renders quickly.
pub struct CardRenderer<'r> {
    renderer: &'r Renderer,
    highlighter: Highlighter,
}

impl CardRenderer<'_> {
    /// Render one field to HTML. With `clozes` off, cloze syntax is plain
    /// text.
    #[must_use]
    pub fn render(&self, markdown: &str, clozes: bool) -> String {
        self.render_field(markdown, clozes).html
    }

    /// Render one field and report the clozes it couldn't hide.
    #[must_use]
    pub fn render_field(&self, markdown: &str, clozes: bool) -> Rendered {
        let Renderer { markdown: options, sanitiser, watch } = self.renderer;
        let deadline = Deadline::start(watch.as_deref());
        // Whether any of the field's HTML was shown as text.
        let as_text = Cell::new(false);
        let rendered = |text: &str| {
            let allowance = self.highlighter.checkpoint();
            let mut html = markdown::to_html(text, options, Raw::Html, &self.highlighter);
            match probe::judge(&html, &deadline) {
                Verdict::Light => {}
                // Raw HTML is the cause, or the time ran out judging it:
                // show it as text, keeping the Markdown, judged by its work
                // alone so the time spent doesn't lose the Markdown too.
                Verdict::SlowToParse | Verdict::TooLong => {
                    as_text.set(true);
                    self.highlighter.restore(allowance);
                    html = markdown::to_html(text, options, Raw::Text, &self.highlighter);
                    if probe::judge(&html, &Deadline::none()) != Verdict::Light {
                        return Err(allowance);
                    }
                }
                // Text full of `&`: shown as text, it would be the same.
                Verdict::SlowToWrite => return Err(allowance),
            }
            let html = sanitiser.clean(&html);
            if is_bloated(html.len(), text.len()) { Err(allowance) } else { Ok(html) }
        };
        // A field shown as plain text gives its highlighting back to the card.
        let to_html = |text: &str| {
            rendered(text).unwrap_or_else(|allowance| {
                as_text.set(true);
                self.highlighter.restore(allowance);
                sanitise::plain(text)
            })
        };
        if !clozes {
            let html = to_html(markdown);
            deadline.finish(markdown, as_text.get());
            return Rendered { html, unhideable: BTreeSet::new() };
        }
        // Clozes become sentinels before Markdown, survive it and the
        // sanitiser as plain characters, then become spans.
        let marked = cloze::mark(markdown);
        let (html, placed) = segment::segment(&to_html(&marked));
        // A line holding only a marker (`{{c1::` above a list, `}}` below
        // it) leaves an empty paragraph once its marker becomes a span
        // boundary. Drop it, so it adds no space.
        let html = if html.contains(EMPTY_PARAGRAPH) { html.replace(EMPTY_PARAGRAPH, "") } else { html };
        let unhideable = cloze::cloze_counts(markdown)
            .into_iter()
            .filter(|(number, count)| placed.get(number).copied().unwrap_or(0) < *count)
            .filter_map(|(number, _)| NonZeroU16::new(number))
            .collect();
        deadline.finish(markdown, as_text.get());
        Rendered { html, unhideable }
    }
}

/// A rendered field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    /// Safe HTML, ready to show.
    pub html: String,
    /// Clozes the field asks that sit where they can't be hidden (an image's
    /// alt text, a link address, a comment), so their prompts would show the
    /// answer. The editor warns about these; the prompts still exist, since
    /// prompts come from the text alone and never change with the renderer.
    pub unhideable: BTreeSet<NonZeroU16>,
}
