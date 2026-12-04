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
mod sanitise;
mod segment;

pub use cloze::cloze_numbers;

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use comrak::Options;
use sanitise::Sanitiser;

/// Goes up by one whenever the HTML for any input changes, so stored
/// renders from an older version can be found and redone.
pub const RENDER_VERSION: u32 = 2;

/// Renders card fields. Build one and reuse it: setting up is the costly part.
pub struct Renderer {
    markdown: Options<'static>,
    sanitiser: Sanitiser,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    #[must_use]
    pub fn new() -> Self {
        Self { markdown: markdown::options(), sanitiser: Sanitiser::new() }
    }

    /// Renders one field to HTML. With `clozes` off, cloze syntax is plain
    /// text.
    #[must_use]
    pub fn render(&self, markdown: &str, clozes: bool) -> String {
        self.render_field(markdown, clozes).html
    }

    /// Renders one field and reports the clozes it couldn't hide.
    #[must_use]
    pub fn render_field(&self, markdown: &str, clozes: bool) -> Rendered {
        if !clozes {
            let html = self.sanitiser.clean(&markdown::to_html(markdown, &self.markdown));
            return Rendered { html, unhideable: BTreeSet::new() };
        }
        // Clozes become sentinels before Markdown, survive it and the
        // sanitiser as plain characters, then become spans.
        let marked = cloze::mark(markdown);
        let clean = self.sanitiser.clean(&markdown::to_html(&marked, &self.markdown));
        let (html, placed) = segment::segment(&clean);
        let unhideable = cloze::cloze_counts(markdown)
            .into_iter()
            .filter(|(number, count)| placed.get(number).copied().unwrap_or(0) < *count)
            .filter_map(|(number, _)| NonZeroU16::new(number))
            .collect();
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
