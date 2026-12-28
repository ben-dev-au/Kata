// SPDX-License-Identifier: AGPL-3.0-or-later
//! A picture's parts brought in by more than one file: its card here gains
//! the questions it lacks, and never loses one it asks.

mod common;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use common::parts::{CELL, Part, bytes_of, file, part, rect};
use common::write;
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::media::stored_as;
use kata_core::store::{CardDetail, Library};
use kata_import::apply::{ImportSummary, apply, puts_back};
use kata_import::plan::{self, Again, CardState, Choices, ImportPlan, SkipWhy};
use kata_import::{Limits, NoteType, Package, PackageFiles, anki};
use kata_render::Picture;

const NOW: i64 = 1_803_945_600_000;
const DAY: i64 = 86_400_000;
const FIRST: i64 = 1_700_000_000_000;

struct Here {
    dir: tempfile::TempDir,
    lib: Mutex<Library>,
}

/// A file's parts, each in its picture's own mode.
struct Exported {
    parts: Vec<Part>,
    /// Whether it holds the picture itself.
    picture: bool,
    /// Those it names and doesn't hold.
    lost: &'static [&'static str],
}

fn exported(parts: impl IntoIterator<Item = Part>) -> Exported {
    Exported { parts: parts.into_iter().collect(), picture: true, lost: &[] }
}

/// Part `number` of a picture, changed at `modified_s` and answered on `day`.
fn asked(set: &'static str, number: u32, modified_s: i64, day: i64) -> Part {
    Part { modified_s: Some(modified_s), answered_ms: Some(FIRST + day * DAY), ..part(set, number) }
}

fn library() -> Here {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(NOW))).unwrap();
    Here { dir, lib: Mutex::new(lib) }
}

impl Here {
    fn read(&self, from: &Exported) -> (Package, PackageFiles) {
        let mut media: Vec<(String, Vec<u8>)> = ["a1-ao", "a1-oa"]
            .map(|set| {
                let shapes: String = (1..=4).map(|n| rect(&format!("{set}-{n}"), n * 40)).collect();
                (format!("{set}-O.svg"), file(&shapes).into_bytes())
            })
            .to_vec();
        if from.picture {
            for (name, of) in [
                (CELL, "made up"),
                ("cell (1).png", "another"),
                ("a.png", "one"),
                ("b.png", "two"),
                ("c.png", "three"),
                ("d(.png", "four"),
            ] {
                if !from.lost.contains(&name) {
                    media.push((name.into(), [b"\x89PNG\r\n\x1a\n", of.as_bytes()].concat()));
                }
            }
        }
        let media: Vec<(&str, Vec<u8>)> = media.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        let bytes = bytes_of("Image Occlusion Enhanced", &from.parts, &media, 1);
        let path = write(self.dir.path(), "made-up.apkg", &bytes);
        let scratch = self.dir.path().join("scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        (anki::read(&path, &Limits::DEFAULT, &scratch).unwrap(), open(&path))
    }

    fn planned(&self, package: &Package, again: Again) -> ImportPlan {
        let known = self.lib.lock().unwrap().sources("anki:").unwrap();
        plan::build(package, &known, Choices::from(again), NOW)
    }

    fn plan(&self, from: &Exported, again: Again) -> (ImportPlan, PackageFiles) {
        let (package, files) = self.read(from);
        (self.planned(&package, again), files)
    }

    fn import(&self, from: &Exported, again: Again) -> ImportSummary {
        let (plan, mut files) = self.plan(from, again);
        apply(&plan, Some(&mut files), &self.lib, &|_| {}, &AtomicBool::new(false)).unwrap()
    }

    /// Imports `parts`, each answered on those days for so many
    /// milliseconds; how many answers the plan said, and how many came in.
    fn answered(&self, parts: &[(Part, &[(i64, u32)])]) -> (u32, u32) {
        let (mut package, mut files) =
            self.read(&exported(parts.iter().map(|(part, _)| Part { answered_ms: None, ..part.clone() })));
        let first = package.reviews[0];
        let answers = (1_i64..).zip(parts).flat_map(|(i, (_, answers))| {
            // A made-up package numbers its cards in tens.
            answers.iter().map(move |&(day, duration_ms)| (i * 10, FIRST + day * DAY, duration_ms))
        });
        package.reviews = answers
            .map(|(card, at_ms, duration_ms)| {
                let mut review = first;
                (review.card, review.at_ms, review.duration_ms) = (card, at_ms, duration_ms);
                review
            })
            .collect();
        let plan = self.planned(&package, Again::Update);
        let came = apply(&plan, Some(&mut files), &self.lib, &|_| {}, &AtomicBool::new(false)).unwrap();
        (plan.progress.answers, came.answers)
    }

    /// Answers a part in Kata on `day`.
    fn study(&self, number: u16, day: i64, duration_ms: u32) {
        let prompt = PromptRef { card: self.card().id, key: PromptKey::cloze(number).unwrap() };
        let mut lib = self.lib.lock().unwrap();
        lib.review_at(prompt, Grade::Good, StudyMode::Flip, duration_ms, FIRST + day * DAY).unwrap();
    }

    fn card(&self) -> CardDetail {
        let lib = self.lib.lock().unwrap();
        let sources = lib.sources("anki:").unwrap();
        assert_eq!(sources.len(), 1, "one card for the picture");
        lib.card(sources.into_values().next().unwrap().card).unwrap().unwrap()
    }

    /// Deletes the card made from `source`.
    fn delete(&self, source: &str) {
        let mut lib = self.lib.lock().unwrap();
        let card = lib.sources("anki:").unwrap()[source].card;
        lib.delete(EntityRef::Card(card)).unwrap();
    }

    /// Each question the card asks, and how often it was answered.
    fn asks(&self) -> Vec<(u16, u32)> {
        asks(&self.card())
    }

    /// Each card not deleted, by its source: its question, and what it asks.
    fn questions(&self) -> Vec<(String, Vec<(u16, u32)>)> {
        let lib = self.lib.lock().unwrap();
        let mut sources: Vec<_> = lib.sources("anki:").unwrap().into_iter().collect();
        sources.retain(|(_, state)| !state.deleted);
        sources.sort_by(|a, b| a.0.cmp(&b.0));
        let cards = sources.into_iter().map(|(_, state)| lib.card(state.card).unwrap().unwrap());
        cards.map(|card| (Picture::read(&card.front).question, asks(&card))).collect()
    }
}

fn asks(card: &CardDetail) -> Vec<(u16, u32)> {
    let number = |key: &PromptKey| match key {
        PromptKey::Cloze(n) => n.get(),
        _ => 0,
    };
    card.prompts.iter().map(|(key, p)| (number(key), p.reps)).collect()
}

/// What each card asks, without its question.
fn counts(cards: &[(String, Vec<(u16, u32)>)]) -> Vec<Vec<(u16, u32)>> {
    cards.iter().map(|(_, asks)| asks.clone()).collect()
}

/// `part` shown with the question `header`.
fn headed(header: &'static str, part: Part) -> Part {
    Part { header, ..part }
}

fn open(path: &Path) -> PackageFiles {
    PackageFiles::open(path, &Limits::DEFAULT).unwrap()
}

#[test]
fn a_newer_file_with_other_parts_adds_them_and_takes_none_away() {
    for (set, boxes) in [("a1-ao", 4), ("a1-oa", 3)] {
        let here = library();
        here.import(&exported([asked(set, 1, 10, 5), asked(set, 2, 10, 6)]), Again::Update);
        let newer = Part { header: "Name this", ..asked(set, 3, 20, 1) };
        let summary = here
            .import(&exported([newer, Part { header: "Name this", ..asked(set, 2, 20, 6) }]), Again::Update);
        assert_eq!((summary.added, summary.updated, summary.answers), (0, 1, 1), "{set}");
        // The third was answered before the others were.
        assert_eq!(here.asks(), [(1, 1), (2, 1), (3, 1)], "{set}");
        let card = here.card();
        let read = Picture::read(&card.front);
        assert_eq!((read.question.as_str(), read.boxes.len()), ("Name this", boxes), "{}", card.front);
    }
}

#[test]
fn an_older_file_gives_only_the_parts_the_card_lacks() {
    let here = library();
    here.import(&exported([Part { header: "Name this", ..asked("a1-ao", 3, 20, 1) }]), Again::Update);
    let older = exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6)]);
    here.import(&older, Again::Update);
    assert_eq!(here.asks(), [(1, 1), (2, 1), (3, 1)]);
    assert!(here.card().front.starts_with("Name this\n\n"), "{}", here.card().front);
    let version = here.lib.lock().unwrap().sources("anki:").unwrap().into_values().next().unwrap().version;
    assert_eq!(version, 20, "it still has the newer file's words");
}

