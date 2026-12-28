// SPDX-License-Identifier: AGPL-3.0-or-later
//! A picture's card here and what a file holds of the same picture, made
//! one. Its parts were notes of their own, which may be in several files, so
//! a file says nothing of the parts it lacks: the card keeps them.

use std::collections::{HashMap, HashSet};

use kata_core::event::MAX_FIELD_BYTES;
use kata_core::ids::CardId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{CardDetail, Library};
use kata_render::Picture;

use super::fit::opening;
use super::pictures::{holds_apart, is_stored};
use super::{KEPT_APART, LONGEST_NAME, fields_mut, relink};
use crate::convert::occlusion::{lacks, with_questions};
use crate::plan::Joins;

/// Whether the picture of a picture card with this front is one the library
/// keeps.
pub(super) fn has_picture(front: &str) -> bool {
    Picture::read(front).image.is_some_and(|image| is_stored(image.src))
}

/// Gives `new`, as read from the file, the front and back of the card `here`
/// becomes, and says whose words it has: they are joined once its pictures
/// are told ([`Here::join_words`]).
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
        new.front = new.front.replacen(given.line, held.line, 1);
        for field in fields_mut(new) {
            relink(field, &links, &HashSet::new());
        }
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

/// A card here that a file has more of.
pub(super) struct Here {
    pub card: CardDetail,
    /// Its words told with the answer, those kept in a text file among them;
    /// none when it keeps none so, or the file can't be read here.
    whole: Option<String>,
}

impl Here {
    pub fn read(lib: &Library, id: CardId, joins: Joins) -> kata_core::Result<Option<Here>> {
        let here = lib.card(id)?;
        Ok(here.map(|card| {
            let whole = if joins == Joins::Not { None } else { whole(lib, &card.extra) };
            Here { card, whole }
        }))
    }

    /// Whether `new` is without a picture that this card shows, or would be
    /// a picture card with none.
    pub fn loses_picture(&self, new: &NewCard) -> bool {
        let had_none = self.card.kind == CardKind::Picture && !has_picture(&self.card.front);
        new.kind == CardKind::Picture && !has_picture(&new.front) && !had_none
    }

    /// Joins the words told with the answer, and the tags. A picture here
    /// that Kata lacks is told by its name alone: it is the file's in `links`.
    pub fn join_words(&self, new: &mut NewCard, words: Words, links: &HashMap<String, String>) {
        if words == Words::Given {
            return;
        }
        let here = &self.card;
        let shown = put_right(&here.extra, links);
        let whole = self.whole.as_deref().map(|text| put_right(text, links));
        let more = unheld(whole.as_deref().unwrap_or(&shown), &new.extra);
        let extra = joined(&shown, &more);
        let is_long = extra.len() > MAX_FIELD_BYTES && holds_apart(&here.extra);
        new.extra = match &whole {
            // All of it goes to a text file again.
            Some(text) if is_long || whole != self.whole => joined(text, &more),
            // What is kept apart can't be read here, so these may be in it.
            None if is_long => shown,
            _ => extra,
        };
        let more: Vec<String> = new.tags.drain(..).filter(|tag| !here.tags.contains(tag)).collect();
        new.tags = here.tags.iter().cloned().chain(more).collect();
    }
}

/// `text` with the pictures it names by their names in `links`, and without
/// a paragraph that this makes the same as one there already.
fn put_right(text: &str, links: &HashMap<String, String>) -> String {
    let mut now = text.to_owned();
    relink(&mut now, links, &HashSet::new());
    if now == text {
        return now;
    }
    let (were, are) = (paragraphs(text), paragraphs(&now));
    let said: HashSet<&str> = were.iter().copied().collect();
    let (mut out, mut rest) = (String::with_capacity(now.len()), now.as_str());
    for (was, is) in were.iter().zip(&are) {
        // The first from here on is this one: only blank lines are before it.
        let Some((before, after)) = rest.split_once(is) else { continue };
        if was == is || !said.contains(is) {
            out.push_str(before);
            out.push_str(is);
        }
        rest = after;
    }
    out + rest
}

