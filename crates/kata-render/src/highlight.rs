// SPDX-License-Identifier: AGPL-3.0-or-later
//! Code highlighting, mapped onto Kata's ten token classes.
//!
//! The highlighter library (`syntect` with the `two-face` grammars) stays
//! behind `highlight` and `TokenClass`, so it can be swapped for another
//! without touching the rest of the renderer.

use std::fmt;
use std::ops::Range;
use std::sync::OnceLock;

use comrak::adapters::{SyntaxHighlightMeta, SyntaxHighlighterAdapter};
use std::borrow::Cow;
use std::collections::BTreeMap;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use crate::cloze::{CLOSE, HINT, OPEN};

/// The colours code can take. The card editor uses the same set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenClass {
    Comment,
    Keyword,
    String,
    Number,
    Function,
    Type,
    Variable,
    Property,
    Tag,
    Punctuation,
}

impl TokenClass {
    pub(crate) fn css_class(self) -> &'static str {
        match self {
            Self::Comment => "tok-comment",
            Self::Keyword => "tok-keyword",
            Self::String => "tok-string",
            Self::Number => "tok-number",
            Self::Function => "tok-function",
            Self::Type => "tok-type",
            Self::Variable => "tok-variable",
            Self::Property => "tok-property",
            Self::Tag => "tok-tag",
            Self::Punctuation => "tok-punctuation",
        }
    }

    pub(crate) const ALL: [Self; 10] = [
        Self::Comment,
        Self::Keyword,
        Self::String,
        Self::Number,
        Self::Function,
        Self::Type,
        Self::Variable,
        Self::Property,
        Self::Tag,
        Self::Punctuation,
    ];
}

/// The languages Kata highlights: (name used in `language-<name>`, the
/// grammar's token in the syntax set).
pub(crate) const LANGUAGES: [(&str, &str); 23] = [
    ("bash", "sh"),
    ("c", "c"),
    ("cpp", "cpp"),
    ("csharp", "cs"),
    ("css", "css"),
    ("go", "go"),
    ("html", "html"),
    ("java", "java"),
    ("javascript", "js"),
    ("json", "json"),
    ("kotlin", "kt"),
    ("lua", "lua"),
    ("markdown", "md"),
    ("php", "php"),
    ("python", "py"),
    ("ruby", "rb"),
    ("rust", "rs"),
    ("sql", "sql"),
    ("swift", "swift"),
    ("toml", "toml"),
    ("tsx", "tsx"),
    ("typescript", "ts"),
    ("yaml", "yaml"),
];

/// Other names people write after the fence.
const ALIASES: [(&str, &str); 16] = [
    ("js", "javascript"),
    ("jsx", "javascript"),
    ("ts", "typescript"),
    ("py", "python"),
    ("rs", "rust"),
    ("sh", "bash"),
    ("shell", "bash"),
    ("zsh", "bash"),
    ("c++", "cpp"),
    ("cs", "csharp"),
    ("c#", "csharp"),
    ("yml", "yaml"),
    ("kt", "kotlin"),
    ("rb", "ruby"),
    ("md", "markdown"),
    ("golang", "go"),
];

/// The canonical language for what was written after the fence, if Kata
/// highlights it.
pub(crate) fn language(info: &str) -> Option<&'static str> {
    let word = info.split_whitespace().next()?.to_ascii_lowercase();
    let name = ALIASES.iter().find(|(alias, _)| *alias == word).map_or(word.as_str(), |(_, name)| name);
    LANGUAGES.iter().find(|(n, _)| *n == name).map(|(n, _)| *n)
}

/// The grammars, loaded once per process (about 15 ms) on first use.
fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