#[test]
fn every_way_in_brings_new_parts_and_says_so() {
    for again in [Again::Update, Again::AddNewOnly, Again::ReadAgain, Again::Replace] {
        let here = library();
        here.import(&exported([asked("a1-ao", 1, 10, 5)]), Again::Update);
        // Changed no later than the card's own.
        let both = exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 3)]);
        let (plan, _) = here.plan(&both, again);
        let counts = plan.again.clone().unwrap();
        assert_eq!((counts.changed, counts.same), (1, 0), "{again:?}");
        assert_eq!((counts.to_update, counts.to_replace, counts.to_read, counts.to_add_to), (1, 1, 1, 1));
        let rows = plan.table.rows(&Choices::from(again), &plan.collections);
        let row = rows.iter().find_map(|r| plan.table.cards(&r.path).first()).unwrap();
        assert_eq!((row.state, row.written), (CardState::Changed, true), "{again:?}");
        here.import(&both, again);
        assert_eq!(here.asks(), [(1, 1), (2, 1)], "{again:?}");
    }
}

#[test]
fn the_same_files_again_change_nothing() {
    let here = library();
    let files = [
        exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6)]),
        exported([Part { remarks: "From a stem", tags: "stem", ..asked("a1-ao", 3, 20, 1) }]),
    ];
    for from in &files {
        here.import(from, Again::Update);
    }
    let before = here.card();
    assert_eq!(before.extra, "From a **leaf**\n\nFrom a stem", "a part's words stay with it");
    assert_eq!(before.tags, ["cells", "stem"]);
    here.lib.lock().unwrap().set_archived(EntityRef::Deck(before.deck), true).unwrap();
    for again in [Again::Update, Again::AddNewOnly, Again::ReadAgain] {
        for from in &files {
            let (plan, files) = here.plan(from, again);
            assert_eq!(plan.again.as_ref().unwrap().changed, 0);
            let back = puts_back(&plan, || Some(files), &mut HashMap::new(), &here.lib.lock().unwrap());
            assert_eq!(back.unwrap(), [], "{again:?}");
            let summary = here.import(from, again);
            assert_eq!((summary.added, summary.updated, summary.answers), (0, 0, 0), "{again:?}");
        }
    }
    assert_eq!(here.card().front, before.front);
}

#[test]
fn a_card_edited_here_keeps_its_edit_and_is_listed() {
    let here = library();
    here.import(&exported([asked("a1-ao", 1, 10, 5)]), Again::Update);
    let card = here.card();
    let front = card.front.replace("Which part?", "Mine");
    here.lib.lock().unwrap().edit_card(card.id, vec![CardField::Front(front.clone())]).unwrap();
    let both = exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 3)]);
    for again in [Again::Update, Again::ReadAgain, Again::AddNewOnly] {
        let (plan, _) = here.plan(&both, again);
        let counts = plan.again.clone().unwrap();
        assert_eq!((counts.to_update, counts.to_add_to), (0, 0), "{again:?}");
        assert_eq!(counts.edited_in_kata.len(), usize::from(again != Again::AddNewOnly), "{again:?}");
        here.import(&both, again);
        assert_eq!(here.card().front, front, "{again:?}");
    }
    here.import(&both, Again::Replace);
    assert_eq!(here.asks(), [(1, 1), (2, 1)]);
}

#[test]
fn a_box_in_two_questions_keeps_only_the_one_the_file_lacks() {
    let here = library();
    let file = exported([asked("a1-ao", 1, 10, 5)]);
    here.import(&file, Again::Update);
    let card = here.card();
    let front = card.front.replace("{{c1::", "{{c1,2::");
    here.lib.lock().unwrap().edit_card(card.id, vec![CardField::Front(front)]).unwrap();
    here.import(&file, Again::Replace);
    let front = here.card().front;
    let numbers: Vec<Vec<u16>> =
        Picture::read(&front).boxes.iter().map(|b| b.numbers.iter().map(|n| n.get()).collect()).collect();
    assert!(numbers.contains(&vec![1]) && numbers.contains(&vec![2]), "{front}");
    assert!(!numbers.contains(&vec![1, 2]), "{front}");
}

#[test]
fn new_parts_from_a_file_without_the_picture_lie_on_the_one_here() {
    for (modified, name) in [(5, CELL), (20, CELL), (5, "cell (1).png"), (20, "cell (1).png")] {
        let here = library();
        let image = format!("<img src=\"{name}\">");
        let with = |part: Part| Part { image: image.clone(), ..part };
        here.import(&exported([with(asked("a1-ao", 1, 10, 5))]), Again::Update);
        let shown = Picture::read(&here.card().front).image.unwrap().src.to_owned();
        let bare = Exported { picture: false, ..exported([with(asked("a1-ao", 2, modified, 3))]) };
        let summary = here.import(&bare, Again::Update);
        assert_eq!((summary.updated, summary.skipped), (1, vec![]), "{modified}");
        assert_eq!(here.asks(), [(1, 1), (2, 1)], "{modified} {name}");
        assert_eq!(Picture::read(&here.card().front).image.unwrap().src, shown);
    }
}

#[test]
fn a_picture_that_cannot_be_stored_leaves_its_new_card_out() {
    let here = library();
    let (mut plan, _) = here.plan(&exported([asked("a1-ao", 1, 10, 5)]), Again::Update);
    // Named as an image, but holding none.
    let mask = plan.media.entries[CELL].clone();
    plan.media.entries.insert(CELL.into(), format!("{mask}-gone"));
    let path = here.dir.path().join("made-up.apkg");
    let summary = apply(&plan, Some(&mut open(&path)), &here.lib, &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!((summary.added, summary.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]));
    assert!(here.lib.lock().unwrap().sources("anki:").unwrap().is_empty());
}