/// `extra` with the text it keeps in a file in place of its opening; none
/// when it keeps none, the file isn't here, or the opening was changed.
fn whole(lib: &Library, extra: &str) -> Option<String> {
    let (before, rest) = extra.split_once(KEPT_APART)?;
    let (link, after) = rest.split_once(')')?;
    let text = std::fs::read_to_string(lib.media_path(link.strip_prefix("media/")?)?).ok()?;
    (before.trim() == opening(&text).trim()).then(|| text + after)
}

/// A paragraph's words, and what each picture in it is.
struct Bare {
    words: String,
    pictures: Vec<String>,
}

impl Bare {
    fn of(paragraph: &str) -> Bare {
        let mut bare = Bare { words: String::with_capacity(paragraph.len()), pictures: Vec::new() };
        let (mut rest, mut label) = (paragraph, 0);
        while let Some(at) = rest.find(['(', '"']) {
            let (before, after) = rest.split_at(at + 1);
            bare.words.push_str(before);
            rest = after;
            let length = if let Some(text) = bare.words[label..].strip_suffix("](") {
                let is_typed = text.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1;
                if is_typed {
                    continue;
                }
                names_picture(text).then(|| address(rest))
            } else if bare.words.ends_with("src=\"") {
                rest.find('"')
            } else {
                continue;
            };
            label = bare.words.len();
            let (picture, after) = rest.split_at(length.unwrap_or(0));
            if !picture.is_empty() {
                bare.pictures.push(picture.to_owned());
                rest = after;
            }
        }
        bare.words.push_str(rest);
        bare
    }

    /// Whether this may be `here`, whose words are the same: each picture is
    /// the one there, or one the library lacks where it has some picture.
    fn may_be(&self, here: &Bare) -> bool {
        self.pictures.len() == here.pictures.len()
            && self.pictures.iter().zip(&here.pictures).all(|(given, held)| {
                given == held || (is_stored(held) && !is_stored(given) && !given.contains("://"))
            })
    }
}

/// The paragraphs of `given` that `here` lacks, but for those that may be one
/// it has, each of which stands for one.
fn unheld<'g>(here: &str, given: &'g str) -> Vec<&'g str> {
    let mut more = lacking(here, given);
    if !more.iter().any(|p| p.contains("](") || p.contains("src=\"")) {
        return more;
    }
    let given: HashSet<&str> = paragraphs(given).into_iter().collect();
    let mut held: HashMap<String, Vec<Bare>> = HashMap::new();
    for bare in paragraphs(here).into_iter().filter(|p| !given.contains(p)).map(Bare::of) {
        held.entry(bare.words.clone()).or_default().push(bare);
    }
    more.retain(|paragraph| {
        let bare = Bare::of(paragraph);
        let Some(alike) = held.get_mut(&bare.words) else { return true };
        let Some(at) = alike.iter().position(|here| bare.may_be(here)) else { return true };
        alike.remove(at);
        false
    });
    more
}

/// Whether the link whose words end `text` is a picture: the bracket they
/// opened with has a `!` before it.
fn names_picture(text: &str) -> bool {
    let bytes = text.as_bytes();
    let typed = |at: usize| bytes[..at].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1;
    let mut depth = 0_usize;
    for (at, byte) in bytes.iter().enumerate().rev() {
        match byte {
            b']' if !typed(at) => depth += 1,
            b'[' if !typed(at) && depth == 0 => return at > 0 && bytes[at - 1] == b'!' && !typed(at - 1),
            b'[' if !typed(at) => depth -= 1,
            _ => {}
        }
    }
    false
}

/// How long the address `text` starts with is: to the bracket that closes
/// it, as a name may hold pairs of its own, or, where none does, to the first
/// one.
fn address(text: &str) -> usize {
    let mut depth = 0_usize;
    for (at, c) in text.char_indices().take_while(|&(at, _)| at <= LONGEST_NAME) {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return at,
            ')' => depth -= 1,
            // Before a title, or after a name whose bracket has no pair.
            c if c.is_whitespace() => {
                return if depth == 0 && is_title(&text[at..]) { at } else { first(text) };
            }
            _ => {}
        }
    }
    first(text)
}