/// Scope prefixes in order of precedence, checked from the innermost scope out.
fn scope_classes() -> &'static [(Scope, TokenClass)] {
    static MAP: OnceLock<Vec<(Scope, TokenClass)>> = OnceLock::new();
    MAP.get_or_init(|| {
        use TokenClass as T;
        [
            ("comment", T::Comment),
            ("constant.character.escape", T::String),
            ("string", T::String),
            ("constant.numeric", T::Number),
            ("constant.language", T::Number),
            ("entity.name.function", T::Function),
            ("support.function", T::Function),
            ("variable.function", T::Function),
            ("entity.name.type", T::Type),
            ("entity.name.class", T::Type),
            ("entity.name.struct", T::Type),
            ("entity.name.enum", T::Type),
            ("entity.name.namespace", T::Type),
            ("support.type", T::Type),
            ("support.class", T::Type),
            ("storage.type.primitive", T::Type),
            ("entity.name.tag", T::Tag),
            ("entity.other.attribute-name", T::Property),
            ("variable.other.member", T::Property),
            ("variable.other.property", T::Property),
            ("support.variable.property", T::Property),
            ("keyword.operator", T::Punctuation),
            ("punctuation", T::Punctuation),
            ("keyword", T::Keyword),
            ("storage", T::Keyword),
            ("variable", T::Variable),
        ]
        .into_iter()
        .map(|(s, c)| (Scope::new(s).expect("a valid scope name"), c))
        .collect()
    })
}

/// Comments, strings and numbers colour everything inside them, including
/// their own markers (`//`, quotes, a decimal point), as editors do. Below
/// those, the innermost scope that maps to a class decides.
fn class_of(stack: &ScopeStack) -> Option<TokenClass> {
    let map = scope_classes();
    let class_of_scope =
        |scope: &Scope| map.iter().find(|(prefix, _)| prefix.is_prefix_of(*scope)).map(|(_, c)| *c);
    let classes = || stack.as_slice().iter().filter_map(class_of_scope);
    classes()
        .find(|c| matches!(c, TokenClass::Comment | TokenClass::String | TokenClass::Number))
        .or_else(|| stack.as_slice().iter().rev().find_map(class_of_scope))
}

/// Token ranges (bytes into `code`) for a highlighted language, in order and
/// not overlapping. `None` if Kata doesn't highlight `language`.
pub(crate) fn highlight(language: &str, code: &str) -> Option<Vec<(Range<usize>, TokenClass)>> {
    let token = LANGUAGES.iter().find(|(n, _)| *n == language)?.1;
    let set = syntaxes();
    let syntax: &SyntaxReference = set.find_syntax_by_token(token)?;
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut out: Vec<(Range<usize>, TokenClass)> = Vec::new();
    let mut offset = 0;
    for line in code.split_inclusive('\n') {
        // A grammar that fails on odd input leaves the rest of the block plain.
        let Ok(ops) = state.parse_line(line, set) else { break };
        let mut at = 0;
        for (op_at, op) in
            ops.iter().chain(std::iter::once(&(line.len(), syntect::parsing::ScopeStackOp::Noop)))
        {
            if *op_at > at {
                if let Some(class) = class_of(&stack) {
                    let range = offset + at..offset + op_at;
                    match out.last_mut() {
                        Some((last, c)) if *c == class && last.end == range.start => last.end = range.end,
                        _ => out.push((range, class)),
                    }
                }
                at = *op_at;
            }
            if stack.apply(op).is_err() {
                break;
            }
        }
        offset += line.len();
    }
    Some(out)
}

/// comrak's hook for fenced code: writes the `<pre>` and `<code>` tags and
/// the highlighted, escaped code, keeping cloze sentinels where they were.
pub(crate) struct Highlighter;

impl SyntaxHighlighterAdapter for Highlighter {
    fn write_highlighted(&self, output: &mut dyn fmt::Write, meta: &SyntaxHighlightMeta<'_>) -> fmt::Result {
        let (code, sentinels) = lift_sentinels(meta.code);
        let tokens = language(meta.lang).and_then(|l| highlight(l, &code)).unwrap_or_default();
        write_tokens(output, &code, &tokens, &sentinels)
    }

    fn write_pre_tag(
        &self,
        output: &mut dyn fmt::Write,
        _meta: &SyntaxHighlightMeta<'_>,
        _attributes: BTreeMap<&str, Cow<'_, str>>,
    ) -> fmt::Result {
        output.write_str("<pre>")
    }

