// SPDX-License-Identifier: AGPL-3.0-or-later
//! The allowlist every render passes through last. Shared decks can contain
//! anything, so only what cards need is kept.

use ammonia::Builder;

use crate::cloze;
use crate::highlight::{LANGUAGES, TokenClass};
use crate::html;
use crate::math;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Prefix for every id a card produces, so a card can never shadow a name
/// the app's own page uses (DOM clobbering).
pub(crate) const ID_PREFIX: &str = "kata-";

const TAGS: &[&str] = &[
    "a",
    "abbr",
    "b",
    "blockquote",
    "br",
    "code",
    "dd",
    "del",
    "details",
    "div",
    "dl",
    "dt",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "input",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
    "var",
];

const TAG_ATTRIBUTES: &[(&str, &[&str])] = &[
    ("a", &["href", "title", "id"]),
    ("abbr", &["title"]),
    ("div", &["data-math-style"]),
    ("img", &["src", "alt", "title", "width", "height"]),
    ("input", &["checked", "disabled"]),
    ("li", &["id"]),
    ("ol", &["start"]),
    ("span", &["data-math-style"]),
    ("sup", &["id"]),
    ("td", &["align"]),
    ("th", &["align"]),
];

/// `language-<name>` for each highlighted language.
const LANGUAGE_CLASSES: [&str; LANGUAGES.len()] = {
    // Spelled out so the allowlist is a fixed, reviewable list.
    [
        "language-bash",
        "language-c",
        "language-cpp",
        "language-csharp",
        "language-css",
        "language-go",
        "language-html",
        "language-java",
        "language-javascript",
        "language-json",
        "language-kotlin",
        "language-lua",
        "language-markdown",
        "language-php",
        "language-python",
        "language-ruby",
        "language-rust",
        "language-sql",
        "language-swift",
        "language-toml",
        "language-tsx",
        "language-typescript",
        "language-yaml",
    ]
};

pub(crate) struct Sanitiser {
    builder: Builder<'static>,
}

impl Sanitiser {
    pub(crate) fn new() -> Self {
        let mut builder = Builder::empty();
        builder
            .tags(TAGS.iter().copied().collect())
            .clean_content_tags(HashSet::from([
                "script", "style", "template", "textarea", "title", "noscript",
            ]))
            .tag_attributes(
                TAG_ATTRIBUTES
                    .iter()
                    .map(|(tag, attrs)| (*tag, attrs.iter().copied().collect()))
                    .collect::<HashMap<_, HashSet<_>>>(),
            )
            .allowed_classes(HashMap::from([
                ("span", TokenClass::ALL.iter().map(|c| c.css_class()).chain([math::CLASS]).collect()),
                ("div", HashSet::from([math::CLASS])),
                ("code", LANGUAGE_CLASSES.iter().copied().collect()),
            ]))
            .generic_attributes(HashSet::from(["lang", "dir"]))
            // Only one forced value: ammonia adds forced values in hash order, so
            // forcing two would make the output differ between devices.
            .set_tag_attribute_value("input", "type", "checkbox")
            .url_schemes(HashSet::from(["https", "http", "mailto"]))
            .link_rel(Some("noopener noreferrer nofollow"))
            .id_prefix(Some(ID_PREFIX))
            .strip_comments(true)
            .attribute_filter(filter);
        Self { builder }
    }

    pub(crate) fn clean(&self, html: &str) -> String {
        self.builder.clean(html).to_string()
    }
}

/// The most bytes the sanitiser's writer may search in one field, as
/// `slow_to_write` estimates it (about 0.1 s).
const MAX_SEARCHED: u64 = 2_500_000_000;

/// Whether the sanitiser would be slow writing `html` out. Its writer (in
/// `html5ever`) searches on to the next `<`, `>` or quote at every `&` and
/// every character from U+0080 to U+00BF in a text or attribute, so a long
/// stretch full of them costs its length for each. Every stretch between
/// one `<` or `>` (or its escape) and the next counts whole. The estimate
/// follows the text as written, not every way the parser can move it, so
/// it guards against accidents and plain abuse, not every crafted field.
pub(crate) fn slow_to_write(html: &str) -> bool {
    let bytes = html.as_bytes();
    let (mut searched, mut stretch, mut stops) = (0u64, 0u64, 0u64);
    for (i, &b) in bytes.iter().enumerate() {
        let ends = match b {
            b'<' | b'>' => true,
            b'&' => {
                let entity = &bytes[i + 1..];
                entity.starts_with(b"lt;") || entity.starts_with(b"gt;")
            }
            _ => false,
        };
        if ends {
            searched = searched.saturating_add(stretch.saturating_mul(stops));
            if searched > MAX_SEARCHED {
                return true;
            }
            (stretch, stops) = (0, 0);
            continue;
        }
        stretch += 1;
        stops += u64::from(b == b'&' || b == 0xC2);
    }
    searched.saturating_add(stretch.saturating_mul(stops)) > MAX_SEARCHED
}