/// Whether `text` starts with words in quotes that end the address.
fn is_title(text: &str) -> bool {
    let Some(title) = text.trim_start().strip_prefix('"') else { return false };
    let mut is_typed = false;
    let end = title.find(|c| {
        let ends = c == '"' && !is_typed;
        is_typed = c == '\\' && !is_typed;
        ends
    });
    end.is_some_and(|end| title[end + 1..].starts_with(')'))
}

fn first(text: &str) -> usize {
    text.find(')').unwrap_or(text.len())
}

/// The words here, then each paragraph of `given` they lack.
#[cfg(test)]
fn both(here: &str, given: &str) -> String {
    joined(here, &lacking(here, given))
}

fn joined(here: &str, more: &[&str]) -> String {
    let here = Some(here.trim()).filter(|here| !here.is_empty());
    here.into_iter().chain(more.iter().copied()).collect::<Vec<_>>().join("\n\n")
}

/// The paragraphs of `given` that `here` lacks. What is here is told by its
/// blank lines alone, whatever is around it, so words once joined are never
/// joined again.
fn lacking<'g>(here: &str, given: &'g str) -> Vec<&'g str> {
    let (here, given) = (here.trim(), given.trim());
    let had: Vec<&str> = blocks(here).collect();
    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    for (at, block) in had.iter().enumerate() {
        places.entry(block.trim_start()).or_default().push(at);
    }
    // All of its blocks in a row: code put in another order is other code.
    let is_here = |paragraph: &&str| {
        let mut rest = blocks(paragraph);
        let first = rest.next().unwrap_or_default().trim_start();
        let rest: Vec<&str> = rest.collect();
        places.get(first).is_some_and(|places| places.iter().any(|&at| had[at + 1..].starts_with(&rest)))
    };
    paragraphs(given).into_iter().filter(|p| !is_here(p)).collect()
}

/// What stands between the blank lines of `text`, each with its indent.
fn blocks(text: &str) -> impl Iterator<Item = &str> {
    let mut at = 0;
    let ends = text.split_inclusive('\n').filter_map(move |line| {
        at += line.len();
        line.trim().is_empty().then_some(at)
    });
    let mut start = 0;
    ends.chain([text.len()])
        .map(move |end| text[std::mem::replace(&mut start, end)..end].trim_end())
        .filter(|block| !block.is_empty())
}

/// The paragraphs of `text`: parted by blank lines, but for those in a code
/// fence and those before an indented line, which is in the list item above.
fn paragraphs(text: &str) -> Vec<&str> {
    let (mut all, is_open) = parted(text, true);
    if is_open {
        // A fence never closed would hold all the words after it.
        let rest = all.pop().unwrap_or_default();
        all.extend(parted(rest, false).0);
    }
    all
}

/// The paragraphs of `text`, by its fences or not, and whether the last is in
/// a fence still open.
fn parted(text: &str, by_fences: bool) -> (Vec<&str>, bool) {
    let mut all = Vec::new();
    let (mut start, mut at) = (0, 0);
    let mut fence: Option<&str> = None;
    let mut is_after_blank = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim();
        if let Some(open) = fence {
            // Closed by as many of its marks or more, and nothing else.
            if bare.starts_with(open) && bare.trim_start_matches(&open[..1]).is_empty() {
                fence = None;
            }
        } else if bare.is_empty() {
            is_after_blank = true;
        } else {
            if is_after_blank && !line.starts_with([' ', '\t']) {
                all.push(&text[start..at]);
                start = at;
            }
            is_after_blank = false;
            // One further in is a list item's, and so is all it holds.
            if let Some(mark) = fence_mark(line).filter(|_| by_fences) {
                fence = Some(&line[..line.len() - line.trim_start_matches(mark).len()]);
            }
        }
        at += line.len();
    }
    all.push(&text[start..]);
    (all.into_iter().map(str::trim_end).filter(|p| !p.is_empty()).collect(), fence.is_some())
}

