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

use comrak::Options;
use sanitise::Sanitiser;

/// Goes up by one whenever the HTML for any input changes, so stored
/// renders from an older version can be found and redone.
pub const RENDER_VERSION: u32 = 1;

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

    /// Renders one field. With `clozes` off, cloze syntax is plain text.
    #[must_use]
    pub fn render(&self, markdown: &str, clozes: bool) -> String {
        if !clozes {
            return self.sanitiser.clean(&markdown::to_html(markdown, &self.markdown));
        }
        // Clozes become sentinels before Markdown, survive it and the
        // sanitiser as plain characters, then become spans.
        let marked = cloze::mark(markdown);
        let clean = self.sanitiser.clean(&markdown::to_html(&marked, &self.markdown));
        segment::segment(&clean)
    }
}
