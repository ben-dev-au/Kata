// SPDX-License-Identifier: AGPL-3.0-or-later
//! Markdown to (unsanitised) HTML with comrak.

use comrak::Options;

/// GitHub-style Markdown. Every `CommonMark` emphasis style keeps its standard
/// meaning, so `underline` stays off (it would turn `__x__` into underline).
/// Raw HTML is passed through here and cleaned by the sanitiser afterwards.
pub(crate) fn options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    options.render.r#unsafe = true;
    options
}

pub(crate) fn to_html(text: &str, options: &Options<'_>) -> String {
    comrak::markdown_to_html(text, options)
}
