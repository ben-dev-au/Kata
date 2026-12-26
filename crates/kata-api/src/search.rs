// SPDX-License-Identifier: AGPL-3.0-or-later
//! Kata's search, as AnkiConnect tools write it: words and quoted phrases,
//! `deck:` (`*` and `::`, decks inside included), `front:`, `back:`,
//! `text:` and `"back extra:"` (the whole field, `*` for any run), `tag:`,
//! `nid:1,2`, `is:new`, `is:due` and `is:suspended`, each turned round by
//! a `-` before it. An empty search finds every card. Anything else is
//! refused by name, never guessed at.

use kata_core::store::{CardMatch, MAX_SEARCH_CHARS, MatchField, lower_text};

use crate::request::ApiError;
use crate::tree::Tree;

/// One condition, before deck names are looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Term {
    Text(String),
    Field(MatchField, String),
    Deck(String),
    Tag(String),
    Ids(Vec<i64>),
    New,
    Due,
    Suspended,
}

/// A search read: every term must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Query(Vec<(bool, Term)>);

/// A piece of the search as typed: whether a `-` turned it round, its
/// text with quotes and escapes taken off, whether it was quoted whole,
/// where its first `:` not escaped is, and whether a quote or escape in it
/// was left unfinished.
struct Token {
    not: bool,
    text: String,
    quoted: bool,
    colon: Option<usize>,
    unfinished: bool,
}

/// The plain words and phrases of `query`, as the search itself reads
/// them: field terms, terms left out with `-`, `and` and `*` go, and
/// quotes with them. Empty for a search it refuses.
pub(crate) fn plain_words(query: &str) -> Vec<String> {
    let Ok(Query(terms)) = parse(query) else { return Vec::new() };
    terms
        .into_iter()
        .filter_map(|(not, term)| match term {
            Term::Text(words) if !not => Some(words),
            _ => None,
        })
        .collect()
}

fn refused(what: &str) -> ApiError {
    ApiError::BadInput(format!("Kata's search doesn't understand `{}`.", crate::ops::shown(what)))
}

fn tokens(query: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = query.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut token =
            Token { not: false, text: String::new(), quoted: false, colon: None, unfinished: false };
        if c == '-' {
            chars.next();
            token.not = true;
        }
        token.quoted = chars.peek() == Some(&'"');
        let mut in_quotes = false;
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() && !in_quotes {
                break;
            }
            chars.next();
            match c {
                '"' => in_quotes = !in_quotes,
                '\\' => match chars.next() {
                    Some(escaped) => token.text.push(escaped),
                    None => token.unfinished = true,
                },
                ':' if token.colon.is_none() => {
                    token.colon = Some(token.text.len());
                    token.text.push(':');
                }
                c => token.text.push(c),
            }
        }
        token.unfinished |= in_quotes;
        out.push(token);
    }
    out
}

/// Reads `query`.
///
/// # Errors
/// `BadInput` for a search over 200 characters, or one using what Kata's
/// search doesn't have, named.
pub(crate) fn parse(query: &str) -> Result<Query, ApiError> {
    if query.chars().count() > MAX_SEARCH_CHARS {
        return Err(ApiError::BadInput(format!("A search is at most {MAX_SEARCH_CHARS} characters.")));
    }
    let mut terms = Vec::new();
    for token in tokens(query) {
        if token.unfinished {
            return Err(ApiError::BadInput(
                "A quote or `\\` in the search isn't finished: close the quote, or put something after the `\\`.".into(),
            ));
        }
        let typed = if token.not { format!("-{}", token.text) } else { token.text.clone() };
        if !token.quoted {
            if token.text.starts_with('(')
                || token.text.ends_with(')')
                || token.text.eq_ignore_ascii_case("or")
            {
                return Err(refused(&typed));
            }
            if token.text.eq_ignore_ascii_case("and") {
                continue;
            }
        }
        let term = if let Some(at) = token.colon {
            let (name, value) = (&token.text[..at], &token.text[at + 1..]);
            named(&name.to_lowercase(), value).ok_or_else(|| refused(&typed))?
        } else {
            let words = token.text.replace('*', "");
            if words.is_empty() {
                // `*` matches every card, so `-*` leaves out every card.
                if token.not && token.text.contains('*') {
                    return Err(ApiError::BadInput(format!(
                        "`{}` leaves out every card, so it finds none; leave it out.",
                        crate::ops::shown(&typed)
                    )));
                }
                continue;
            }
            Term::Text(words)
        };
        terms.push((token.not, term));
    }
    Ok(Query(terms))
}