#[test]
fn a_file_with_some_of_the_parts_gives_each_to_the_card_that_asks_it() {
    let here = library();
    let (one, two) = (headed("X?", asked("a1-ao", 1, 10, 5)), headed("Y?", asked("a1-ao", 2, 10, 6)));
    here.import(&exported([one, two]), Again::Update);
    let both = [("X?".to_owned(), vec![(1, 1)]), ("Y?".to_owned(), vec![(2, 1)])];
    assert_eq!(here.questions(), both);
    let second = |modified, day| exported([headed("Y?", asked("a1-ao", 2, modified, day))]);
    let (plan, _) = here.plan(&second(10, 6), Again::Update);
    assert_eq!((plan.again.as_ref().unwrap().changed, plan.cards.len()), (0, 0));
    // Changed, or answered since, it is still that card's.
    let summary = here.import(&second(20, 7), Again::Update);
    assert_eq!((summary.added, summary.updated, summary.answers), (0, 1, 1));
    assert_eq!(here.questions(), [both[0].clone(), ("Y?".to_owned(), vec![(2, 2)])]);
    // Asked together in Anki since, each stays on the card that asks it.
    let together = exported([asked("a1-ao", 1, 30, 8), asked("a1-ao", 2, 30, 9), asked("a1-ao", 3, 30, 10)]);
    here.import(&together, Again::Update);
    let numbers: Vec<Vec<(u16, u32)>> = here.questions().into_iter().map(|(_, asks)| asks).collect();
    assert_eq!(numbers, [vec![(1, 2), (3, 1)], vec![(2, 3)]]);
    let (plan, _) = here.plan(&together, Again::Update);
    assert_eq!((plan.again.as_ref().unwrap().changed, plan.cards.len()), (0, 0));
}

#[test]
fn a_part_with_a_new_question_stays_on_the_card_it_is_on() {
    let here = library();
    here.import(&exported([1, 2, 3].map(|n| asked("a1-ao", n, 10, i64::from(n)))), Again::Update);
    let outer = headed("Name the outer layer", asked("a1-ao", 1, 20, 7));
    let edited = exported([outer, asked("a1-ao", 2, 10, 2), asked("a1-ao", 3, 10, 3)]);
    here.import(&edited, Again::Update);
    assert_eq!(here.questions(), [("Which part?".to_owned(), vec![(1, 2), (2, 1), (3, 1)])]);
}

#[test]
fn a_deleted_cards_part_never_comes_back_on_another() {
    let here = library();
    let part = || headed("Y?", asked("a1-ao", 2, 10, 6));
    here.import(&exported([headed("X?", asked("a1-ao", 1, 10, 5)), part()]), Again::Update);
    here.delete("anki:ioe:a1-ao-2");
    here.import(&exported([part()]), Again::Update);
    assert_eq!(here.questions(), [("X?".to_owned(), vec![(1, 1)])]);
}

#[test]
fn a_part_new_to_a_picture_split_by_question_is_a_card_of_its_own() {
    let here = library();
    here.import(&exported([headed("Y?", asked("a1-ao", 2, 10, 6))]), Again::Update);
    let all = exported([headed("X?", asked("a1-ao", 1, 10, 5)), headed("Y?", asked("a1-ao", 2, 10, 6))]);
    for _ in 0..2 {
        here.import(&all, Again::Update);
        let mut questions = here.questions();
        questions.sort();
        assert_eq!(questions, [("X?".to_owned(), vec![(1, 1)]), ("Y?".to_owned(), vec![(2, 1)])]);
    }
}

#[test]
fn each_question_takes_its_own_answers_whenever_another_was_answered() {
    let here = library();
    here.import(&exported([asked("a1-ao", 1, 10, 10)]), Again::Update);
    here.import(&exported([asked("a1-ao", 2, 10, 3)]), Again::Update);
    let later = exported([asked("a1-ao", 2, 10, 4)]);
    let (plan, _) = here.plan(&later, Again::Update);
    assert_eq!(plan.again.as_ref().unwrap().new_answers, 1);
    assert_eq!(here.import(&later, Again::Update).answers, 1);
    assert_eq!(here.asks(), [(1, 1), (2, 2)]);
    assert_eq!(here.import(&later, Again::Update).answers, 0);
}

#[test]
fn an_answer_waits_for_its_question() {
    let here = library();
    here.import(&exported([asked("a1-ao", 1, 10, 5)]), Again::Update);
    let card = here.card();
    let front = card.front.replace("Which part?", "Mine");
    here.lib.lock().unwrap().edit_card(card.id, vec![CardField::Front(front)]).unwrap();
    let both = |day| exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, day)]);
    assert_eq!(here.import(&both(8), Again::Update).answers, 0, "the card doesn't ask it");
    let (plan, _) = here.plan(&both(3), Again::Replace);
    assert_eq!(plan.again.as_ref().unwrap().new_answers, 1);
    assert_eq!(here.import(&both(3), Again::Replace).answers, 1);
    assert_eq!(here.asks(), [(1, 1), (2, 1)]);
}

/// Parts that each say `remarks` with the answer.
fn saying<const N: usize>(modified: i64, parts: [(u32, &'static str); N]) -> Exported {
    exported(parts.map(|(n, remarks)| Part { remarks, ..asked("a1-ao", n, modified, i64::from(n)) }))
}

#[test]
fn a_part_brings_its_words_and_tags_with_it() {
    for modified in [5, 10, 20] {
        let here = library();
        here.import(&saying(10, [(1, "One")]), Again::Update);
        let mut second = saying(modified, [(2, "Two")]);
        second.parts[0].tags = "deep";
        here.import(&second, Again::Update);
        let card = here.card();
        assert_eq!(
            (card.extra.as_str(), card.tags),
            ("One\n\nTwo", vec!["cells".into(), "deep".into()]),
            "{modified}"
        );
    }
}

#[test]
fn words_are_joined_each_once() {
    let here = library();
    here.import(&saying(10, [(1, "One"), (2, "Two"), (3, "Three")]), Again::Update);
    here.import(&saying(10, [(1, "One"), (3, "Three")]), Again::ReadAgain);
    assert_eq!(here.card().extra, "One\n\nTwo\n\nThree");
    here.import(&saying(20, [(1, "Uno"), (3, "Three")]), Again::Update);
    assert_eq!(here.card().extra, "One\n\nTwo\n\nThree\n\nUno");
    // Words found inside others are still words of their own.
    here.import(&saying(30, [(4, "Thr")]), Again::Update);
    assert_eq!(here.card().extra, "One\n\nTwo\n\nThree\n\nUno\n\nThr");
}

#[test]
fn long_words_kept_apart_are_never_added_twice() {
    let here = library();
    here.import(&saying(10, [(1, "One")]), Again::Update);
    let long: &'static str = Box::leak("word ".repeat(60_000).into_boxed_str());
    let second = saying(20, [(2, long)]);
    here.import(&second, Again::Update);
    let extra = here.card().extra;
    assert_eq!(extra.matches("[Show all]").count(), 1);
    for _ in 0..2 {
        assert_eq!(here.import(&second, Again::ReadAgain).updated, 0);
        assert_eq!(here.card().extra, extra);
    }
}

#[test]
fn words_with_a_picture_the_file_lacks_keep_the_one_here() {
    let here = library();
    let remarks = "Seen in <img src=\"cell.png\"> stems";
    here.import(&saying(10, [(1, remarks)]), Again::Update);
    let extra = here.card().extra;
    assert!(extra.contains("](media/"), "{extra}");
    for modified in [10, 20] {
        let bare = Exported { picture: false, ..saying(modified, [(2, remarks)]) };
        here.import(&bare, Again::Update);
        assert_eq!(here.card().extra, extra, "{modified}");
    }
    assert_eq!(here.asks(), [(1, 1), (2, 1)]);
}

#[test]
fn a_part_copied_with_other_words_stays_a_card_of_its_own() {
    let here = library();
    let copied = |modified, day| {
        let copy = Part { remarks: "Another way", ..asked("a1-ao", 1, modified, day) };
        exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6), copy])
    };
    here.import(&copied(10, 7), Again::Update);
    let cards = here.questions();
    assert_eq!(cards.len(), 2);
    let (plan, _) = here.plan(&copied(10, 7), Again::Update);
    assert_eq!((plan.again.as_ref().unwrap().changed, plan.cards.len()), (0, 0));
    let summary = here.import(&copied(20, 8), Again::Update);
    assert_eq!((summary.added, summary.answers), (0, 1));
    assert_eq!(counts(&cards), [vec![(1, 1), (2, 1)], vec![(1, 1)]]);
    assert_eq!(counts(&here.questions()), [vec![(1, 1), (2, 1)], vec![(1, 2)]]);
}

