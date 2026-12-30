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

pub(crate) const TAGS: &[&str] = &[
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
    "label",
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

/// Taken out with all they hold; the tags of any other element not in `TAGS`
/// go, and what it holds stays.
pub(crate) const CLEARED: [&str; 6] = ["script", "style", "template", "textarea", "title", "noscript"];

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
            .clean_content_tags(HashSet::from(CLEARED))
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

/// Show a field as plain text, for one the sanitiser would be slow on.
/// Kata escapes it itself, so it is safe without the sanitiser.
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
        ("img", "src") => (scheme(value).is_none() && !from_root(value)).then_some(Cow::Borrowed(value)),
        // Maths elements: inline or display in a span, display in a div.
        ("span", "data-math-style") => matches!(value, "inline" | "display").then_some(Cow::Borrowed(value)),
        ("div", "data-math-style") => (value == "display").then_some(Cow::Borrowed(value)),
        // Read as a browser reads it, so `" #x"` follows the prefix too.
        ("a", "href") => match as_read(value).strip_prefix('#') {
            Some(fragment) => Some(Cow::Owned(format!("#{ID_PREFIX}{fragment}"))),
            None => Some(Cow::Borrowed(value)),
        },
        _ => Some(Cow::Borrowed(value)),
    }
}

/// Read a URL as the URL standard does: strip leading and trailing control
/// characters and spaces, and skip tabs and newlines inside.
fn as_read(url: &str) -> String {
    url.trim_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect()
}

/// Whether a URL with no scheme starts at the root (`/x`) or names another
/// host (`//host/x`), read the way a browser reads it: leading spaces
/// trimmed, tabs and newlines ignored, and `\\` taken as `/`. Either way it
/// isn't the deck's own media, which is named relative to the deck.
fn from_root(url: &str) -> bool {
    as_read(url).starts_with(['/', '\\'])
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
    fn huge_plain_text_is_written_within_budget() {
        let text = "a & b\n".repeat(200_000);
        let start = crate::timing::Stopwatch::now();
        let html = super::plain(&text);
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
        assert_eq!(html.matches("<br>").count(), 199_999);
        assert_eq!(html.matches("a &amp; b").count(), 200_000);
    }

    #[test]
    fn language_classes_match_the_highlighted_languages() {
        for ((name, _), class) in super::LANGUAGES.iter().zip(super::LANGUAGE_CLASSES) {
            assert_eq!(class, format!("language-{name}"));
        }
    }

    #[test]
    fn root_paths_are_read_like_a_browser() {
        for url in ["//x", " //x", "/\t/x", "\\\\x", "/\\x", "\\/x", "/\n/x", "/x", "\\x", "\t/x"] {
            assert!(super::from_root(url), "{url:?}");
        }
        for url in ["x//y", "./x", "a.png", "media/a.png", "x/"] {
            assert!(!super::from_root(url), "{url:?}");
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
