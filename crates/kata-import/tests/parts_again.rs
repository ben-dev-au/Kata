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
use kata_core::ids::PromptKey;
use kata_core::store::{CardDetail, Library};
use kata_import::apply::{ImportSummary, apply, puts_back};
use kata_import::plan::{self, Again, CardState, Choices, ImportPlan, SkipWhy};
use kata_import::{Limits, PackageFiles, anki};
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
}

fn exported(parts: impl IntoIterator<Item = Part>) -> Exported {
    Exported { parts: parts.into_iter().collect(), picture: true }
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
    fn plan(&self, from: &Exported, again: Again) -> (ImportPlan, PackageFiles) {
        let mut media: Vec<(String, Vec<u8>)> = ["a1-ao", "a1-oa"]
            .map(|set| {
                let shapes: String = (1..=4).map(|n| rect(&format!("{set}-{n}"), n * 40)).collect();
                (format!("{set}-O.svg"), file(&shapes).into_bytes())
            })
            .to_vec();
        if from.picture {
            for name in [CELL, "cell (1).png"] {
                media.push((name.into(), b"\x89PNG\r\n\x1a\nmade up".to_vec()));
            }
        }
        let media: Vec<(&str, Vec<u8>)> = media.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        let bytes = bytes_of("Image Occlusion Enhanced", &from.parts, &media, 1);
        let path = write(self.dir.path(), "made-up.apkg", &bytes);
        let scratch = self.dir.path().join("scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        let package = anki::read(&path, &Limits::DEFAULT, &scratch).unwrap();
        let known = self.lib.lock().unwrap().sources("anki:").unwrap();
        let plan = plan::build(&package, &known, Choices::from(again), NOW);
        (plan, open(&path))
    }

    fn import(&self, from: &Exported, again: Again) -> ImportSummary {
        let (plan, mut files) = self.plan(from, again);
        apply(&plan, Some(&mut files), &self.lib, &|_| {}, &AtomicBool::new(false)).unwrap()
    }

    fn card(&self) -> CardDetail {
        let lib = self.lib.lock().unwrap();
        let sources = lib.sources("anki:").unwrap();
        assert_eq!(sources.len(), 1, "one card for the picture");
        lib.card(sources.into_values().next().unwrap().card).unwrap().unwrap()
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
    {
        let mut lib = here.lib.lock().unwrap();
        let card = lib.sources("anki:").unwrap()["anki:ioe:a1-ao-2"].card;
        lib.delete(EntityRef::Card(card)).unwrap();
    }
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
    let counts = |cards: &[(String, Vec<(u16, u32)>)]| -> Vec<Vec<(u16, u32)>> {
        cards.iter().map(|(_, asks)| asks.clone()).collect()
    };
    assert_eq!(counts(&cards), [vec![(1, 1), (2, 1)], vec![(1, 1)]]);
    assert_eq!(counts(&here.questions()), [vec![(1, 1), (2, 1)], vec![(1, 2)]]);
}