#[test]
fn an_answer_moved_back_from_the_future_comes_in_once() {
    let here = library();
    let future = exported([asked("a1-ao", 1, 10, 2_000), asked("a1-ao", 2, 10, 5)]);
    assert_eq!(here.import(&future, Again::Update).answers, 2);
    for _ in 0..2 {
        let (plan, _) = here.plan(&future, Again::Update);
        assert_eq!((plan.again.as_ref().unwrap().new_answers, plan.cards.len()), (0, 0));
        assert_eq!(here.import(&future, Again::ReadAgain).answers, 0);
    }
    assert_eq!(here.asks(), [(1, 1), (2, 1)]);
}

#[test]
fn a_new_part_beside_a_deleted_cards_comes_in() {
    let here = library();
    let deleted = || headed("Y?", asked("a1-ao", 2, 10, 6));
    here.import(&exported([headed("X?", asked("a1-ao", 1, 10, 5)), deleted()]), Again::Update);
    here.delete("anki:ioe:a1-ao-2");
    here.import(&exported([deleted(), headed("Y?", asked("a1-ao", 3, 10, 7))]), Again::Update);
    assert_eq!(here.questions(), [("X?".to_owned(), vec![(1, 1), (3, 1)])]);
}

#[test]
fn parts_of_two_note_types_each_bring_their_words() {
    let here = library();
    here.import(&exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6)]), Again::Update);
    let one = headed("X?", Part { remarks: "One", ..asked("a1-ao", 1, 20, 5) });
    let two = headed("Y?", Part { remarks: "Two", ..asked("a1-ao", 2, 20, 6) });
    let (mut package, _) = here.read(&exported([one, two]));
    // The second part's type keeps its fields in another order.
    let mut other = package.types[&package.notes[1].mid].clone();
    let last = other.fields.len() - 1;
    let remarks = other.fields.iter().position(|f| f == "Remarks").unwrap();
    other.fields.swap(remarks, last);
    package.notes[1].fields.swap(remarks, last);
    package.notes[1].mid = -99;
    package.types.insert(-99, other);
    let plan = here.planned(&package, Again::Update);
    assert_eq!(plan.cards.len(), 1);
    assert_eq!(plan.cards[0].card.new.extra, "One\n\nTwo");
}

/// What the card says with its answers once its second part, saying "Two"
/// and `more` in Extra 2, is of a type of its own, both types as `change`
/// leaves them.
fn told_by_two_types(more: &str, change: impl FnOnce(&mut NoteType, &mut NoteType)) -> String {
    let here = library();
    here.import(&exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6)]), Again::Update);
    let one = headed("X?", Part { remarks: "One", ..asked("a1-ao", 1, 20, 5) });
    let two = headed("Y?", Part { remarks: "Two", ..asked("a1-ao", 2, 20, 6) });
    let (mut package, _) = here.read(&exported([one, two]));
    let mid = package.notes[0].mid;
    let mut first = package.types[&mid].clone();
    let mut second = first.clone();
    let extra = first.fields.iter().position(|f| f == "Extra 2").unwrap();
    package.notes[1].fields[extra] = more.into();
    package.notes[1].mid = -99;
    change(&mut first, &mut second);
    package.types.extend([(mid, first), (-99, second)]);
    let plan = here.planned(&package, Again::Update);
    assert_eq!(plan.cards.len(), 1);
    plan.cards[0].card.new.extra.clone()
}

#[test]
fn words_in_a_field_only_one_note_type_has_come_in_too() {
    let extra = told_by_two_types("", |_, second| {
        let at = second.fields.iter().position(|f| f == "Remarks").unwrap();
        second.fields[at] = "Mnemonic".into();
        second.templates[0].back = second.templates[0].back.replace("Remarks", "Mnemonic");
    });
    assert_eq!(extra, "One\n\nTwo");
}

#[test]
fn a_part_s_words_go_by_what_its_own_note_type_tells() {
    let hide = |t: &mut NoteType| {
        t.templates[0].back = t.templates[0].back.replace("{{Extra 2}}", "");
    };
    let ask = |t: &mut NoteType| t.templates[0].front.push_str("{{Extra 2}}");
    let all = "One\n\nTwo\n\nMore";
    // Told by its own type, though the other never shows it or asks with it.
    assert_eq!(told_by_two_types("More", |first, _| hide(first)), all);
    assert_eq!(told_by_two_types("More", |first, _| ask(first)), all);
    assert_eq!(told_by_two_types("More", |_, _| ()), "One\n\nTwo\n\n**Extra 2**\n\nMore");
    // An answer to type in is asked for, never shown with the question.
    let typed = |t: &mut NoteType| t.templates[0].front.push_str("{{type:Remarks}}");
    assert_eq!(told_by_two_types("", |_, second| typed(second)), "One\n\nTwo");
    assert_eq!(told_by_two_types("", |first, _| typed(first)), "One\n\nTwo");
    // Never told by its own type, though the other does.
    assert_eq!(told_by_two_types("Private", |_, second| hide(second)), "One\n\nTwo");
    assert_eq!(told_by_two_types("Asked", |_, second| ask(second)), "One\n\nTwo");
}

#[test]
fn a_picture_the_card_keeps_is_never_listed_as_missing() {
    let here = library();
    here.import(&exported([asked("a1-ao", 1, 10, 5)]), Again::Update);
    let remarks = "<img src=\"stem-cell.png\">";
    let older = exported([Part { remarks, ..asked("a1-ao", 2, 5, 6) }]);
    let (plan, _) = here.plan(&Exported { picture: false, ..older }, Again::Update);
    let names: Vec<&str> = plan.media.not_kept.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["stem-cell.png"]);
}

#[test]
fn a_part_copied_since_is_a_new_card_with_its_own_answers() {
    let copies = [
        headed("What does it do?", asked("a1-ao", 1, 20, 7)),
        Part { remarks: "Another way", ..asked("a1-ao", 1, 20, 7) },
    ];
    for copy in copies {
        for is_deleted in [false, true] {
            let here = library();
            let first = || [asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6)];
            here.import(&exported(first()), Again::Update);
            if is_deleted {
                here.delete("anki:ioe:a1-ao");
            }
            let all = exported(first().into_iter().chain([copy.clone()]));
            assert_eq!(here.import(&all, Again::Update).added, 1);
            let mut cards = vec![vec![(1, 1), (2, 1)], vec![(1, 1)]];
            if is_deleted {
                cards.remove(0);
            }
            assert_eq!(counts(&here.questions()), cards);
            let (plan, _) = here.plan(&all, Again::Update);
            assert_eq!((plan.again.as_ref().unwrap().changed, plan.cards.len()), (0, 0));
        }
    }
}

