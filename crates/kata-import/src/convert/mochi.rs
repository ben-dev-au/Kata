// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mochi writes Markdown already, so only its own syntax changes: hidden
//! text becomes clozes, attachments are linked by name, and links to other
//! Mochi cards keep their words. Each step is one pass over the text, so a
//! field takes time in step with its length.

use std::fmt::Write as _;

use super::escape::{decode_uri_component, encode_uri};
use super::{Changes, ConvertOptions};

/// A Mochi field's Markdown in Kata's, with what changed on the way.
#[must_use]
pub fn to_markdown(markdown: &str, options: &ConvertOptions) -> (String, Changes) {
    let mut changes = Changes::default();
    let text = clozes(markdown);
    let text = attachments(&text, options, &mut changes);
    let text = card_links(&text, &mut changes);
    changes.count_code(&text);
    count_maths(&text, &mut changes);
    (trim_blank_lines(&text).to_string(), changes)
}

/// `text` without blank lines at either end; the first line keeps its
/// indent, which may make it code.
pub(super) fn trim_blank_lines(text: &str) -> &str {
    let first = text.len() - text.trim_start().len();
    let start = text[..first].rfind('\n').map_or(0, |i| i + 1);
    text[start..].trim_end()
}

/// `{{1::x}}` hides with group 1; `{{x}}` hides with the others like it, in
/// the first group no numbered one uses. Already-Kata `{{c1::x}}` stays.
fn clozes(text: &str) -> String {
    let spans = hidden(text);
    let plain = plain_group(&spans);
    let mut out = String::with_capacity(text.len() + spans.len() * 4);
    let mut at = 0;
    for span in spans {
        out.push_str(&text[at..span.start]);
        let group = span.group.unwrap_or(plain);
        let _ = write!(out, "{{{{c{group}::{}}}}}", &text[span.inner.clone()]);
        at = span.end;
    }
    out.push_str(&text[at..]);
    out
}

/// The cloze groups `to_markdown` writes for `text`'s hidden text, lowest
/// first, each once: one card each.
#[must_use]
pub fn groups(text: &str) -> Vec<u32> {
    let spans = hidden(text);
    let plain = plain_group(&spans);
    let groups: std::collections::BTreeSet<u32> = spans.iter().map(|s| s.group.unwrap_or(plain)).collect();
    groups.into_iter().collect()
}

/// The group for text hidden without a number: the one after the highest
/// numbered group.
fn plain_group(spans: &[Hidden]) -> u32 {
    spans.iter().filter_map(|s| s.group).max().map_or(1, |g| g.saturating_add(1))
}

struct Hidden {
    start: usize,
    end: usize,
    /// Mochi's own group number, when it gave one.
    group: Option<u32>,
    inner: std::ops::Range<usize>,
}

/// Each `{{..}}` to change, left to right, none overlapping.
fn hidden(text: &str) -> Vec<Hidden> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find("{{").map(|i| from + i) {
        let Some(close) = text[open + 2..].find("}}").map(|i| open + 2 + i) else { break };
        let body = &text[open + 2..close];
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let kata = body.starts_with('c') && body[1..].bytes().take_while(u8::is_ascii_digit).count() > 0 && {
            let n = 1 + body[1..].bytes().take_while(u8::is_ascii_digit).count();
            body[n..].starts_with("::")
        };
        if !kata && !body.is_empty() {
            let (group, inner) = if digits > 0 && body[digits..].starts_with("::") {
                (body[..digits].parse().ok(), open + 2 + digits + 2..close)
            } else {
                (None, open + 2..close)
            };
            spans.push(Hidden { start: open, end: close + 2, group, inner });
        }
        from = close + 2;
    }
    spans
}

const SOUNDS: [&str; 4] = [".mp3", ".ogg", ".wav", ".m4a"];

/// `![alt](name)` and the older `![alt](@media/name)`: the file's images
/// are linked for the import to store, a missing one is listed, a sound
/// is left out (Kata doesn't play sounds), and a web address stays.
fn attachments(text: &str, options: &ConvertOptions, changes: &mut Changes) -> String {
    pictures(text, text, options, changes)
}