    fn write_code_tag(
        &self,
        output: &mut dyn fmt::Write,
        meta: &SyntaxHighlightMeta<'_>,
        _attributes: BTreeMap<&str, Cow<'_, str>>,
    ) -> fmt::Result {
        match language(meta.lang) {
            Some(name) => write!(output, r#"<code class="language-{name}">"#),
            None => output.write_str("<code>"),
        }
    }
}

/// Takes the cloze sentinels out of the code so the grammar sees clean code.
/// A hint separator is `::` again (inside code it is part of the answer).
/// Returns the clean code and each removed sentinel with its byte offset.
fn lift_sentinels(code: &str) -> (String, Vec<(usize, String)>) {
    if !code.contains([OPEN, HINT, CLOSE]) {
        return (code.to_owned(), Vec::new());
    }
    let mut clean = String::with_capacity(code.len());
    let mut sentinels: Vec<(usize, String)> = Vec::new();
    let mut chars = code.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        match c {
            OPEN => {
                // OPEN, the number, OPEN: lifted as one unit.
                let mut unit = String::from(OPEN);
                for (_, d) in chars.by_ref() {
                    unit.push(d);
                    if d == OPEN {
                        break;
                    }
                }
                sentinels.push((clean.len(), unit));
            }
            CLOSE => sentinels.push((clean.len(), CLOSE.to_string())),
            HINT => clean.push_str("::"),
            other => clean.push(other),
        }
    }
    (clean, sentinels)
}

/// Writes escaped code with token spans, putting each sentinel back at its
/// offset. A sentinel inside a token splits the token's span around it.
fn write_tokens(
    out: &mut dyn fmt::Write,
    code: &str,
    tokens: &[(Range<usize>, TokenClass)],
    sentinels: &[(usize, String)],
) -> fmt::Result {
    // Cut points: token edges and sentinel offsets.
    let mut cuts: Vec<usize> = tokens.iter().flat_map(|(r, _)| [r.start, r.end]).collect();
    cuts.extend(sentinels.iter().map(|(at, _)| *at));
    cuts.push(0);
    cuts.push(code.len());
    cuts.sort_unstable();
    cuts.dedup();
    let mut token = tokens.iter().peekable();
    let mut sentinel = sentinels.iter().peekable();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        while let Some((at, s)) = sentinel.next_if(|(at, _)| *at <= start) {
            debug_assert_eq!(*at, start);
            out.write_str(s)?;
        }
        while token.next_if(|(r, _)| r.end <= start).is_some() {}
        let class = token.peek().filter(|(r, _)| r.start <= start).map(|(_, c)| *c);
        match class {
            Some(c) => {
                write!(out, r#"<span class="{}">"#, c.css_class())?;
                escape(out, &code[start..end])?;
                out.write_str("</span>")?;
            }
            None => escape(out, &code[start..end])?,
        }
    }
    for (_, s) in sentinel {
        out.write_str(s)?;
    }
    Ok(())
}

fn escape(out: &mut dyn fmt::Write, text: &str) -> fmt::Result {
    let mut last = 0;
    for (i, c) in text.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            _ => continue,
        };
        out.write_str(&text[last..i])?;
        out.write_str(rep)?;
        last = i + 1;
    }
    out.write_str(&text[last..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_ordered_and_do_not_overlap() {
        let code = "fn main() { let x = \"s\"; } // c\n";
        let tokens = highlight("rust", code).unwrap();
        for pair in tokens.windows(2) {
            assert!(pair[0].0.end <= pair[1].0.start, "{tokens:?}");
        }
        assert!(tokens.iter().all(|(r, _)| r.end <= code.len()));
    }

    #[test]
    fn unknown_language_has_no_tokens() {
        assert_eq!(highlight("klingon", "x"), None);
        assert_eq!(language("klingon"), None);
    }

    #[test]
    fn sentinels_are_lifted_and_restored() {
        let code = format!("fn {OPEN}1{OPEN}a{HINT}b{CLOSE}()");
        let (clean, sentinels) = lift_sentinels(&code);
        assert_eq!(clean, "fn a::b()");
        assert_eq!(sentinels, [(3, format!("{OPEN}1{OPEN}")), (7, CLOSE.to_string())]);
    }
}