/// The mark of the code fence `line` opens: one of backticks has none after.
fn fence_mark(line: &str) -> Option<&'static str> {
    let mark = ["`", "~"].into_iter().find(|mark| line.starts_with(&mark.repeat(3)))?;
    (mark == "~" || !line.trim_start_matches('`').contains('`')).then_some(mark)
}

#[cfg(test)]
mod tests {
    use super::{both, paragraphs, unheld};

    #[test]
    fn words_that_may_be_here_but_for_a_lost_picture_are_not_said_again() {
        let [a, b] = ["a", "b"].map(|c| format!("![](media/{}.png)", c.repeat(64)));
        let cases = [
            // One lost may be the one here, but not two of them.
            (format!("x {a}"), "x ![](c.png)".to_owned(), vec![]),
            (a.clone(), "![](c.png)\n\n![](d.png)".into(), vec!["![](d.png)"]),
            (format!("{a}\n\n![](d.png)"), "![](d.png)\n\n![](c.png)".into(), vec![]),
            (format!("{a}\n\n{b}"), format!("{a}\n\n![](c.png)"), vec![]),
            // Another picture, other words or another link is something else.
            (a.clone(), b.clone(), vec![b.as_str()]),
            ("x ![](a.png)".into(), "x ![](b.png)".into(), vec!["x ![](b.png)"]),
            ("x ![](a.png)".into(), format!("x {b}"), vec!["x B"]),
            (format!("x {a}"), "y ![](c.png)".into(), vec!["y ![](c.png)"]),
            ("[x](one)".into(), "[x](two)".into(), vec!["[x](two)"]),
            (format!("[![]({}", &a[4..]), "[![](c.png)".into(), vec![]),
        ];
        for (here, given, more) in &cases {
            let more: Vec<String> = more.iter().map(|p| p.replace('B', &b)).collect();
            assert_eq!(unheld(here, given), more, "{here:?} {given:?}");
        }
    }

    #[test]
    fn a_blank_line_parts_words_but_not_code_or_a_list_item() {
        let cases: [(&str, &[&str]); 8] = [
            ("a\n\nb", &["a", "b"]),
            ("```\na\n\nb\n```\n\nc", &["```\na\n\nb\n```", "c"]),
            ("```a``b``` c\n\nd", &["```a``b``` c", "d"]),
            ("~~~ Note ~~~\n\nb\n\nc", &["~~~ Note ~~~", "b", "c"]),
            ("```\na\n\n  b\n\nc", &["```\na\n\n  b", "c"]),
            ("- a\n\n  b\n\n- c", &["- a\n\n  b", "- c"]),
            ("- ```\n  a\n\n  b\n  ```\n\nc", &["- ```\n  a\n\n  b\n  ```", "c"]),
            // As it is shown: no maths goes over a blank line.
            ("$$a\nb$$.\n\n$$ c\n\nd$$", &["$$a\nb$$.", "$$ c", "d$$"]),
        ];
        for (text, parts) in cases {
            assert_eq!(paragraphs(text), parts, "{text:?}");
        }
    }

    #[test]
    fn words_joined_once_are_never_joined_again() {
        let pieces = ["a", "", "- ```", "\u{a0}b", "```", "``` b", "~~~", " \u{2028}", "  a"];
        // Texts of five such lines, spread over all there are.
        let texts: Vec<String> = (0..700)
            .map(|n| (0..5).map(|at| pieces[n * 83 / 9_usize.pow(at) % 9]).collect::<Vec<_>>().join("\n"))
            .collect();
        for here in texts.iter().step_by(7) {
            for given in &texts {
                let once = both(here, given);
                assert_eq!(both(&once, given), once, "{here:?} and {given:?}");
                assert_eq!(both(&once, here), once, "{here:?} and {given:?}");
            }
        }
    }
}