/// As [`attachments`], finding the images in `seen`: `text` with what isn't
/// to be read, its code and maths, blotted out byte for byte.
pub(super) fn pictures(text: &str, seen: &str, options: &ConvertOptions, changes: &mut Changes) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut from = 0;
    let mut close = Next::new(|c| c == ']');
    let mut stop = Next::new(|c| c == ')' || c.is_whitespace());
    let mut angle = Next::new(|c| c == '>' || c == '\n');
    let mut quote = Next::new(|c| c == '"');
    let mut apostrophe = Next::new(|c| c == '\'');
    // Where a run of spaces ends, before a title and after it.
    let mut before = Next::new(not_space as fn(char) -> bool);
    let mut after = Next::new(not_space as fn(char) -> bool);
    while let Some(bang) = seen[from..].find("![").map(|i| from + i) {
        // Every `![` before the next `]` ends its words there.
        let Some(alt_end) = close.after(seen, bang + 2) else { break };
        let alt = &text[bang + 2..alt_end];
        let target_start = alt_end + 2;
        let opens = seen[alt_end + 1..].starts_with('(');
        // A name in angle brackets may hold spaces; one without may hold
        // round brackets in pairs, which the file's own names settle.
        let bracketed = opens && seen[target_start..].starts_with('<');
        let target_end = if bracketed {
            angle.after(seen, target_start).map(|end| end + 1)
        } else if opens {
            stop.after(seen, target_start).map(|end| paired(text, target_start, end, options))
        } else {
            None
        };
        let Some(target_end) = target_end.filter(|&e| e > target_start) else {
            from = alt_end + 1;
            continue;
        };
        // Then `)`, or a title in quotes and then `)`.
        let title = if seen[target_end..].starts_with(')') {
            Some((target_end, target_end))
        } else {
            title_after(
                seen,
                target_end,
                &mut Quotes {
                    quote: &mut quote,
                    apostrophe: &mut apostrophe,
                    before: &mut before,
                    after: &mut after,
                },
            )
        };
        let Some((title_start, close)) = title else {
            from = alt_end + 1;
            continue;
        };
        out.push_str(&text[at..bang]);
        let target = &text[target_start..target_end];
        let target = target.strip_prefix('<').and_then(|t| t.strip_suffix('>')).unwrap_or(target);
        let target = target.strip_prefix("@media/").unwrap_or(target);
        let name = decode_uri_component(target).unwrap_or_else(|| target.to_string());
        let lower = name.to_ascii_lowercase();
        if SOUNDS.iter().any(|s| lower.ends_with(s)) {
            changes.sounds += 1;
        } else {
            changes.images += 1;
            if !(name.starts_with("http:") || name.starts_with("https:")) {
                if options.media.contains(&name) {
                    changes.linked.push(name.clone());
                } else {
                    changes.missing.push(name.clone());
                }
            }
            let title = &text[title_start..close];
            let _ = write!(out, "![{alt}]({}{title})", encode_uri(&name));
        }
        at = close + 1;
        from = at;
    }
    out.push_str(&text[at..]);
    out
}

/// Where a picture's name that seems to end at `end` does end: past the
/// round brackets it holds, when that names one of the file's pictures.
fn paired(text: &str, start: usize, end: usize, options: &ConvertOptions) -> usize {
    if !text[start..end].contains('(') {
        return end;
    }
    let mut depth = 0_usize;
    for (i, c) in text[start..].char_indices().take_while(|&(i, _)| i <= LONGEST_NAME) {
        match c {
            '(' => depth += 1,
            ')' | ' ' | '\t' if depth == 0 => {
                let name = &text[start..start + i];
                let name = decode_uri_component(name).unwrap_or_else(|| name.to_string());
                return if options.media.contains(&name) { start + i } else { end };
            }
            ')' => depth -= 1,
            '\n' => break,
            _ => {}
        }
    }
    end
}

/// The longest name a file may have, once its odd characters are encoded.
pub(super) const LONGEST_NAME: usize = 765;

fn not_space(c: char) -> bool {
    c != ' ' && c != '\t'
}

/// The searches a title needs, each remembered across images so the text
/// is searched once in all.
struct Quotes<'a, Q, A, S> {
    quote: &'a mut Next<Q>,
    apostrophe: &'a mut Next<A>,
    before: &'a mut Next<S>,
    after: &'a mut Next<S>,
}

/// After an image's address, white space then a title in quotes then `)`:
/// where the title's space starts and where its `)` is.
fn title_after<Q: Fn(char) -> bool, A: Fn(char) -> bool, S: Fn(char) -> bool>(
    text: &str,
    at: usize,
    find: &mut Quotes<'_, Q, A, S>,
) -> Option<(usize, usize)> {
    let open = find.before.after(text, at)?;
    let shut = match text[open..].chars().next()? {
        '"' => find.quote.after(text, open + 1)?,
        '\'' => find.apostrophe.after(text, open + 1)?,
        _ => return None,
    };
    let close = find.after.after(text, shut + 1)?;
    (open > at && text[close..].starts_with(')')).then_some((at, close))
}

/// Where the next character matching a test is, remembered: asked from
/// places that only move forward, the text is searched once in all.
struct Next<F> {
    test: F,
    /// The last search: where it started and what it found.
    last: Option<(usize, Option<usize>)>,
}

impl<F: Fn(char) -> bool> Next<F> {
    fn new(test: F) -> Self {
        Next { test, last: None }
    }

    fn after(&mut self, text: &str, from: usize) -> Option<usize> {
        if let Some((start, found)) = self.last
            && start <= from
            && found.is_none_or(|f| f >= from)
        {
            return found;
        }
        let found = text[from..].find(|c| (self.test)(c)).map(|i| from + i);
        self.last = Some((from, found));
        found
    }
}

