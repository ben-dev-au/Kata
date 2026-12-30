// SPDX-License-Identifier: AGPL-3.0-or-later
//! The images some HTML shows, told without parsing it whole.

use std::ops::Range;

use super::dom::Dom;
use super::escape::decode_uri_component;
use super::maths::tag_end;

const OPENER: &str = "<img";

/// Each image tag of `html`, by where it is; one never closed runs to the end.
pub(crate) fn image_tags(html: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        let rest = &html.as_bytes()[from..];
        let start =
            from + rest.windows(OPENER.len()).position(|at| at.eq_ignore_ascii_case(OPENER.as_bytes()))?;
        from = tag_end(&html[start..]).map_or(html.len(), |end| start + end + 1);
        Some(start..from)
    })
}

/// The name of the image that `tag` shows.
pub(crate) fn image_name(tag: &str) -> Option<String> {
    let name = decoded(source(tag.strip_suffix('>').unwrap_or(tag))?);
    Some(decode_uri_component(&name).unwrap_or(name))
}

/// The value of an attribute with its entities read: one with no `;` after
/// it may be part of a word there, which it never is in text.
fn decoded(value: &str) -> String {
    if !value.contains(['&', '\r', '\0']) {
        return value.to_owned();
    }
    let tag = format!("<img src=\"{}\">", value.replace('"', "&quot;"));
    let read = Dom::parse(&tag).and_then(|dom| {
        let image = dom.elements(dom.body()).next()?;
        dom.attr(image, "src").map(str::to_owned)
    });
    read.unwrap_or_else(|| value.to_owned())
}

/// The value of the first `src` of an image tag, as it is written.
fn source(tag: &str) -> Option<&str> {
    let mut rest = &tag[OPENER.len()..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        // A `=` with no name before it starts one.
        let first = rest.chars().next()?.len_utf8();
        let ends = |c: char| c.is_ascii_whitespace() || matches!(c, '/' | '=');
        let (name, after) = rest.split_at(rest[first..].find(ends).map_or(rest.len(), |end| first + end));
        let Some(value) = after.trim_ascii_start().strip_prefix('=').map(str::trim_ascii_start) else {
            if name.eq_ignore_ascii_case("src") {
                return Some("");
            }
            rest = after;
            continue;
        };
        let value = if let Some(quote @ ('"' | '\'')) = value.chars().next() {
            let (value, after) = value[1..].split_once(quote).unwrap_or((&value[1..], ""));
            rest = after;
            value
        } else {
            let end = value.find(|c: char| c.is_ascii_whitespace()).unwrap_or(value.len());
            rest = &value[end..];
            value[..end].trim_end_matches('/')
        };
        if name.eq_ignore_ascii_case("src") {
            return Some(value);
        }
    }
}
