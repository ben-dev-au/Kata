// SPDX-License-Identifier: AGPL-3.0-or-later
//! Turns the text of a card field into safe HTML.
//!
//! The pipeline is Markdown (comrak), then sanitising (ammonia) last, so
//! nothing a card contains can skip the allowlist.

mod cloze;
mod markdown;
mod sanitise;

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
        let _ = clozes;
        let html = markdown::to_html(markdown, &self.markdown);
        self.sanitiser.clean(&html)
    }
}
