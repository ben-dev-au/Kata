// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns the text of a card field into safe HTML.
//!
//! The pipeline: clozes become sentinel characters, Markdown becomes HTML
//! (comrak), the HTML is sanitised (ammonia), then the sentinels become
//! cloze spans. Everything a card contains passes the allowlist; the only
//! markup added after it is the cloze spans this crate builds itself.

mod answer;
mod clock;
mod cloze;
mod dollars;
mod highlight;
mod html;
mod markdown;
mod math;
mod picture;
mod plain;
mod probe;
mod sanitise;
mod segment;
// Shared with the integration tests.
#[cfg(test)]
#[path = "../tests/common/timing.rs"]
mod timing;

pub use answer::{
    ClozeAnswer, Reads, all_cloze_answers, as_html, cloze_answers, html_text, is_html, opens_html,
};
pub use clock::{MAX_FIELD_TIME, RenderClock, SLOW_FIELD_TIME};
pub use cloze::{blank_clozes, cloze_numbers, fill_clozes};
pub use dollars::{Piece, pieces};
pub use picture::{Form, Image, Picture, PictureBox, box_value, picture_numbers, without_boxes};
pub use plain::{Plain, answer_alone, hides, inside_a_line, plain_text, shown_text, trimmed_lines, unseen};

use std::cell::Cell;
use std::collections::BTreeSet;
use std::num::NonZeroU16;
use std::time::Duration;

use comrak::Options;
use highlight::Highlighter;
use markdown::Raw;
use probe::Verdict;
use sanitise::Sanitiser;

/// Goes up by one whenever the HTML for any input changes, so stored
/// renders from an older version can be found and redone.
pub const RENDER_VERSION: u32 = 4;

/// Renders card fields. Build one and reuse it: setting up is the costly part.
pub struct Renderer {
    markdown: Options<'static>,
    sanitiser: Sanitiser,
    clock: Option<Box<dyn RenderClock>>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    #[must_use]
    pub fn new() -> Self {
        Self { markdown: markdown::options(), sanitiser: Sanitiser::new(), clock: None }
    }

