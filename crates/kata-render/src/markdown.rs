// SPDX-License-Identifier: AGPL-3.0-or-later
//! Markdown to (unsanitised) HTML with comrak.

use comrak::options::Plugins;
use comrak::{Arena, Options};

use crate::highlight::Highlighter;
use crate::math;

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
    // Maths: `$..$`, `$$..$$`, `` $`..`$ `` and ```` ```math ```` blocks. comrak's
    // dollar rules are strict, so prices like `$5 and $10` stay text.
    options.extension.math_dollars = true;
    options.extension.math_code = true;
    options.render.r#unsafe = true;
    options
}

/// Renders with maths in Kata's one form and fenced code going through
/// Kata's highlighter.
pub(crate) fn to_html(text: &str, options: &Options<'_>) -> String {
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, text, options);
    math::mark(root);
    let highlighter = Highlighter;
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(&highlighter);
    let mut html = String::with_capacity(text.len() * 2);
    // Writing to a String can't fail.
    let _ = comrak::format_html_with_plugins(root, options, &mut html, &plugins);
    html
}
