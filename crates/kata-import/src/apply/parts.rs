// SPDX-License-Identifier: AGPL-3.0-or-later
//! A picture's card here and what a file holds of the same picture, made
//! one. Its parts were notes of their own, which may be in several files, so
//! a file says nothing of the parts it lacks: the card keeps them.

use std::collections::{HashMap, HashSet};

use kata_core::event::MAX_FIELD_BYTES;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::CardDetail;
use kata_render::Picture;

use super::pictures::{holds_apart, is_stored};
use super::{fields_mut, relink};
use crate::convert::occlusion::{lacks, with_questions};
use crate::plan::Joins;

/// Whether a picture card's picture is one the library keeps.
pub(super) fn has_picture(card: &NewCard) -> bool {
    Picture::read(&card.front).image.is_some_and(|image| is_stored(image.src))
}

/// Gives `new`, as read from the file, the front and back of the card `here`
/// becomes, and says whose words it has: they are joined once its pictures
/// are told ([`join_words`]).
pub(super) fn join(new: &mut NewCard, here: &CardDetail, joins: Joins) -> Words {
    if joins == Joins::Not || here.kind != CardKind::Picture || new.kind != CardKind::Picture {
        return Words::Given;
    }
    // A file without the picture leaves its card the one it shows, wherever
    // else the card names it too.
    let (given, held) = (Picture::read(&new.front).image, Picture::read(&here.front).image);
    if let (Some(given), Some(held)) = (given, held)
        && !is_stored(given.src)
        && is_stored(held.src)
    {
        let links = HashMap::from([(given.src.to_owned(), held.src.to_owned())]);
        let front = new.front.replacen(given.line, held.line, 1);
        for field in fields_mut(new) {
            relink(field, &links, &HashSet::new());
        }
        new.front = front;
    }
    if joins == Joins::Questions {
        new.front = with_questions(&here.front, &new.front);
        new.back.clone_from(&here.back);
        return Words::Both;
    }
    let (given, held) = (Picture::read(&new.front), Picture::read(&here.front));
    // Nor does a file say anything of the words and tags of parts it lacks.
    let words = if lacks(&given, &held) { Words::Both } else { Words::Given };
    new.front = with_questions(&new.front, &here.front);
    words
}

/// Whose words and tags a joined card has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Words {
    /// The file's.
    Given,
    /// Those here, and what the file says that they don't.
    Both,
}

/// Joins the words told with the answer, and the tags.
pub(super) fn join_words(new: &mut NewCard, here: &CardDetail, words: Words) {
    if words == Words::Given {
        return;
    }
    // Words kept apart can't be read here, so long ones may be among them.
    let is_long = holds_apart(&here.extra) && here.extra.len() + new.extra.len() + 2 > MAX_FIELD_BYTES;
    new.extra = if is_long { here.extra.clone() } else { both(&here.extra, &new.extra) };
    let more: Vec<String> = new.tags.drain(..).filter(|tag| !here.tags.contains(tag)).collect();
    new.tags = here.tags.iter().cloned().chain(more).collect();
}

/// The words here, then each paragraph of `given` they lack any of. What is
/// here is told by its blank lines alone, whatever is around it, so words
/// once joined are never joined again.
fn both(here: &str, given: &str) -> String {
    let (here, given) = (here.trim(), given.trim());
    let had: HashSet<&str> = blocks(here).collect();
    let more = paragraphs(given).into_iter().filter(|p| blocks(p).any(|b| !had.contains(b)));
    Some(here).filter(|here| !here.is_empty()).into_iter().chain(more).collect::<Vec<_>>().join("\n\n")
}

/// What stands between the blank lines of `text`.
fn blocks(text: &str) -> impl Iterator<Item = &str> {
    let mut at = 0;
    let ends = text.split_inclusive('\n').filter_map(move |line| {
        at += line.len();
        line.trim().is_empty().then_some(at)
    });
    let mut start = 0;
    ends.chain([text.len()])
        .map(move |end| text[std::mem::replace(&mut start, end)..end].trim())
        .filter(|block| !block.is_empty())
}

/// The paragraphs of `text`. A blank line inside code or maths parts nothing.
fn paragraphs(text: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let (mut start, mut at) = (0, 0);
    let mut fence: Option<&str> = None;
    let mut is_maths = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        if let Some(open) = fence {
            // Closed by as many of its marks or more, and nothing else.
            if bare.starts_with(open) && bare.trim_start_matches(&open[..1]).is_empty() {
                fence = None;
            }
        } else if is_maths {
            is_maths = !is_half(bare);
        } else if let Some(mark) = fence_mark(bare) {
            fence = Some(&bare[..bare.len() - bare.trim_start_matches(mark).len()]);
        } else if bare.is_empty() {
            all.push(&text[start..at]);
            start = at + line.len();
        } else {
            // Displayed maths starts its line and is closed on a later one:
            // any other `$$` is only that.
            let rest = &text[at + line.len()..];
            is_maths = bare.starts_with("$$") && is_half(bare) && rest.lines().any(is_half);
        }
        at += line.len();
    }
    all.push(&text[start..]);
    all.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// Whether `line` opens or closes maths that goes over lines.
fn is_half(line: &str) -> bool {
    line.matches("$$").count() % 2 == 1
}

/// The mark of the code fence `line` opens: one of backticks has none after.
fn fence_mark(line: &str) -> Option<&'static str> {
    let mark = ["`", "~"].into_iter().find(|mark| line.starts_with(&mark.repeat(3)))?;
    (mark == "~" || !line.trim_start_matches('`').contains('`')).then_some(mark)
}

#[cfg(test)]
mod tests {
    use super::{both, paragraphs};

    #[test]
    fn a_blank_line_parts_words_but_not_code_or_maths() {
        let cases: [(&str, &[&str]); 7] = [
            ("a\n\nb", &["a", "b"]),
            ("```\na\n\nb\n```\n\nc", &["```\na\n\nb\n```", "c"]),
            ("```a``b``` c\n\nd", &["```a``b``` c", "d"]),
            ("$$a\n\nb$$.\n\nc", &["$$a\n\nb$$.", "c"]),
            ("$$a\nb$$ and $$c$$\n\nd", &["$$a\nb$$ and $$c$$", "d"]),
            ("costs $$ a lot\n\nc", &["costs $$ a lot", "c"]),
            // Never closed, it is no maths.
            ("$$ a lot\n\nb\n\nc", &["$$ a lot", "b", "c"]),
        ];
        for (text, parts) in cases {
            assert_eq!(paragraphs(text), parts, "{text:?}");
        }
    }

    #[test]
    fn words_joined_once_are_never_joined_again() {
        let pieces = ["a", "", "$$", "$$x$$ where $a$$b$", "```", "``` b", "~~~", " \u{2028}", "\t"];
        // Every text of up to three such lines, beside every other.
        let line = |n: usize| pieces[n % pieces.len()];
        let texts: Vec<String> =
            (0..729).map(|n| format!("{}\n{}\n{}", line(n / 81), line(n / 9), line(n))).collect();
        for here in texts.iter().step_by(7) {
            for given in &texts {
                let once = both(here, given);
                assert_eq!(both(&once, given), once, "{here:?} and {given:?}");
                assert_eq!(both(&once, here), once, "{here:?} and {given:?}");
            }
        }
    }
}
