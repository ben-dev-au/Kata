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
        let number = |key: PromptKey| match key {
            PromptKey::Cloze(n) => n.get(),
            _ => 0,
        };
        self.card().prompts.into_iter().map(|(key, p)| (number(key), p.reps)).collect()
    }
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