    /// A renderer that times each field by `clock`: raw HTML its probe is
    /// still judging after its share of `MAX_FIELD_TIME` shows as text, and
    /// each field reports how long it took. Without a clock, fields are
    /// judged by the work they need alone, the same on every device.
    #[must_use]
    pub fn with_clock(clock: Box<dyn RenderClock>) -> Self {
        Self { clock: Some(clock), ..Self::new() }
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

thread_local! {
    static UNTIMED: Renderer = Renderer::new();
}

/// The HTML a field's marked text renders to, as a card shows it, but
/// without highlighting (which only colours code where it stands) and
/// judged by its work alone, so the same everywhere: for working out which
/// cloze hints the card shows.
pub(crate) fn marked_html(marked: &str) -> String {
    UNTIMED.with(|renderer| {
        let card = CardRenderer { renderer, highlighter: Highlighter::spent() };
        card.field_html(marked, &Cell::new(Fallback::None), &Cell::new(false))
    })
}

/// Renders the fields of one card. They share one allowance of highlighted
/// code, so a card full of long code blocks still renders quickly. Fields
/// render one at a time: a field thrown away gives its highlighting back,
/// which must never include another field's, so a shared card renders
/// nothing:
///
/// ```compile_fail
/// let renderer = kata_render::Renderer::new();
/// let card = renderer.card();
/// let _ = card.render("x", false);
/// ```
pub struct CardRenderer<'r> {
    renderer: &'r Renderer,
    highlighter: Highlighter,
}

impl CardRenderer<'_> {
    /// One field's Markdown (its clozes already marked) as the card shows
    /// it: raw HTML too slow to judge shown as text, a field too slow or too
    /// big shown as plain text, sanitised.
    fn field_html(&self, text: &str, fallback: &Cell<Fallback>, timed_out: &Cell<bool>) -> String {
        let Renderer { markdown: options, sanitiser, clock } = self.renderer;
        let clock = clock.as_deref();
        let rendered = || {
            let allowance = self.highlighter.checkpoint();
            let written = markdown::to_html(text, options, Raw::Html, &self.highlighter);
            let mut html = written.html;
            match probe::judge(&html, clock) {
                Verdict::Light => {}
                // Raw HTML is the cause, or time ran out judging it: show it
                // as text, keeping the Markdown, judged by its work alone so
                // the time spent doesn't lose the Markdown too. A field with
                // no raw HTML would render the same, so is only judged again
                // by its work.
                verdict @ (Verdict::SlowToParse | Verdict::TooLong) => {
                    if written.has_raw_html {
                        self.highlighter.restore(allowance);
                        html = markdown::to_html(text, options, Raw::Text, &self.highlighter).html;
                        fallback.set(Fallback::RawHtmlAsText);
                        timed_out.set(verdict == Verdict::TooLong);
                    }
                    let judged_by_work = verdict == Verdict::SlowToParse && !written.has_raw_html;
                    if judged_by_work || probe::judge(&html, None) != Verdict::Light {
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
        rendered().unwrap_or_else(|allowance| {
            fallback.set(Fallback::PlainText);
            self.highlighter.restore(allowance);
            sanitise::plain(text)
        })
    }

    /// Render the front of a picture card: its question, then its picture
    /// with its boxes over it (`docs/rendering.md`).
    #[must_use]
    pub fn render_picture(&mut self, front: &str) -> Rendered {
        let picture = Picture::read(front);
        let mut rendered = self.render_field(&picture.question, false);
        if let Some(image) = &picture.image {
            // Through the same allowlist as any image, then taken out of its paragraph.
            let shown = self.render_field(image.line, false);
            let img = shown.html.trim_end();
            let img = img.strip_prefix("<p>").and_then(|h| h.strip_suffix("</p>")).unwrap_or_default();
            rendered.html.push_str(&picture::picture_html(img, &picture.boxes));
            rendered.took = rendered.took.zip(shown.took).map(|(a, b)| a + b);
        }
        rendered
    }

    /// Render one field to HTML. With `clozes` off, cloze syntax is plain
    /// text.
    #[must_use]
    pub fn render(&mut self, markdown: &str, clozes: bool) -> String {
        self.render_field(markdown, clozes).html
    }

    /// Render one field and report the clozes it couldn't hide, how long it
    /// took and how it fell back.
    #[must_use]
    pub fn render_field(&mut self, markdown: &str, clozes: bool) -> Rendered {
        let clock = self.renderer.clock.as_deref();
        let start = clock.map(RenderClock::now);
        let fallback = Cell::new(Fallback::None);
        let timed_out = Cell::new(false);
        let to_html = |text: &str| self.field_html(text, &fallback, &timed_out);
        let (html, unhideable) = if clozes {
            // Clozes become sentinels before Markdown, survive it and the
            // sanitiser as plain characters, then become spans.
            let marked = cloze::mark(markdown);
            let (html, placed) = segment::segment(&to_html(&marked.text), &marked.numbers);
            // A line holding only a marker (`{{c1::` above a list, `}}` below
            // it) leaves an empty paragraph once its marker becomes a span
            // boundary. Drop it, so it adds no space.
            let html = if html.contains(EMPTY_PARAGRAPH) { html.replace(EMPTY_PARAGRAPH, "") } else { html };
            let unhideable = cloze::cloze_counts(markdown)
                .into_iter()
                .filter(|(number, count)| placed.get(number).copied().unwrap_or(0) < *count)
                .filter_map(|(number, _)| NonZeroU16::new(number))
                .collect();
            (html, unhideable)
        } else {
            (to_html(markdown), BTreeSet::new())
        };
        let took = clock.zip(start).map(|(clock, start)| clock.now().saturating_sub(start));
        Rendered { html, unhideable, took, fallback: fallback.get(), timed_out: timed_out.get() }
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
    /// How long it took, given a clock.
    pub took: Option<Duration>,
    /// What it showed as text instead of HTML.
    pub fallback: Fallback,
    /// Whether that was because time ran out: it may render as HTML another
    /// time.
    pub timed_out: bool,
}

/// What of a field was shown as text instead of HTML.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// Nothing: it rendered in full.
    None,
    /// Its raw HTML, too heavy to sanitise; its Markdown still rendered.
    RawHtmlAsText,
    /// All of it, as plain escaped text.
    PlainText,
}