fn named(name: &str, value: &str) -> Option<Term> {
    Some(match name {
        "deck" => Term::Deck(value.to_owned()),
        "front" | "text" => Term::Field(MatchField::Front, value.to_owned()),
        "back" => Term::Field(MatchField::Back, value.to_owned()),
        "back extra" => Term::Field(MatchField::Extra, value.to_owned()),
        "tag" => Term::Tag(value.to_owned()),
        "nid" => Term::Ids(value.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?),
        "is" => match value.to_lowercase().as_str() {
            "new" => Term::New,
            "due" => Term::Due,
            "suspended" => Term::Suspended,
            _ => return None,
        },
        _ => return None,
    })
}

impl Query {
    /// The condition for the core, deck names looked up in `tree`.
    pub(crate) fn to_match(&self, tree: &Tree) -> CardMatch {
        CardMatch::All(
            self.0
                .iter()
                .map(|(not, term)| {
                    let condition = match term {
                        Term::Text(text) => CardMatch::Text(text.clone()),
                        Term::Field(field, pattern) => CardMatch::Field(*field, pattern.clone()),
                        Term::Deck(pattern) => CardMatch::Decks(
                            tree.paths().filter(|(_, path)| glob(pattern, path)).map(|(id, _)| id).collect(),
                        ),
                        Term::Tag(pattern) => CardMatch::Tag(pattern.clone()),
                        Term::Ids(ids) => CardMatch::ApiIds(ids.clone()),
                        Term::New => CardMatch::New,
                        Term::Due => CardMatch::Due,
                        Term::Suspended => CardMatch::Suspended,
                    };
                    if *not { CardMatch::Not(Box::new(condition)) } else { condition }
                })
                .collect(),
        )
    }
}

/// Whether `text` is `pattern`, case ignored, `*` standing for any run.
fn glob(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = lower_text(pattern.trim()).chars().collect();
    let text: Vec<char> = lower_text(text).chars().collect();
    // The usual two-pointer match, going back to the last `*` on a miss.
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_match_whole_paths() {
        assert!(glob("japanese", "Japanese"));
        assert!(glob("lang::*", "Lang::Verbs"));
        assert!(!glob("lang", "Lang::Verbs"));
        assert!(glob("*verbs", "Lang::Verbs"));
        assert!(glob("*", ""));
        assert!(!glob("a*c", "abd"));
        // Greek's final sigma is a sigma, wherever the `*` leaves it.
        assert!(glob("ΝΟΣ*", "ΝΟΣΟΣ"));
        assert!(glob("ος::*", "ΟΣ::Α"));
    }

    #[test]
    fn plain_words_are_the_words_the_search_reads() {
        assert_eq!(
            plain_words(r#""Front:look up" -cat a\:b "x y" "deck:z" word cat* and dog * "and""#),
            ["a:b", "x y", "word", "cat", "dog", "and"]
        );
        assert_eq!(plain_words(""), Vec::<String>::new());
    }

    #[test]
    fn quoted_terms_keep_their_spaces() {
        let Query(terms) = parse(r#"-"back extra:a b" front:"x y" "two words""#).unwrap();
        assert_eq!(
            terms,
            [
                (true, Term::Field(MatchField::Extra, "a b".into())),
                (false, Term::Field(MatchField::Front, "x y".into())),
                (false, Term::Text("two words".into())),
            ]
        );
    }
}