/// `[[Card]]` and `[[words|card-id]]`: links to other Mochi cards have
/// nowhere to point here, so their words stay.
fn card_links(text: &str, changes: &mut Changes) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(open) = text[at..].find("[[").map(|i| at + i) {
        let Some(close) = text[open + 2..].find("]]").map(|i| open + 2 + i) else { break };
        let body = &text[open + 2..close];
        out.push_str(&text[at..open]);
        if body.is_empty() || body.contains('\n') {
            out.push_str(&text[open..close + 2]);
        } else {
            changes.links += 1;
            out.push_str(body.split_once('|').map_or(body, |(words, _)| words));
        }
        at = close + 2;
    }
    out.push_str(&text[at..]);
    out
}

/// Maths, for the plan's count; Markdown already holds it as Kata writes it.
fn count_maths(text: &str, changes: &mut Changes) {
    // `$$...$$` may run over lines; `$...$` sits on one.
    let display = text.find("$$").is_some_and(|i| {
        let rest = &text[i + 2..];
        rest.find("$$").is_some_and(|j| !rest[..j].trim().is_empty())
    });
    let maths = display
        || text.lines().any(|line| {
            let mut parts = line.split('$');
            parts.next();
            parts.next().is_some_and(|inner| !inner.is_empty()) && parts.next().is_some()
        });
    if maths {
        changes.maths += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn convert(markdown: &str) -> (String, Changes) {
        let media: BTreeSet<String> = ["cell.png".to_string()].into();
        to_markdown(markdown, &ConvertOptions { media: &media, code_field: false, language_hint: None })
    }

    #[test]
    fn hidden_text_becomes_clozes_in_mochis_groups() {
        assert_eq!(convert("{{1::a}} and {{2::b}} then {{c}}").0, "{{c1::a}} and {{c2::b}} then {{c3::c}}");
        assert_eq!(convert("{{a}} {{b}}").0, "{{c1::a}} {{c1::b}}");
        assert_eq!(convert("{{c2::kept}}").0, "{{c2::kept}}");
        assert_eq!(convert("an {{ unclosed").0, "an {{ unclosed");
        assert_eq!(convert("{{}}").0, "{{}}");
    }

    #[test]
    fn attachments_are_linked_listed_or_left_out() {
        let (md, changes) =
            convert("![Cell](cell.png) ![](@media/cell.png) ![x](gone%20away.png) ![s](hola.mp3)");
        assert_eq!(md, "![Cell](cell.png) ![](cell.png) ![x](gone%20away.png)");
        assert_eq!(changes.linked, ["cell.png", "cell.png"]);
        assert_eq!(changes.missing, ["gone away.png"]);
        assert_eq!((changes.images, changes.sounds), (3, 1));
        assert_eq!(convert("![web](https://example.com/a.png)").1.missing, Vec::<String>::new());
        assert_eq!(convert("not ![an image] here").0, "not ![an image] here");
    }

    #[test]
    fn an_image_with_a_title_is_linked_with_it() {
        let (md, changes) = convert(r#"![Cell](cell.png "A cell") and ![x](gone.png 'gone')"#);
        assert_eq!(md, r#"![Cell](cell.png "A cell") and ![x](gone.png 'gone')"#);
        assert_eq!(
            (changes.linked, changes.missing),
            (vec!["cell.png".to_string()], vec!["gone.png".to_string()])
        );
        // Many unclosed titles still read in one pass.
        let text = "![a](b.png \"".repeat(20_000);
        let started = std::time::Instant::now();
        let _ = convert(&text);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn many_image_openers_before_one_run_of_spaces_convert_quickly() {
        let text = format!("{}{}x", "![a](b".repeat(30_000), " ".repeat(180_000));
        let started = std::time::Instant::now();
        let _ = convert(&text);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn display_maths_is_counted() {
        assert_eq!(convert("$$x^2$$").1.maths, 1);
        assert_eq!(convert("$$\nx^2\n$$").1.maths, 1);
        assert_eq!(convert("no maths here").1.maths, 0);
    }

    #[test]
    fn indented_code_keeps_its_first_line() {
        assert_eq!(convert("\n\n    let x = 1;\n    let y = 2;\n").0, "    let x = 1;\n    let y = 2;");
    }

    #[test]
    fn links_to_mochi_cards_keep_their_words() {
        // Mochi writes the shown words first: `[[Title|card-id]]`.
        let (md, changes) = convert("See [[Channels]] and [[how they run|abc12345]].");
        assert_eq!(md, "See Channels and how they run.");
        assert_eq!(changes.links, 2);
    }

    #[test]
    fn markdown_stays_markdown() {
        let (md, changes) = convert("# Defer\n\n```go\nfor i := range 3 {\n}\n```\n\nCost $x^2$.");
        assert_eq!(md, "# Defer\n\n```go\nfor i := range 3 {\n}\n```\n\nCost $x^2$.");
        assert_eq!((changes.code_blocks, changes.code_stated, changes.maths), (1, 1, 1));
    }

    #[test]
    fn a_long_field_takes_time_in_step_with_its_length() {
        // Unclosed openings never send a pass back over the text.
        let text = "{{".repeat(50_000)
            + &"![".repeat(50_000)
            + "]"
            + &"![a](".repeat(50_000)
            + ")"
            + &"[[".repeat(50_000);
        let started = std::time::Instant::now();
        let _ = convert(&text);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }
}
