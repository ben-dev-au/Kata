// SPDX-License-Identifier: AGPL-3.0-or-later
//! Helpers shared by the rendering tests. The safety check parses the HTML
//! the way a browser tokenises it, so it judges tags and attributes, not text.
#![allow(dead_code)]

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use std::cell::RefCell;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Start { name: String, attrs: Vec<(String, String)> },
    End { name: String },
    Text(String),
}

#[derive(Default)]
struct Sink {
    out: RefCell<Vec<Tok>>,
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut out = self.out.borrow_mut();
        match token {
            Token::TagToken(tag) => {
                let name = tag.name.to_string();
                out.push(match tag.kind {
                    TagKind::StartTag => Tok::Start {
                        name,
                        attrs: tag
                            .attrs
                            .iter()
                            .map(|a| (a.name.local.to_string(), a.value.to_string()))
                            .collect(),
                    },
                    TagKind::EndTag => Tok::End { name },
                });
            }
            Token::CharacterTokens(text) => match out.last_mut() {
                Some(Tok::Text(prev)) => prev.push_str(&text),
                _ => out.push(Tok::Text(text.to_string())),
            },
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// The HTML as a browser's tokeniser sees it.
pub fn tokens(html: &str) -> Vec<Tok> {
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from_slice(html));
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.out.take()
}

const FORBIDDEN_TAGS: &[&str] = &[
    "script", "style", "iframe", "frame", "object", "embed", "form", "button", "meta", "base", "svg", "math",
    "link", "template", "textarea", "select", "audio", "video", "source", "track", "portal",
];
const FORBIDDEN_ATTRS: &[&str] =
    &["style", "srcdoc", "formaction", "action", "background", "poster", "srcset"];

/// Panics if `html` contains anything that could run script, restyle the
/// page, shadow the app's own names or load a resource from outside the
/// card's own media and `https:`.
/// The characters the renderer uses for cloze markers; none may reach the
/// output when clozes are on.
pub const SENTINELS: [char; 3] = ['\u{1D000}', '\u{1D001}', '\u{1D002}'];

pub fn assert_safe(html: &str) {
    for tok in tokens(html) {
        let Tok::Start { name, attrs } = tok else { continue };
        assert!(!FORBIDDEN_TAGS.contains(&name.as_str()), "<{name}> in {html}");
        for (attr, value) in attrs {
            assert!(!attr.starts_with("on"), "{attr} on <{name}> in {html}");
            assert!(!FORBIDDEN_ATTRS.contains(&attr.as_str()), "{attr} on <{name}> in {html}");
            assert!(!attr.contains(':'), "namespaced {attr} on <{name}> in {html}");
            let shadows = attr == "name" || (attr == "id" && !value.starts_with("kata-"));
            assert!(!shadows, "{attr}={value:?} on <{name}> could shadow page names in {html}");
            if attr == "href" {
                let ok = matches!(scheme(&value).as_deref(), None | Some("https" | "http" | "mailto"));
                assert!(ok, "href {value:?} in {html}");
            }
            if attr == "src" {
                // Browsers ignore tabs and newlines and read `\\` as `/`.
                let path: String =
                    value.trim().chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
                let ok = !value.chars().any(char::is_control)
                    && scheme(&value).is_none()
                    && !path.replace('\\', "/").starts_with("//");
                assert!(ok, "src {value:?} in {html}");
            }
        }
    }
}

/// A URL's scheme, read the way a browser reads it.
fn scheme(url: &str) -> Option<String> {
    let cleaned: String =
        url.trim_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let (scheme, _) = cleaned.split_once(':')?;
    let mut chars = scheme.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then(|| scheme.to_ascii_lowercase())
}

#[test]
fn the_checker_catches_what_it_should() {
    for bad in [
        "<script>x</script>",
        "<img src=x onerror=y>",
        r#"<a href="javascript:x">a</a>"#,
        r#"<a href=" JaVa&#x09;Script:x">a</a>"#,
        r#"<img src="http://x/y.png">"#,
        r#"<img src="https://x/y.png">"#,
        r#"<img src="/&#9;/x/y.png">"#,
        r#"<img src="\\x/y.png">"#,
        "<img src=\"&#1;http://x/y.png\">",
        "<img src=\"&#x1f;//x/y.png\">",
        r#"<img src="//x/y.png">"#,
        r#"<p style="x">a</p>"#,
        r#"<a id="config">a</a>"#,
        r#"<a xlink:href="x">a</a>"#,
    ] {
        assert!(std::panic::catch_unwind(|| assert_safe(bad)).is_err(), "missed {bad}");
    }
    assert_safe(r#"<p>javascript: style= <img alt="javascript:x" src="a.png"></p>"#);
}

/// Panics unless every end tag closes the most recent open element
/// (void elements aside), so the markup is well-formed.
pub fn assert_balanced(html: &str) {
    const VOID: &[&str] = &["br", "hr", "img", "input", "wbr"];
    let mut open: Vec<String> = Vec::new();
    for tok in tokens(html) {
        match tok {
            Tok::Start { name, .. } if !VOID.contains(&name.as_str()) => open.push(name),
            Tok::End { name } => {
                let top = open.pop();
                assert_eq!(top.as_deref(), Some(name.as_str()), "mismatched </{name}> in {html}");
            }
            _ => {}
        }
    }
    assert!(open.is_empty(), "unclosed {open:?} in {html}");
}

/// The text inside `kata-cloze` spans for cloze `number`, and the text
/// outside every cloze span.
pub fn cloze_text(html: &str, number: u16) -> (String, String) {
    let wanted = number.to_string();
    let (mut inside, mut outside) = (String::new(), String::new());
    let mut stack: Vec<Option<bool>> = Vec::new();
    for tok in tokens(html) {
        match tok {
            Tok::Start { name, attrs } => {
                let cloze = attrs.iter().any(|(k, v)| k == "class" && v == "kata-cloze");
                let this = attrs.iter().any(|(k, v)| k == "data-cloze" && *v == wanted);
                if !["br", "hr", "img", "input", "wbr"].contains(&name.as_str()) {
                    stack.push(cloze.then_some(this));
                }
            }
            Tok::End { .. } => {
                stack.pop();
            }
            // Inside when any enclosing cloze span (they can nest around
            // maths) is this cloze; text in other clozes is neither.
            Tok::Text(t) => {
                if stack.contains(&Some(true)) {
                    inside.push_str(&t);
                } else if !stack.contains(&Some(false)) {
                    outside.push_str(&t);
                }
            }
        }
    }
    (inside, outside)
}

/// The time limit for one pathological input. Optimised builds get the
/// plan's 1 s. Debug builds get 5 s: our own code is unoptimised there and
/// tests share the processor, yet anything quadratic still blows far past it.
pub const BUDGET: std::time::Duration = if cfg!(debug_assertions) {
    std::time::Duration::from_secs(5)
} else {
    std::time::Duration::from_secs(1)
};

/// The CPU time this thread has used: load elsewhere doesn't stretch it,
/// as it stretches long runs more than short ones on a wall clock.
fn cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(u64::try_from(t.tv_sec).unwrap_or(0), u32::try_from(t.tv_nsec).unwrap_or(0))
}

/// Assert the CPU time `run` takes on `input(n)` grows linearly: the full
/// size takes under 12 times as long as an eighth of it (8 when linear, up
/// to 64 when quadratic). The sizes alternate over three rounds and the
/// fastest of each counts. Time only the renderer: checks on its output
/// are linear too and would hide growth, so the full size's output is
/// returned to check untimed.
pub fn assert_linear(input: impl Fn(usize) -> String, n: usize, run: impl Fn(&str) -> String) -> String {
    let (small_text, large_text) = (input(n / 8), input(n));
    let time = |text: &str| {
        let start = cpu();
        let out = run(text);
        (cpu().saturating_sub(start), out)
    };
    let (mut small, mut large, mut out) = (Duration::MAX, Duration::MAX, String::new());
    for _ in 0..3 {
        small = small.min(time(&small_text).0);
        let (took, html) = time(&large_text);
        (large, out) = (large.min(took), html);
    }
    assert!(large < small * 12, "{} took {small:?}, {n} took {large:?}", n / 8);
    out
}