#[test]
fn a_part_s_words_join_long_ones_kept_apart() {
    let here = library();
    let long: &'static str = Box::leak("word ".repeat(60_000).into_boxed_str());
    here.import(&saying(10, [(1, long)]), Again::Update);
    let shown = here.card().extra;
    let second = saying(20, [(2, "Two")]);
    for _ in 0..2 {
        here.import(&second, Again::ReadAgain);
        assert_eq!(here.card().extra, format!("{shown}\n\nTwo"));
    }
}

#[test]
fn a_part_never_brought_in_is_not_taken_for_a_deleted_one() {
    let here = library();
    here.import(&exported([headed("X?", asked("a1-ao", 1, 10, 5))]), Again::Update);
    here.delete("anki:ioe:a1-ao");
    let second = exported([headed("Y?", asked("a1-ao", 2, 10, 6))]);
    assert_eq!(here.import(&second, Again::Update).added, 1);
    assert_eq!(here.questions(), [("Y?".to_owned(), vec![(2, 1)])]);
    let both = exported([headed("X?", asked("a1-ao", 1, 10, 5)), headed("Y?", asked("a1-ao", 2, 10, 6))]);
    assert_eq!(here.import(&both, Again::Update).added, 0);
    assert_eq!(here.questions(), [("Y?".to_owned(), vec![(2, 1)])]);
}

#[test]
fn a_part_whose_card_is_another_kind_now_never_comes_in_twice() {
    for is_deleted in [false, true] {
        let here = library();
        let second = || headed("Y?", asked("a1-ao", 2, 10, 6));
        here.import(&exported([second()]), Again::Update);
        let both = exported([headed("X?", asked("a1-ao", 1, 10, 5)), second()]);
        here.import(&both, Again::Update);
        {
            let mut lib = here.lib.lock().unwrap();
            let card = lib.sources("anki:").unwrap()["anki:ioe:a1-ao-1"].card;
            lib.edit_card(card, vec![CardField::Kind(CardKind::Basic)]).unwrap();
        }
        if is_deleted {
            here.delete("anki:ioe:a1-ao-1");
        }
        assert_eq!(here.import(&both, Again::Update).added, 0, "{is_deleted}");
    }
}

#[test]
fn words_beside_code_are_joined_each_once() {
    let here = library();
    let code = "<pre><code>a = 1<br><br>b = 2</code></pre>";
    here.import(&saying(10, [(1, "One"), (2, "Two"), (3, code)]), Again::Update);
    let extra = here.card().extra;
    assert!(extra.contains("```"), "{extra}");
    here.import(&saying(10, [(1, "One"), (3, code)]), Again::ReadAgain);
    assert_eq!(here.card().extra, extra);
    // A line of the code is no words of its own.
    here.import(&saying(20, [(4, "b = 2")]), Again::Update);
    assert_eq!(here.card().extra, format!("{extra}\n\nb = 2"));
}

/// As long as Anki times an answer, so many last just this.
const LONGEST: u32 = 60_000;

#[test]
fn answers_just_as_long_are_told_apart() {
    let here = library();
    let [one, two] = [1, 2].map(|n| asked("a1-ao", n, 10, 0));
    here.answered(&[(one.clone(), &[(10, 5_000)]), (two.clone(), &[(2, LONGEST)])]);
    // Synced to Anki since, from before the other part's last.
    let later: [(Part, &[(i64, u32)]); 2] =
        [(one, &[(10, 5_000)]), (two, &[(2, LONGEST), (5, LONGEST), (6, LONGEST)])];
    assert_eq!(here.answered(&later), (2, 2));
    assert_eq!(here.answered(&later), (0, 0));
    assert_eq!(here.asks(), [(1, 1), (2, 3)]);
}

#[test]
fn an_answer_from_the_future_stands_for_no_other() {
    let here = library();
    let part = asked("a1-ao", 1, 10, 0);
    assert_eq!(here.answered(&[(part.clone(), &[(1, LONGEST), (2_000, LONGEST)])]), (2, 2));
    let more: &[(i64, u32)] = &[(1, LONGEST), (5, LONGEST), (6, LONGEST), (2_000, LONGEST)];
    assert_eq!(here.answered(&[(part.clone(), more)]), (2, 2));
    assert_eq!(here.answered(&[(part, more)]), (0, 0));
}

#[test]
fn an_answer_past_the_last_taken_is_new_however_alike() {
    let here = library();
    let part = asked("a1-ao", 1, 10, 0);
    here.answered(&[(part.clone(), &[(1, 5_000), (2, LONGEST)])]);
    // The second undone in Anki, then the part answered again.
    let since: &[(i64, u32)] = &[(1, 5_000), (6, LONGEST)];
    assert_eq!(here.answered(&[(part.clone(), since)]), (1, 1));
    assert_eq!(here.answered(&[(part, since)]), (0, 0));
}

#[test]
fn an_answer_from_the_future_comes_in_once_beside_a_later_one_of_katas() {
    let here = library();
    let part = asked("a1-ao", 1, 10, 0);
    let given = |days: &[i64]| {
        let answers: Vec<(i64, u32)> = days.iter().map(|&day| (day, LONGEST)).collect();
        here.answered(&[(part.clone(), &answers)])
    };
    // The import is on day 1,203, and this answer dated ahead of it.
    assert_eq!(given(&[1_204]), (1, 1));
    here.study(1, 1_206, LONGEST);
    assert_eq!(given(&[1_204]), (0, 0));
    assert_eq!(given(&[1_204, 1_207]), (1, 1));
    assert_eq!(given(&[1_204, 1_207]), (0, 0));
    assert_eq!(here.asks(), [(1, 3)]);
}

#[test]
fn copies_keep_their_answers_however_the_file_groups_them() {
    let on = |header, number, modified| headed(header, asked("a1-ao", number, modified, 0));
    // The header of part 1 moves to the copy's; a new part shares the copy's.
    let first: [(Part, &[(i64, u32)]); 3] = [
        (on("X?", 1, 10), &[(1, 5_001)]),
        (on("X?", 2, 10), &[(2, 5_002)]),
        (on("Y?", 2, 10), &[(3, 5_003)]),
    ];
    let moved = [(on("Y?", 1, 20), first[0].1), first[1].clone(), first[2].clone()];
    let here = library();
    assert_eq!(here.answered(&first), (3, 3));
    assert_eq!(here.answered(&moved), (0, 0));

    let two = [first[1].clone(), first[2].clone()];
    let shared = [two[0].clone(), two[1].clone(), (on("Y?", 1, 20), first[0].1)];
    let here = library();
    assert_eq!(here.answered(&two), (2, 2));
    for came in [1, 0] {
        assert_eq!(here.answered(&shared), (came, came));
    }
    assert_eq!(counts(&here.questions()), [vec![(2, 1)], vec![(1, 1), (2, 1)]]);
}

#[test]
fn a_new_part_and_its_copy_come_in_once() {
    let here = library();
    let on = |header, number, modified| headed(header, asked("a1-ao", number, modified, 0));
    let old: (Part, &[(i64, u32)]) = (on("Y?", 3, 10), &[(1, 5_001)]);
    here.answered(std::slice::from_ref(&old));
    let all: [(Part, &[(i64, u32)]); 3] =
        [old, (on("X?", 2, 20), &[(2, 5_002), (3, 5_003)]), (on("Y?", 2, 20), &[(4, 5_004)])];
    for came in [3, 0, 0] {
        assert_eq!(here.answered(&all), (came, came));
    }
}