/// A field as plain text, for one the sanitiser would be slow on. Kata
/// escapes it itself, so it is safe without the sanitiser.
pub(crate) fn plain(text: &str) -> String {
    let mut html = String::with_capacity(text.len() + text.len() / 4 + 16);
    html.push_str("<p>");
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            html.push_str("<br>\n");
        }
        // Writing to a String can't fail.
        let _ = html::escape_into(&mut html, line);
    }
    html.push_str("</p>\n");
    html
}

/// Judge an attribute value after ammonia's own rules. Images load only the
/// deck's own media (relative paths), so a shared deck can't track who
/// studies it. In-page links follow the id prefix. Drop any attribute
/// holding a cloze marker: the markers come out after sanitising, so the
/// value would change after it was judged (`java` and `script:` would join
/// up).
fn filter<'u>(element: &str, attribute: &str, value: &'u str) -> Option<Cow<'u, str>> {
    if value.contains(cloze::SENTINELS) {
        return None;
    }
    match (element, attribute) {
        // Browsers strip and skip control characters in URLs, so an address
        // holding one can't be judged by its text. Drop it.
        ("img", "src") if value.chars().any(char::is_control) => None,
        ("img", "src") => (scheme(value).is_none() && !network_path(value)).then_some(Cow::Borrowed(value)),
        // Maths elements: inline or display in a span, display in a div.
        ("span", "data-math-style") => matches!(value, "inline" | "display").then_some(Cow::Borrowed(value)),
        ("div", "data-math-style") => (value == "display").then_some(Cow::Borrowed(value)),
        ("a", "href") if value.starts_with('#') => Some(Cow::Owned(format!("#{ID_PREFIX}{}", &value[1..]))),
        _ => Some(Cow::Borrowed(value)),
    }
}

/// Read a URL as the URL standard does: strip leading and trailing control
/// characters and spaces, and skip tabs and newlines inside.
fn as_read(url: &str) -> String {
    url.trim_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect()
}

/// Whether a URL with no scheme names another host (`//host/x`), read the
/// way a browser reads it: leading spaces trimmed, tabs and newlines ignored,
/// and `\\` taken as `/`.
fn network_path(url: &str) -> bool {
    let url = as_read(url);
    let mut slashes = url.chars();
    matches!((slashes.next(), slashes.next()), (Some('/' | '\\'), Some('/' | '\\')))
}

/// The URL's scheme, lowercased, read the way a browser reads it: leading
/// spaces trimmed and tabs or newlines ignored.
fn scheme(url: &str) -> Option<String> {
    let cleaned = as_read(url);
    let (scheme, _) = cleaned.split_once(':')?;
    let mut chars = scheme.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then(|| scheme.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::scheme;

    #[test]
    fn language_classes_match_the_highlighted_languages() {
        for ((name, _), class) in super::LANGUAGES.iter().zip(super::LANGUAGE_CLASSES) {
            assert_eq!(class, format!("language-{name}"));
        }
    }

    #[test]
    fn network_paths_are_read_like_a_browser() {
        for url in ["//x", " //x", "/\t/x", "\\\\x", "/\\x", "\\/x", "/\n/x"] {
            assert!(super::network_path(url), "{url:?}");
        }
        for url in ["/x", "x//y", "./x", "a.png"] {
            assert!(!super::network_path(url), "{url:?}");
        }
    }

    #[test]
    fn schemes_are_read_like_a_browser() {
        assert_eq!(scheme("https://x").as_deref(), Some("https"));
        assert_eq!(scheme("  HTTP://x").as_deref(), Some("http"));
        assert_eq!(scheme("ht\ttp://x").as_deref(), Some("http"));
        assert_eq!(scheme("cell.png"), None);
        assert_eq!(scheme("media/a:b.png"), None);
        assert_eq!(scheme("1http://x"), None);
    }
}