#[test]
fn dollars_in_a_sentence_are_no_maths_and_words_said_twice_stay() {
    let here = library();
    here.import(
        &saying(10, [(1, "Its id is <code>$$</code>, or costs $$ a lot"), (2, "Two")]),
        Again::Update,
    );
    let extra = here.card().extra;
    assert_eq!(extra, "Its id is `$$`, or costs \\$$ a lot\n\nTwo");
    for modified in [11, 12] {
        here.import(&saying(modified, [(2, "Two")]), Again::Update);
        assert_eq!(here.card().extra, extra);
    }
    here.import(&saying(20, [(3, "Monday<br><br>closed<br><br>Tuesday<br><br>closed")]), Again::Update);
    assert_eq!(here.card().extra, format!("{extra}\n\nMonday\n\nclosed\n\nTuesday\n\nclosed"));
}

#[test]
fn words_after_maths_over_lines_come_in_once() {
    for one in ["\\[a<br>b\\].<br><br>Leaf", "\\[a<br>b\\] where b is mass<br><br>Leaf"] {
        let here = library();
        here.import(&saying(10, [(1, one)]), Again::Update);
        here.import(&saying(11, [(2, "Two")]), Again::Update);
        let extra = here.card().extra;
        assert!(extra.starts_with("$$a\nb$$") && extra.ends_with("\n\nLeaf\n\nTwo"), "{extra:?}");
        for modified in [20, 21] {
            here.import(&saying(modified, [(1, one)]), Again::Update);
            assert_eq!(here.card().extra, extra);
        }
    }
}

#[test]
fn words_never_grow_however_their_maths_is_read() {
    let ones = [
        "\\[x\\] where \\(a\\)\\(b\\) grows<br><br>Leaf",
        "\\[x\\] where <code>$$</code> is it<br><br>Leaf",
        "\\[x<br>y\\] where \\(a\\)\\(b\\)<br><br>Leaf",
    ];
    for one in ones {
        let here = library();
        let two = "\\[c<br>d\\]<br><br>Stem";
        here.import(&saying(10, [(1, one)]), Again::Update);
        here.import(&saying(11, [(2, two)]), Again::Update);
        let extra = here.card().extra;
        assert!(extra.ends_with("\n\nLeaf\n\n$$c\nd$$\n\nStem"), "{extra:?}");
        for modified in [20, 30] {
            here.import(&saying(modified, [(1, one)]), Again::Update);
            here.import(&saying(modified + 1, [(2, two)]), Again::Update);
            assert_eq!(here.card().extra, extra);
        }
    }
}

#[test]
fn code_put_right_comes_in_though_each_piece_is_here() {
    let wrong = "<pre><code>open()<br><br>read()<br><br>    close()</code></pre>";
    let right = [
        "<pre><code>open()<br><br>read()<br><br>close()</code></pre>",
        "<pre><code>read()<br><br>open()<br><br>    close()</code></pre>",
        "<pre><code>open()<br><br>    close()</code></pre>",
    ];
    for right in right {
        let here = library();
        here.import(&saying(10, [(1, wrong), (2, "Two")]), Again::Update);
        let before = here.card().extra;
        here.import(&saying(20, [(1, right)]), Again::Update);
        let after = here.card().extra;
        let more = after.strip_prefix(&before).unwrap();
        assert!(more.contains("open()") && more.contains("close()"), "{after:?}");
        here.import(&saying(21, [(1, right)]), Again::Update);
        assert_eq!(here.card().extra, after);
    }
}

#[test]
fn a_file_without_a_part_between_two_adds_no_words() {
    let cases = [
        ("```<br>a", "Two", "Three"),
        ("~~~ Note ~~~", "Two", "Three"),
        ("<ul><li>a</li></ul>", "Two", "<ul><li>c</li></ul>"),
        ("<ul><li><pre>a</pre></li></ul>", "Two", "<ul><li><pre>c</pre></li></ul>"),
        ("<ul><li><pre>a</pre></li></ul>", "Two", "<pre>c<br><br>d</pre>"),
        ("\\[x\\] where \\(a\\)\\(b\\) grows", "Two", "\\[c<br>d\\]"),
        ("\\[x\\] where <code>$$</code> is it", "Two", "\\[c<br>d\\]"),
        ("One", "Two", "<b> Three</b>"),
        ("One", "Two", "&nbsp;&nbsp;Three"),
        ("<div>One</div>", "<div>Two</div>", "<div>Three</div>"),
        ("One<div>more</div>", "Two", "<div>Three</div>"),
        ("<b>One", "Two", "Three"),
    ];
    for (one, two, three) in cases {
        let here = library();
        here.import(&saying(10, [(1, one), (2, two), (3, three), (4, "Four")]), Again::Update);
        let whole = here.card().extra;
        for (modified, words) in [(20, [(1, one), (3, three)]), (30, [(1, one), (4, "Four")])] {
            here.import(&saying(modified, words), Again::Update);
            assert_eq!(here.card().extra, whole);
        }
    }
}

#[test]
fn words_joined_keep_what_a_list_or_code_holds() {
    let cases = [
        "<ul><li><p>One</p><p>More</p></li></ul>",
        "<ol><li><p>One</p><pre>a\n  b</pre></li><li><p>Two</p></li></ol>",
        "<ul><li><pre>a\n\nb</pre></li></ul>",
        "```<br>def f():<br><br>&nbsp;&nbsp;&nbsp;&nbsp;return 1",
    ];
    for two in cases {
        let (here, alone) = (library(), library());
        here.import(&saying(10, [(1, "First")]), Again::Update);
        for lib in [&here, &alone] {
            lib.import(&saying(20, [(2, two), (3, "Last")]), Again::Update);
        }
        assert_eq!(here.card().extra, format!("First\n\n{}", alone.card().extra));
    }
}

#[test]
fn words_that_differ_only_in_their_tags_come_in_once() {
    let here = library();
    let parts = [(1, "One"), (2, "One<br>"), (3, "<div>One</div>"), (4, "<b>One</b>")];
    for modified in [10, 20] {
        here.import(&saying(modified, parts), Again::Update);
        assert_eq!(here.card().extra, "One\n\n**One**");
    }
}

#[test]
fn a_picture_named_in_the_question_too_is_kept_in_both_places() {
    let here = library();
    let with = |modified, picture| {
        let header = "Seen as <img src=\"cell.png\"> above";
        Exported { picture, ..exported([headed(header, asked("a1-ao", 1, modified, 5))]) }
    };
    here.import(&with(10, true), Again::Update);
    let front = here.card().front;
    assert_eq!(front.matches("](media/").count(), 2, "{front}");
    here.import(&with(20, false), Again::Update);
    assert_eq!(here.card().front, front);
}

/// `extra`, or all of the text it keeps apart.
fn whole(here: &Here, extra: &str) -> String {
    let link = extra.split_once("[Show all](").and_then(|(_, rest)| rest.split_once(')')).unwrap().0;
    let path = here.lib.lock().unwrap().media_path(link.strip_prefix("media/").unwrap()).unwrap();
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn long_words_of_two_parts_are_both_kept() {
    let here = library();
    let [one, two]: [&'static str; 2] =
        ["one ", "two "].map(|word| -> &'static str { Box::leak(word.repeat(70_000).into_boxed_str()) });
    here.import(&saying(10, [(1, one)]), Again::Update);
    here.import(&saying(20, [(2, two)]), Again::Update);
    let extra = here.card().extra;
    assert_eq!(extra.matches("[Show all]").count(), 1);
    let all = whole(&here, &extra);
    assert_eq!(all, format!("{}\n\n{}", one.trim(), two.trim()));
    // Words past the opening are here too, so none come in twice.
    for again in [saying(20, [(2, two)]), saying(30, [(1, one)]), saying(40, [(3, one)])] {
        here.import(&again, Again::ReadAgain);
        assert_eq!(here.card().extra, extra);
    }
    here.import(&saying(50, [(4, "Four")]), Again::Update);
    assert_eq!(here.card().extra, format!("{extra}\n\nFour"));
}

#[test]
fn words_come_in_though_a_picture_in_them_cannot_be_told() {
    let here = library();
    here.import(&saying(10, [(1, "Seen in <img src=\"cell.png\"> stems")]), Again::Update);
    let extra = here.card().extra;
    let words = "Made of <img src=\"cell (1).png\"> cells<br><br>More of it";
    let second = |modified, picture| Exported { picture, ..saying(modified, [(2, words)]) };
    here.import(&second(5, false), Again::Update);
    assert_eq!(here.card().extra, format!("{extra}\n\nMade of ![](cell%20(1).png) cells\n\nMore of it"));
    // The picture found, its words are still said once.
    for _ in 0..2 {
        here.import(&second(20, true), Again::ReadAgain);
        let now = here.card().extra;
        assert_eq!(now.matches("](media/").count(), 2, "{now}");
        assert_eq!(now.matches("Made of").count(), 1, "{now}");
        assert!(now.starts_with(&extra) && now.ends_with("More of it"), "{now}");
    }
}

#[test]
fn copies_keep_their_answers_from_the_future_too() {
    let on = |header, number, modified| headed(header, asked("a1-ao", number, modified, 0));
    let first: [(Part, &[(i64, u32)]); 3] = [
        (on("X?", 1, 10), &[(2_001, 5_001)]),
        (on("X?", 2, 10), &[(2_002, 5_002)]),
        (on("Y?", 2, 10), &[(2_003, 5_003)]),
    ];
    let moved = [(on("Y?", 1, 20), first[0].1), first[1].clone(), first[2].clone()];
    let here = library();
    assert_eq!(here.answered(&first), (3, 3));
    assert_eq!(here.answered(&moved), (0, 0));
}

#[test]
fn a_file_kept_open_is_settled_each_time_from_what_it_says() {
    let known = |files: &[Exported]| {
        let here = library();
        for file in files {
            here.import(file, Again::Update);
        }
        here.lib.lock().unwrap().sources("anki:").unwrap()
    };
    let [x, y] = [headed("X?", asked("a1-ao", 1, 20, 5)), headed("Y?", asked("a1-ao", 2, 20, 6))];
    let one = known(&[exported([asked("a1-ao", 1, 10, 5), asked("a1-ao", 2, 10, 6)])]);
    let two = known(&[exported([x.clone(), y.clone()])]);
    let (read, _) = library().read(&exported([x, y]));
    let fresh = |known| {
        let mut package = read.clone();
        plan::Settling::default().settle(&mut package, known);
        (package.notes, package.cards)
    };
    let (mut kept, mut settling) = (read.clone(), plan::Settling::default());
    let none = HashMap::new();
    for known in [&one, &two, &one, &none, &two] {
        let was = (kept.notes.clone(), kept.cards.clone());
        let is_changed = settling.settle(&mut kept, known);
        let now = (kept.notes.clone(), kept.cards.clone());
        assert_eq!(now, fresh(known));
        assert_eq!(is_changed, now != was);
        assert!(!settling.settle(&mut kept, known));
    }
    assert_ne!(fresh(&one), fresh(&two));
}

#[test]
fn a_part_copied_past_any_real_file_still_matches_its_cards() {
    let remarks = |n: u32| -> &'static str { Box::leak(format!("Way {n}").into_boxed_str()) };
    let copies = (0..1_200).map(|n| Part { remarks: remarks(n), ..asked("a1-ao", 1, 10, i64::from(n)) });
    let all = exported(copies);
    let here = library();
    assert_eq!(here.import(&all, Again::Update).added, 1_200);
    let (plan, _) = here.plan(&all, Again::Update);
    assert_eq!((plan.progress.answers, plan.cards.len()), (0, 0));
}

/// `extra` with the pictures of these tests by their names, `<a>` to `<d>`.
fn named(extra: &str) -> String {
    let pictures = [("one", "<a>"), ("two", "<b>"), ("three", "<c>"), ("four", "<d>")];
    pictures.iter().fold(extra.to_owned(), |extra, (of, name)| {
        let link = stored_as(&[b"\x89PNG\r\n\x1a\n", of.as_bytes()].concat()).unwrap();
        extra.replace(&format!("![]({link})"), name).replace(&link, name)
    })
}

const A: &str = "<img src=\"a.png\">";
const B: &str = "<img src=\"b.png\">";
const STAIN: &str = "Stain <img src=\"a.png\"> under light";
const ACROSS: &str = "Cut across <img src=\"a.png\"> here";
const ALONG: &str = "Cut along <img src=\"a.png\"> there";

#[test]
fn a_picture_found_goes_only_where_its_own_name_is() {
    let here = library();
    let without = |lost, file| Exported { lost, ..file };
    here.import(&without(&["a.png"], saying(10, [(1, STAIN), (2, A)])), Again::Update);
    let lost = "Stain ![](a.png) under light\n\n![](a.png)";
    assert_eq!(here.card().extra, lost);
    here.import(&without(&["a.png"], saying(20, [(3, B)])), Again::Update);
    assert_eq!(named(&here.card().extra), format!("{lost}\n\n<b>"));
    here.import(&saying(30, [(1, STAIN)]), Again::Update);
    assert_eq!(named(&here.card().extra), "Stain <a> under light\n\n<a>\n\n<b>");
    // Two found at once, each where it is named.
    let here = library();
    here.import(&without(&["a.png", "b.png"], saying(10, [(1, A), (2, B)])), Again::Update);
    here.import(&saying(20, [(2, B), (1, A), (3, "Three")]), Again::ReadAgain);
    assert_eq!(named(&here.card().extra), "<a>\n\n<b>\n\nThree");
}

#[test]
fn words_with_a_picture_are_said_once_whichever_files_hold_it() {
    let here = library();
    let bare = |file| Exported { picture: false, ..file };
    here.import(&saying(10, [(1, ACROSS)]), Again::Update);
    for (file, extra) in [
        (bare(saying(10, [(1, ACROSS), (2, ALONG)])), "Cut across <a> here\n\nCut along ![](a.png) there"),
        (
            bare(saying(10, [(1, ACROSS), (2, ALONG), (3, "Three")])),
            "Cut across <a> here\n\nCut along ![](a.png) there\n\nThree",
        ),
        (saying(20, [(1, ACROSS), (2, ALONG)]), "Cut across <a> here\n\nCut along <a> there\n\nThree"),
    ] {
        here.import(&file, Again::Update);
        assert_eq!(named(&here.card().extra), extra);
    }
}

#[test]
fn a_picture_found_is_put_right_in_words_kept_apart() {
    let here = library();
    let long: &'static str =
        Box::leak(format!("{}<br><br>{ACROSS}<br><br>End", "word ".repeat(60_000)).into_boxed_str());
    here.import(&saying(10, [(2, "Two")]), Again::Update);
    here.import(&Exported { lost: &["a.png"], ..saying(20, [(1, long)]) }, Again::Update);
    assert!(whole(&here, &here.card().extra).contains("Cut across ![](a.png) here"));
    for _ in 0..2 {
        here.import(&saying(30, [(1, long)]), Again::ReadAgain);
        let extra = here.card().extra;
        assert!(extra.ends_with(')'), "{extra:.300}");
        let all = named(&whole(&here, &extra));
        assert!(all.ends_with("\n\nCut across <a> here\n\nEnd"), "{}", &all[all.len() - 200..]);
    }
}

#[test]
fn a_joined_card_that_gains_nothing_says_nothing_is_put_back() {
    let here = library();
    here.import(&saying(10, [(1, STAIN), (2, "Two")]), Again::Update);
    let deck = here.card().deck;
    here.lib.lock().unwrap().set_archived(EntityRef::Deck(deck), true).unwrap();
    let back = |file: &Exported| {
        let (plan, files) = here.plan(file, Again::ReadAgain);
        puts_back(&plan, || Some(files), &mut HashMap::new(), &here.lib.lock().unwrap()).unwrap().len()
    };
    let (same, more) = (saying(10, [(1, STAIN)]), saying(10, [(1, ALONG)]));
    assert_eq!((back(&same), back(&more)), (0, 1));
    assert_eq!(here.import(&same, Again::ReadAgain).updated, 0);
    assert_eq!(here.import(&more, Again::ReadAgain).updated, 1);
}

#[test]
fn a_lost_picture_is_never_shown_as_another_part_s() {
    const LEAF: &str = "Leaf: <img src=\"c.png\"> not <img src=\"a.png\">";
    const STEM: &str = "Stem: <img src=\"d(.png\"> not <img src=\"b.png\">";
    let here = library();
    here.import(&saying(10, [(1, LEAF), (2, STEM), (3, "Three")]), Again::Update);
    let extra = here.card().extra;
    assert_eq!(named(&extra), "Leaf: <c> not <a>\n\nStem: <d> not <b>\n\nThree");
    let lost = |file| Exported { lost: &["a.png"], ..file };
    here.import(&lost(saying(20, [(1, LEAF), (3, "Three")])), Again::Update);
    assert_eq!(here.card().extra, extra);
    // One of a new part, with words much like those here.
    let here = library();
    here.import(&saying(10, [(2, "Seen in <img src=\"b.png\">")]), Again::Update);
    here.import(&lost(saying(20, [(3, "Seen in <img src=\"a.png\"> today")])), Again::Update);
    assert_eq!(named(&here.card().extra), "Seen in <b>\n\nSeen in ![](a.png) today");
}

#[test]
fn a_picture_is_known_whatever_its_label_or_name() {
    for words in [
        "Seen <img src=\"c.png\" alt=\"Fig [1]\"> here",
        "Seen <img src=\"c.png\" alt=\"Fig ]1\"> here",
        "Seen <img src=\"d(.png\"> here",
        "Seen <img src=\"cell (1).png\"> here",
        "Seen <img src=\"d(.png\"> \"as seen\"",
        "Seen <img src=\"c.png\" title=\"A leaf\"> \"as seen\"",
        "Seen <img src=\"c.png\" alt=\"a [b](c) d\"> here",
        "<a href=\"https://example.org/leaf\"><img src=\"c.png\"></a> here",
    ] {
        let here = library();
        here.import(&saying(10, [(1, words), (3, "Three")]), Again::Update);
        let extra = here.card().extra;
        let lost = &["c.png", "d(.png", "cell (1).png"];
        here.import(&Exported { lost, ..saying(10, [(1, words), (2, "Two")]) }, Again::Update);
        assert_eq!(here.card().extra, format!("{extra}\n\nTwo"), "{words}");
    }
}

#[test]
fn a_wrong_guess_at_a_lost_picture_is_put_right_once_it_is_found() {
    let (c, d) = ((1, "Seen in <img src=\"c.png\">"), (2, "Seen in <img src=\"d(.png\">"));
    let here = library();
    here.import(&saying(10, [d, (3, "Three")]), Again::Update);
    here.import(&Exported { lost: &["c.png", "d(.png"], ..saying(10, [c, d]) }, Again::Update);
    for _ in 0..2 {
        here.import(&saying(20, [c, d]), Again::ReadAgain);
        assert_eq!(named(&here.card().extra), "Seen in <d>\n\nThree\n\nSeen in <c>");
    }
}

#[test]
fn a_question_s_lost_picture_is_never_one_told_with_the_answer() {
    let asking = |modified, header, parts: [(u32, &'static str); 2]| {
        let mut file = saying(modified, parts);
        file.parts.iter_mut().for_each(|part| part.header = header);
        file
    };
    for (header, front) in [
        ("Which part? <img src=\"b.png\">", "Which part? ![](b.png)"),
        ("Seen in <img src=\"b.png\">", "Seen in ![](b.png)"),
    ] {
        let words = "Seen in <img src=\"c.png\">";
        let here = library();
        here.import(&asking(10, "Which part?", [(1, words), (3, "Three")]), Again::Update);
        let newer = Exported { lost: &["b.png"], ..asking(20, header, [(1, words), (2, "Two")]) };
        let summary = here.import(&newer, Again::Update);
        assert_eq!((summary.updated, summary.skipped), (1, vec![]), "{header}");
        assert_eq!(here.asks().len(), 3, "{header}");
        assert!(here.card().front.starts_with(front), "{}", here.card().front);
    }
}

#[test]
fn a_picture_a_part_shows_twice_is_shown_twice_once_found() {
    let words = "Before<br><br><img src=\"c.png\"><br><br>After<br><br><img src=\"c.png\"><br><br>End";
    let here = library();
    here.import(&saying(10, [(3, "Three")]), Again::Update);
    here.import(&Exported { lost: &["c.png"], ..saying(20, [(1, words)]) }, Again::Update);
    for _ in 0..2 {
        here.import(&saying(30, [(1, words)]), Again::ReadAgain);
        assert_eq!(named(&here.card().extra), "Three\n\nBefore\n\n<c>\n\nAfter\n\n<c>\n\nEnd");
    }
}

#[test]
fn words_full_of_open_brackets_are_joined_at_once() {
    let many = |name: &str| -> &'static str {
        Box::leak(format!("<img src=\"{name}(b\">").repeat(12_000).into_boxed_str())
    };
    let here = library();
    here.import(&saying(10, [(1, many("a"))]), Again::Update);
    let started = std::time::Instant::now();
    here.import(&saying(20, [(2, many("c"))]), Again::Update);
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
}

#[test]
fn a_question_keeps_its_picture_though_the_answer_names_it_too() {
    const ASKS: &str = "Which part? <img src=\"b.png\">";
    for first in [Again::Update, Again::AddNewOnly] {
        let here = library();
        here.import(&exported([headed(ASKS, asked("a1-ao", 1, 10, 5))]), Again::Update);
        let named_twice = |modified| Exported {
            picture: false,
            ..exported([Part {
                remarks: "Seen in <img src=\"b.png\"> now",
                ..headed(ASKS, asked("a1-ao", 2, modified, 6))
            }])
        };
        here.import(&named_twice(20), first);
        for again in [Again::ReadAgain, Again::Update, Again::Replace] {
            here.import(&named_twice(30), again);
            let front = named(&here.card().front);
            assert!(front.starts_with("Which part? <b>\n"), "{first:?} {again:?}: {front}");
        }
    }
}
