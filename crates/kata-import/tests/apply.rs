// SPDX-License-Identifier: AGPL-3.0-or-later
//! Applying a plan: whole batches of 500, each storing its images first,
//! the library held one batch at a time, and Stop between batches.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{basic_package, basic_package_answered, fixture, numbered, read, write};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, EntityRef, SourceMark};
use kata_core::store::{Library, SourceState};
use kata_import::apply::{ImportSummary, LibraryAccess, Progress, Stage, apply, puts_back};
use kata_import::plan::{self, Again, Choices, ImportPlan, RowChoice, SkipWhy, Why};
use kata_import::{Limits, PackageFiles, anki};

/// 1 March 2027, after every answer in the fixtures.
const NOW: i64 = 1_803_945_600_000;

fn library(dir: &Path) -> Mutex<Library> {
    Mutex::new(Library::open(&dir.join("library.kata"), Box::new(ManualClock::new(NOW))).unwrap())
}

fn known(lib: &Mutex<Library>) -> HashMap<String, SourceState> {
    lib.lock().unwrap().sources("anki:").unwrap()
}

/// Every live card in the library, whatever its source: each deck's own.
fn cards_in(lib: &Mutex<Library>) -> u32 {
    lib.lock().unwrap().decks(&Day::utc(NOW)).unwrap().iter().map(|d| d.total).sum()
}

/// A package written to `dir`, read, and opened for its media.
fn package(dir: &Path, bytes: &[u8]) -> (kata_import::Package, PackageFiles) {
    let path = write(dir, "made-up.apkg", bytes);
    let scratch = dir.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    (
        anki::read(&path, &Limits::DEFAULT, &scratch).unwrap(),
        PackageFiles::open(&path, &Limits::DEFAULT).unwrap(),
    )
}

/// Applies `plan`, setting Stop once `stop_after` cards are written.
fn run(
    plan: &ImportPlan,
    files: Option<&mut PackageFiles>,
    lib: &Mutex<Library>,
    stop_after: Option<u32>,
) -> ImportSummary {
    let stop = AtomicBool::new(false);
    let progress = |p: Progress| {
        if p.stage == Stage::Cards && stop_after.is_some_and(|n| p.done >= n) {
            stop.store(true, Ordering::SeqCst);
        }
    };
    apply(plan, files, lib, &progress, &stop).unwrap()
}

#[test]
fn the_modern_fixture_imports() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let package = read("sample-modern.apkg");
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let mut files = PackageFiles::open(&fixture("sample-modern.apkg"), &Limits::DEFAULT).unwrap();
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!((summary.added, summary.updated, summary.stopped_at), (281, 0, None));
    assert_eq!(cards_in(&lib), 281);

    // Every graded answer came in, counted from the package.
    let answers = package.reviews.len();
    assert_eq!(summary.answers as usize, answers);
    let guard = lib.lock().unwrap();
    let reps: u32 = guard
        .sources("anki:")
        .unwrap()
        .values()
        .map(|s| guard.card(s.card).unwrap().unwrap().prompts.iter().map(|(_, p)| p.reps).sum::<u32>())
        .sum();
    assert_eq!(reps as usize, answers, "the library folded every answer");

    // The images are stored and linked; the sounds and the missing image are listed.
    let linked: Vec<String> = guard
        .sources("anki:")
        .unwrap()
        .values()
        .map(|s| guard.card(s.card).unwrap().unwrap())
        .flat_map(|c| [c.front, c.back, c.extra])
        .filter_map(|f| f.split("](media/").nth(1).map(|rest| rest[..rest.find(')').unwrap()].to_string()))
        .collect();
    assert_eq!(linked.len(), 2, "{linked:?}");
    assert!(linked.iter().all(|link| guard.media_path(link).is_some()), "the images are stored");
    let why = |w| summary.not_kept.iter().filter(|(_, x)| *x == w).count();
    assert_eq!((why(Why::Sound), why(Why::Missing)), (2, 1));
}

#[test]
fn a_stop_between_batches_leaves_whole_batches() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_200)));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let summary = run(&plan, Some(&mut files), &lib, Some(1));
    assert_eq!((summary.added, summary.stopped_at), (500, Some(500)));
    assert_eq!(cards_in(&lib), 500);
    assert_eq!(summary.answers, 500, "each card came with its answer");
}

/// Everything in a file going to one new collection.
fn into_one() -> Choices {
    let row = RowChoice {
        collection: Some(kata_core::store::ImportCollection::New("One".into())),
        ..RowChoice::default()
    };
    Choices { decks: BTreeMap::from([(Vec::new(), row)]), ..Choices::default() }
}

fn decks_in(lib: &Mutex<Library>) -> usize {
    lib.lock().unwrap().decks(&kata_core::day::Day::utc(NOW)).unwrap().len()
}

#[test]
fn importing_again_after_a_stop_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_200)));
    run(&plan::build(&package, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, Some(1));
    let plan = plan::build(&package, &known(&lib), Again::AddNewOnly, NOW);
    assert_eq!(plan.cards.len(), 700);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!((summary.added, summary.stopped_at), (700, None));
    assert_eq!(cards_in(&lib), 1_200, "no card twice");
    assert_eq!(known(&lib).len(), 1_200);
    assert_eq!(decks_in(&lib), 1, "the rest join the same deck");
}

/// The answers in the library that aren't undone.
fn answers_counted(dir: &Path) -> i64 {
    let conn = rusqlite::Connection::open(dir.join("library.kata")).unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM reviews r
         WHERE NOT EXISTS (SELECT 1 FROM retracted t WHERE t.device = r.device AND t.seq = r.seq)",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

/// Decision 149, through the planner: a file imported again after a
/// rewind past the import that brought its later answers brings them back,
/// counts them in the preview, and never doubles them.
#[test]
fn importing_again_after_a_rewind_brings_its_answers_back() {
    const HOUR_MS: i64 = 3_600_000;
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(NOW);
    let lib = Mutex::new(Library::open(&dir.path().join("library.kata"), Box::new(clock.clone())).unwrap());
    let (once, _) = package(dir.path(), &basic_package_answered(&numbered(2), 1));
    run(&plan::build(&once, &HashMap::new(), Again::Update, NOW), None, &lib, None);
    clock.set(NOW + HOUR_MS);
    let point = lib.lock().unwrap().rewind_points().unwrap()[0].key.clone();
    clock.set(NOW + 2 * HOUR_MS);
    let (twice, _) = package(dir.path(), &basic_package_answered(&numbered(2), 2));
    let summary = run(&plan::build(&twice, &known(&lib), Again::Update, NOW + 2 * HOUR_MS), None, &lib, None);
    assert_eq!((summary.answers, answers_counted(dir.path())), (2, 4));
    clock.set(NOW + 3 * HOUR_MS);
    lib.lock().unwrap().rewind(&point, &|_, _| {}).unwrap();
    assert_eq!(answers_counted(dir.path()), 2, "the rewind undoes the second answers");
    clock.set(NOW + 4 * HOUR_MS);
    let plan = plan::build(&twice, &known(&lib), Again::Update, NOW + 4 * HOUR_MS);
    assert_eq!(plan.again.as_ref().map(|a| a.new_answers), Some(2), "the preview counts them");
    let summary = run(&plan, None, &lib, None);
    assert_eq!((summary.answers, answers_counted(dir.path())), (2, 4), "importing again brings them back");
    clock.set(NOW + 5 * HOUR_MS);
    let plan = plan::build(&twice, &known(&lib), Again::Update, NOW + 5 * HOUR_MS);
    assert_eq!(plan.again.as_ref().map(|a| a.new_answers), Some(0));
    let summary = run(&plan, None, &lib, None);
    assert_eq!((summary.answers, answers_counted(dir.path())), (0, 4), "and never doubles them");
}

#[test]
fn importing_twice_with_add_new_only_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let package = read("sample-modern.apkg");
    let mut files = PackageFiles::open(&fixture("sample-modern.apkg"), &Limits::DEFAULT).unwrap();
    run(&plan::build(&package, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, None);
    let plan = plan::build(&package, &known(&lib), Again::AddNewOnly, NOW);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!((summary.added, summary.updated, summary.answers), (0, 0, 0));
    assert_eq!(cards_in(&lib), 281);
}

#[test]
fn progress_reaches_the_total() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_200)));
    let plan = plan::build(&package, &HashMap::new(), into_one(), NOW);
    let seen = Mutex::new(Vec::new());
    let stop = AtomicBool::new(false);
    apply(&plan, Some(&mut files), &lib, &|p| seen.lock().unwrap().push(p), &stop).unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(seen.windows(2).all(|w| w[0].done <= w[1].done), "{seen:?}");
    assert!(seen.iter().all(|p| p.total == 1_200));
    let cards: Vec<u32> = seen.iter().filter(|p| p.stage == Stage::Cards).map(|p| p.done).collect();
    assert_eq!(cards, [500, 1_000, 1_200]);
    let lib = lib.lock().unwrap();
    assert_eq!(lib.collections().unwrap().len(), 1, "later batches join the first's collection");
}

/// A library that records how many cards each hold of it wrote.
struct Watched {
    lib: Mutex<Library>,
    grew: Mutex<Vec<usize>>,
}

impl LibraryAccess for Watched {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        let mut lib = self.lib.lock().unwrap();
        let before = lib.sources("anki:")?.len();
        let out = f(&mut lib);
        let after = lib.sources("anki:")?.len();
        self.grew.lock().unwrap().push(after - before);
        out
    }
}

#[test]
fn the_app_stays_usable_during_an_import() {
    let dir = tempfile::tempdir().unwrap();
    let watched = Watched { lib: library(dir.path()), grew: Mutex::new(Vec::new()) };
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_200)));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let stop = AtomicBool::new(false);
    let mut free = 0;
    // Between batches the library is free for anything else that reads it.
    let progress = |_: Progress| {
        assert!(watched.lib.try_lock().is_ok(), "the import holds the library between batches");
    };
    apply(&plan, Some(&mut files), &watched, &progress, &stop).unwrap();
    for grew in watched.grew.lock().unwrap().iter() {
        assert!(*grew <= 500, "one hold wrote {grew} cards");
        free += 1;
    }
    assert!(free >= 3, "three batches, each its own hold");
}

#[test]
fn a_field_over_256_kb_is_kept_as_a_text_file() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let long = (0..6_000).fold(String::new(), |mut s, i| {
        let _ = write!(s, "<div>Paragraph {i} of a very long answer, kept whole.</div>");
        s
    });
    let notes = vec![("a long one".to_string(), long)];
    let (package, mut files) = package(dir.path(), &basic_package(&notes));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!(summary.added, 1);
    let guard = lib.lock().unwrap();
    let card = guard.card(guard.sources("anki:").unwrap()["anki:g1"].card).unwrap().unwrap();
    assert!(card.back.len() < 4_000, "the field keeps its opening: {} bytes", card.back.len());
    assert!(card.back.starts_with("Paragraph 0 of a very long answer"), "{}", &card.back[..80]);
    let link = card.back.rsplit("[Show all](").next().unwrap().trim_end_matches(')');
    assert!(link.starts_with("media/") && Path::new(link).extension().is_some_and(|e| e == "txt"), "{link}");
    let text = std::fs::read_to_string(guard.media_path(link.trim_start_matches("media/")).unwrap()).unwrap();
    assert!(text.contains("Paragraph 5999 of a very long answer"));
}

#[test]
fn an_image_written_into_a_field_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    // A PNG's signature and a few bytes: enough for the store to know it.
    let png =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let notes = vec![(format!("<img src=\"data:image/png;base64,{png}\"> a dot"), "one pixel".to_string())];
    let (package, mut files) = package(dir.path(), &basic_package(&notes));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    run(&plan, Some(&mut files), &lib, None);
    let guard = lib.lock().unwrap();
    let card = guard.card(guard.sources("anki:").unwrap()["anki:g1"].card).unwrap().unwrap();
    assert!(card.front.starts_with("![](media/") && card.front.contains(".png)"), "{}", card.front);
    assert!(!card.front.contains("inline:"));
}

#[test]
fn a_cloze_too_large_to_cut_is_skipped_and_listed() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let text = format!("{{{{c1::start}}}} {} {{{{c2::end}}}}", "word ".repeat(60 * 1024));
    let bytes = common::legacy_with(move |c| {
        c.execute_batch(common::LEGACY_SCHEMA).unwrap();
        c.execute_batch(
            "UPDATE col SET models = '{\"9\": {\"id\": 9, \"name\": \"Cloze\", \"type\": 1, \"css\": \"\",
                 \"flds\": [{\"name\": \"Text\", \"ord\": 0}, {\"name\": \"Back Extra\", \"ord\": 1}],
                 \"tmpls\": [{\"name\": \"Cloze\", \"ord\": 0, \"qfmt\": \"{{cloze:Text}}\", \"afmt\": \"{{cloze:Text}}\"}]}}';
             INSERT INTO cards VALUES (10, 1, 1, 0, 0, 0);
             INSERT INTO cards VALUES (11, 1, 1, 1, 0, 0);",
        )
        .unwrap();
        c.execute("INSERT INTO notes VALUES (1, 'g1', 9, 5, '', ?1 || char(31) || '')", [text]).unwrap();
    });
    let (package, mut files) = package(dir.path(), &bytes);
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    assert_eq!(plan.cards.len(), 1);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!(summary.added, 0);
    assert_eq!(summary.skipped, [(SkipWhy::TooLarge, 1)], "cutting it would strand a cloze and its answers");
    assert_eq!(cards_in(&lib), 0);
}

#[test]
fn a_field_too_large_to_keep_is_skipped_and_the_rest_come_in() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    // 12 MB of asterisks, each escaped: 24 MB of Markdown, past what a text file holds.
    let stars = "*".repeat(12 << 20);
    let source = kata_import::text::TextSource {
        source: "Text",
        name: "made-up".into(),
        rows: vec![vec!["stars".into(), stars], vec!["chat".into(), "cat".into()]],
        separator: Some(kata_import::text::Separator::Tab),
        header: false,
        html: None,
    };
    let roles = [kata_import::text::Role::Front, kata_import::text::Role::Back];
    let plan =
        plan::build_text(&source, &roles, kata_core::model::CardKind::Basic, &HashMap::new(), Again::Update);
    assert!(plan.cards[0].card.new.back.len() > kata_core::store::MEDIA_BYTES);
    let summary = run(&plan, None, &lib, None);
    assert_eq!((summary.added, summary.skipped), (1, vec![(SkipWhy::TooLarge, 1)]));
    assert_eq!(cards_in(&lib), 1);
}

/// A package whose one note shows a picture and holds a long text, with
/// the picture's bytes or without them.
fn pictured(with_media: bool) -> Vec<u8> {
    let long = "A long line of made-up words. ".repeat(10_000);
    let notes =
        [("a cell <img src=\"cell.png\">".to_string(), long), ("two".to_string(), "deux".to_string())];
    let bytes = basic_package(&notes);
    if !with_media {
        return bytes;
    }
    let png = b"\x89PNG\r\n\x1a\nmade-up".to_vec();
    common::with_media_list(&bytes, br#"{"0":"cell.png"}"#.to_vec(), vec![common::Entry::stored("0", png)])
}

/// The first note's card as it is in the library.
fn first(lib: &Mutex<Library>) -> kata_core::store::CardDetail {
    let card = known(lib)["anki:g1"].card;
    lib.lock().unwrap().card(card).unwrap().unwrap()
}

#[test]
fn reading_again_a_file_without_its_pictures_keeps_the_ones_here() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (whole, mut files) = package(dir.path(), &pictured(true));
    run(&plan::build(&whole, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, None);
    let before = first(&lib);
    assert!(before.front.contains("](media/"), "{}", before.front);

    let (bare, mut files) = package(dir.path(), &pictured(false));
    let plan = plan::build(&bare, &known(&lib), Again::ReadAgain, NOW);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!(first(&lib).front, before.front);
    assert_eq!(summary.updated, 0);

    // A card brought in without its picture gets it from a file that has it.
    let other = tempfile::tempdir().unwrap();
    let lib = library(other.path());
    run(&plan::build(&bare, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, None);
    assert!(!first(&lib).front.contains("](media/"));
    let (whole, mut files) = package(dir.path(), &pictured(true));
    let plan = plan::build(&whole, &known(&lib), Again::ReadAgain, NOW);
    assert_eq!(run(&plan, Some(&mut files), &lib, None).updated, 1);
    assert_eq!(first(&lib).front, before.front);
}

#[test]
fn reading_again_says_it_restores_only_what_it_writes_to() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (whole, mut files) = package(dir.path(), &pictured(true));
    run(&plan::build(&whole, &HashMap::new(), into_one(), NOW), Some(&mut files), &lib, None);
    let collection = lib.lock().unwrap().collections().unwrap()[0].id;
    let archive = |lib: &Mutex<Library>| {
        lib.lock().unwrap().set_archived(EntityRef::Collection(collection), true).unwrap();
    };
    archive(&lib);
    // Its picture and its long text are stored apart, and are the same.
    let plan = plan::build(&whole, &known(&lib), Again::ReadAgain, NOW);
    assert_eq!(plan.cards.len(), 2);
    assert_eq!(puts_back(&plan, || None, &mut HashMap::new(), &lib.lock().unwrap()).unwrap(), []);
    assert_eq!(run(&plan, Some(&mut files), &lib, None).updated, 0);

    // A card read badly before is written again, and says so first.
    let mut badly = plan::build(&whole, &known(&lib), Again::ReadAgain, NOW);
    badly.cards[0].card.new.front = "run together ![](cell.png)".into();
    assert_eq!(puts_back(&badly, || None, &mut HashMap::new(), &lib.lock().unwrap()).unwrap().len(), 1);
    run(&badly, Some(&mut files), &lib, None);
    archive(&lib);
    let plan = plan::build(&whole, &known(&lib), Again::ReadAgain, NOW);
    assert_eq!(puts_back(&plan, || None, &mut HashMap::new(), &lib.lock().unwrap()).unwrap().len(), 1);
    assert_eq!(run(&plan, Some(&mut files), &lib, None).updated, 1);
}

#[test]
fn a_drawing_comes_in_cleaned_and_a_broken_one_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let written = "data:image/svg+xml,%3Csvg%3E%3Ccircle r='1'/%3E%3C/svg%3E";
    let front = format!("<img src=\"cell.svg\"> <img src=\"torn.svg\"> <img src=\"{written}\">");
    let bytes = common::with_media_list(
        &basic_package(&[(front, "x".to_string())]),
        br#"{"0":"cell.svg","1":"torn.svg"}"#.to_vec(),
        vec![
            common::Entry::stored("0", b"<svg><script>alert(1)</script><rect/></svg>".to_vec()),
            common::Entry::stored("1", b"<svg><rect>".to_vec()),
        ],
    );
    let (package, mut files) = package(dir.path(), &bytes);
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!(summary.not_kept, [("torn.svg".to_string(), Why::NotAnImage)]);
    let front = first(&lib).front;
    let kept: Vec<String> = front
        .split("](media/")
        .skip(1)
        .map(|rest| {
            let path = lib.lock().unwrap().media_path(&rest[..rest.find(')').unwrap()]).unwrap();
            std::fs::read_to_string(path).unwrap()
        })
        .collect();
    assert_eq!(kept.len(), 2, "{front}");
    assert!(kept[0].ends_with("><rect/></svg>") && kept[1].ends_with("><circle r=\"1\"/></svg>"), "{kept:?}");
}

const CELL: &[u8] = b"\x89PNG\r\n\x1a\nmade-up cell";
const LEAF: &[u8] = b"\x89PNG\r\n\x1a\nmade-up leaf";

/// A package of one note, changed at `modified`, with the files given.
fn note(front: &str, back: &str, modified: i64, media: &[(&str, &[u8])]) -> Vec<u8> {
    note_after("", front, back, modified, media)
}

/// [`note`], in a collection changed by `sql` first.
fn note_after(sql: &str, front: &str, back: &str, modified: i64, media: &[(&str, &[u8])]) -> Vec<u8> {
    let bytes = common::legacy_with(|c| {
        c.execute_batch(common::LEGACY_SCHEMA).unwrap();
        c.execute_batch(sql).unwrap();
        c.execute(
            "INSERT INTO notes VALUES (1, 'g1', 7, ?1, '', ?2 || char(31) || ?3)",
            (modified, front, back),
        )
        .unwrap();
        c.execute("INSERT INTO cards VALUES (1, 1, 1, 0, 0, 0)", []).unwrap();
    });
    let names: serde_json::Map<String, serde_json::Value> =
        media.iter().enumerate().map(|(i, (name, _))| (i.to_string(), (*name).into())).collect();
    let entries =
        media.iter().enumerate().map(|(i, (_, data))| common::Entry::stored(&i.to_string(), data.to_vec()));
    common::with_media_list(&bytes, serde_json::to_vec(&names).unwrap(), entries.collect())
}

/// Imports `before`, then `after` as `choices` say: the card each time, and
/// how many the second said it would restore and did update.
fn twice(
    before: &[u8],
    after: &[u8],
    choices: plan::Choices,
) -> (kata_core::store::CardDetail, kata_core::store::CardDetail, usize, u32) {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package_one, mut files) = package(dir.path(), before);
    run(&plan::build(&package_one, &HashMap::new(), into_one(), NOW), Some(&mut files), &lib, None);
    let was = first(&lib);
    let collection = lib.lock().unwrap().collections().unwrap()[0].id;
    lib.lock().unwrap().set_archived(EntityRef::Collection(collection), true).unwrap();
    let (package_two, mut files) = package(dir.path(), after);
    let plan = plan::build(&package_two, &known(&lib), choices, NOW);
    let mut names = HashMap::new();
    let open = || PackageFiles::open(&dir.path().join("made-up.apkg"), &Limits::DEFAULT).ok();
    let says = puts_back(&plan, open, &mut names, &lib.lock().unwrap()).unwrap().len();
    // Asked again, it reads no picture twice and says the same.
    let known = names.clone();
    assert_eq!(puts_back(&plan, || None, &mut names, &lib.lock().unwrap()).unwrap().len(), says);
    assert_eq!(names, known);
    let updated = run(&plan, Some(&mut files), &lib, None).updated;
    (was, first(&lib), says, updated)
}

/// An answer after a list is written as HTML, its picture too: it is found there
/// as it is in Markdown, whatever is in its name.
#[test]
fn a_typed_card_keeps_a_picture_among_its_answers() {
    const CLOZE: &str = r#"UPDATE col SET models = replace(replace(replace(models,
        '"type": 0', '"type": 1'), '{{Front}}', '{{cloze:Front}}'), '{{Back}}', '{{cloze:Front}}<br>{{Back}}')"#;
    let of = |name: &str, modified: i64, media: &[(&str, &[u8])]| {
        let front = format!(
            "<table><tr><td colspan=\"2\">{{{{c1::<ul><li>heat</li></ul>}}}}</td></tr></table>\
             <div>{{{{c2::see <img src=\"{name}\">}}}}</div>"
        );
        note_after(CLOZE, &front, "b", modified, media)
    };
    for name in ["cell.png", "Bell's cell.png", "a&b.png"] {
        for again in [Again::Update, Again::ReadAgain, Again::Replace] {
            let choices = |again: Again| {
                let mut choices: Choices = again.into();
                let kind = Some(kata_core::model::CardKind::Typed);
                choices.types.insert("7".into(), plan::TypeChoice { kind, out: false });
                choices
            };
            let dir = tempfile::tempdir().unwrap();
            let lib = library(dir.path());
            let (one, mut files) = package(dir.path(), &of(name, 5, &[(name, CELL)]));
            run(
                &plan::build(&one, &HashMap::new(), choices(Again::Update), NOW),
                Some(&mut files),
                &lib,
                None,
            );
            let was = first(&lib).back;
            assert!(was.contains("<img src=\"media/"), "{name}: {was}");
            let (two, mut files) = package(dir.path(), &of(name, 6, &[]));
            run(&plan::build(&two, &known(&lib), choices(again), NOW), Some(&mut files), &lib, None);
            assert_eq!(first(&lib).back, was, "{name} {again:?}");
        }
    }
}

#[test]
fn a_changed_note_without_its_picture_changes_and_keeps_the_one_here() {
    let img = "a cell <img src=\"cell.png\">";
    let whole = note(img, "b", 5, &[("cell.png", CELL)]);
    for again in [Again::Update, Again::ReadAgain] {
        let (was, now, says, updated) = twice(&whole, &note(img, "new words", 6, &[]), again.into());
        assert!(was.front.contains("](media/"));
        assert_eq!((now.front, now.back.as_str()), (was.front, "new words"));
        assert_eq!((says, updated), (1, 1));
    }
    // So does one given a tag, or another kind, in the table.
    let mut choices: plan::Choices = Again::ReadAgain.into();
    let row = plan::RowChoice {
        kind: Some(kata_core::model::CardKind::Reversed),
        tags: BTreeMap::from([("exam".to_string(), plan::TagChoice::Add)]),
        ..Default::default()
    };
    choices.decks.insert(vec![], row);
    let (was, now, _, updated) = twice(&whole, &note(img, "b", 5, &[]), choices);
    assert_eq!((now.front, now.tags, updated), (was.front, vec!["exam".to_string()], 1));
    assert_eq!(now.kind, kata_core::model::CardKind::Reversed);
}

#[test]
fn each_missing_picture_keeps_its_own_place() {
    let two = "<img src=\"cell.png\"> and <img src=\"leaf.png\">";
    let whole = note(two, "b", 5, &[("cell.png", CELL), ("leaf.png", LEAF)]);
    let (was, now, says, updated) =
        twice(&whole, &note(two, "b", 5, &[("leaf.png", LEAF)]), Again::ReadAgain.into());
    assert_eq!((now.front, says, updated), (was.front, 0, 0));
    // With one more than the card has, none can be told apart: it stays.
    let (was, now, says, updated) = twice(
        &note("<img src=\"cell.png\">", "b", 5, &[("cell.png", CELL)]),
        &note(two, "b", 6, &[]),
        Again::Update.into(),
    );
    assert_eq!((now.front, says, updated), (was.front, 0, 0));
}

#[test]
fn a_picture_field_left_out_by_choice_is_left_out() {
    let whole = note("q", "words <img src=\"cell.png\">", 5, &[("cell.png", CELL)]);
    let mut choices: plan::Choices = Again::ReadAgain.into();
    choices.fields.insert("7".into(), vec![plan::Side::Front, plan::Side::Out]);
    let (was, now, says, updated) = twice(&whole, &whole, choices);
    assert!(was.back.contains("](media/"));
    assert_eq!((now.back.as_str(), says, updated), ("", 1, 1));
}

#[test]
fn a_long_field_without_the_picture_in_it_stays_whole() {
    let long = format!("{}<img src=\"cell.png\">", "A long line of made-up words. ".repeat(10_000));
    let (was, now, says, updated) = twice(
        &note("q", &long, 5, &[("cell.png", CELL)]),
        &note("q", &long, 5, &[]),
        Again::ReadAgain.into(),
    );
    assert_eq!((now.back, says, updated), (was.back, 0, 0));
}

/// `before` brought in, then `after` as a newer version without its
/// pictures: the front and back each time, with the pictures' stored names
/// written as CELL and LEAF, and how many cards were left as they were.
fn kept_through(
    before: (&str, &str),
    media: &[(&str, &[u8])],
    after: (&str, &str),
) -> ([String; 2], [String; 2], u32) {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (one, mut files) = package(dir.path(), &note(before.0, before.1, 5, media));
    run(&plan::build(&one, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, None);
    let named = |card: kata_core::store::CardDetail| {
        [card.front, card.back].map(|field| {
            [("CELL", CELL), ("LEAF", LEAF)].iter().fold(field, |field, (word, bytes)| {
                field.replace(&format!("media/{}", kata_core::store::media::name_for(bytes).unwrap()), word)
            })
        })
    };
    let was = named(first(&lib));
    let (two, mut files) = package(dir.path(), &note(after.0, after.1, 6, &[]));
    let plan = plan::build(&two, &known(&lib), Again::Update, NOW);
    let summary = run(&plan, Some(&mut files), &lib, None);
    let left =
        summary.skipped.iter().filter(|(why, _)| *why == plan::SkipWhy::Pictures).map(|(_, n)| n).sum();
    (was, named(first(&lib)), left)
}

const BOTH: &[(&str, &[u8])] = &[("cell.png", CELL), ("leaf.png", LEAF)];
const CELL_IMG: &str = "<img src=\"cell.png\">";
const LEAF_IMG: &str = "<img src=\"leaf.png\">";

#[test]
fn a_picture_with_brackets_in_its_name_is_kept() {
    let img = "a <img src=\"cell (1).png\">";
    let whole = note(img, "b", 5, &[("cell (1).png", CELL)]);
    let (was, now, says, updated) = twice(&whole, &note(img, "b", 5, &[]), Again::ReadAgain.into());
    assert!(was.front.contains("](media/"));
    assert_eq!((now.front, says, updated), (was.front, 0, 0));
    let (was, now, says, updated) = twice(&whole, &note(img, "new", 6, &[]), Again::Update.into());
    assert_eq!((now.front, now.back.as_str(), says, updated), (was.front, "new", 1, 1));
}

#[test]
fn a_picture_the_card_never_held_takes_no_other_ones_place() {
    let (_, now, left) = kept_through(
        ("q <img src=\"new.png\">", &format!("a {LEAF_IMG}")),
        &[("leaf.png", LEAF)],
        ("q <img src=\"new.png\">", "a"),
    );
    assert_eq!((now, left), (["q ![](new.png)".to_string(), "a".to_string()], 0));
    // Nor keeps the card from changing.
    let front = format!("q <img src=\"new.png\"> {LEAF_IMG}");
    let (_, now, left) = kept_through((&front, "b"), &[("leaf.png", LEAF)], (&front, "better"));
    assert_eq!((now, left), (["q ![](new.png) ![](LEAF)".to_string(), "better".to_string()], 0));
}

#[test]
fn a_picture_moved_with_its_words_is_followed() {
    let (one, two) = (format!("one {CELL_IMG}"), format!("two {LEAF_IMG}"));
    let (_, now, left) = kept_through((&one, &two), BOTH, (&two, &one));
    assert_eq!((now, left), (["two ![](LEAF)".to_string(), "one ![](CELL)".to_string()], 0));
}

#[test]
fn a_card_whose_pictures_cant_be_told_apart_stays_and_is_counted() {
    let (one, two) = (format!("q {CELL_IMG}"), format!("a {LEAF_IMG}"));
    let after = format!("a {LEAF_IMG} <img src=\"new.png\">");
    let (was, now, left) = kept_through((&one, &two), BOTH, ("q", &after));
    assert_eq!((now, left), (was, 1));
    // Two in one field that changed places.
    let before = format!("first {CELL_IMG} second {LEAF_IMG}");
    let after = format!("second {LEAF_IMG} first {CELL_IMG}");
    let (was, now, left) = kept_through((&before, "b"), BOTH, (&after, "b"));
    assert_eq!((now, left), (was, 1));
    // Two with none of the words they had.
    let before = format!("a {CELL_IMG} b {LEAF_IMG}");
    let after = format!("c {CELL_IMG} d {LEAF_IMG}");
    let (was, now, left) = kept_through((&before, "b"), BOTH, (&after, "b"));
    assert_eq!((now, left), (was, 1));
}

#[test]
fn pictures_that_changed_places_never_take_each_others() {
    let row = |name: &str, img: &str| format!("<tr><td>{name}</td><td>{img}</td></tr>");
    let list = |tag: &str, one: &str, two: &str| format!("<{tag}><li>{one}</li><li>{two}</li></{tag}>");
    let (aorta, vein) = (format!("Aorta {CELL_IMG}"), format!("Vein {LEAF_IMG}"));
    for (before, after) in [
        (list("ol", &aorta, &vein), list("ol", &vein, &aorta)),
        (list("ul", &aorta, &vein), list("ul", &vein, &aorta)),
        (format!("1. {aorta}<br>2. {vein}"), format!("1. {vein}<br>2. {aorta}")),
        (
            format!("<table>{}{}</table>", row("Aorta", CELL_IMG), row("Vein", LEAF_IMG)),
            format!("<table>{}{}</table>", row("Vein", LEAF_IMG), row("Aorta", CELL_IMG)),
        ),
        (
            format!("Left: {CELL_IMG} Right: {LEAF_IMG}"),
            format!("The right: {LEAF_IMG} The left: {CELL_IMG}"),
        ),
        (
            format!("Heart {CELL_IMG}<br>Lung {LEAF_IMG}"),
            format!("The lung {LEAF_IMG}<br>Liver <img src=\"new.png\">"),
        ),
        (
            format!("心臓 {CELL_IMG}<br>肺臓 {LEAF_IMG}"),
            format!("肺臓の図 {LEAF_IMG}<br>心臓の図 {CELL_IMG}"),
        ),
    ] {
        let (was, now, left) = kept_through((&before, "b"), BOTH, (&after, "b"));
        assert_eq!((now, left), (was, 1), "{after}");
    }
    let sides = [("the aorta", "the vein"), ("a vein", "an aorta")];
    let (was, now, left) = kept_through(
        (&format!("{} {CELL_IMG}", sides[0].0), &format!("{} {LEAF_IMG}", sides[0].1)),
        BOTH,
        (&format!("{} {LEAF_IMG}", sides[1].0), &format!("{} {CELL_IMG}", sides[1].1)),
    );
    assert_eq!((now, left), (was, 1));
    // Another picture altogether.
    let (was, now, left) =
        kept_through((&format!("The heart {CELL_IMG}"), "b"), BOTH, ("The lung <img src=\"lung.png\">", "b"));
    assert_eq!((now, left), (was, 1));
}

#[test]
fn a_word_put_in_place_of_another_leaves_the_card_as_it_is() {
    let two = |one: &str, other: &str| format!("{one}<br>{other}");
    let (left, right) = (format!("The left ventricle {CELL_IMG}"), format!("The right ventricle {LEAF_IMG}"));
    let (under, over) = (format!("pH &lt; 7 {CELL_IMG}"), format!("pH &gt; 7 {LEAF_IMG}"));
    let (male, female) = (format!("♂ {CELL_IMG}"), format!("♀ {LEAF_IMG}"));
    let (cell, wall) = (format!("Cell {CELL_IMG}"), format!("Cell wall {LEAF_IMG}"));
    let (blank_left, blank_right) =
        (format!("The {{{{c1::left}}}} side {CELL_IMG}"), format!("The {{{{c2::right}}}} side {LEAF_IMG}"));
    let asks = "Which pumps to the lungs?";
    let looks =
        |one: &str, other: &str| format!("In {one} the tree looks like this: {other} because of its leaves");
    let row = |name: &str, img: &str| format!("<tr><td>{name}</td><td>{img}</td><td>heart</td></tr>");
    for (before, after) in [
        (two(&two(&left, &right), asks), two(&two(&right, &left), asks)),
        (
            format!("{asks}<br>{CELL_IMG} The left ventricle<br>{LEAF_IMG} The right ventricle"),
            format!("{asks}<br>{LEAF_IMG} The right ventricle<br>{CELL_IMG} The left ventricle"),
        ),
        (two(&under, &over), two(&over, &under)),
        (two(&male, &female), two(&female, &male)),
        (two(&cell, &wall), two(&wall, &cell)),
        (two(&blank_left, &blank_right), two(&blank_right, &blank_left)),
        (
            two(&looks("winter", CELL_IMG), &looks("summer", LEAF_IMG)),
            two(&looks("summer", LEAF_IMG), &looks("winter", CELL_IMG)),
        ),
        (
            format!(
                "<table>{}{}</table>",
                row("The left ventricle", CELL_IMG),
                row("The right ventricle", LEAF_IMG)
            ),
            format!(
                "<table>{}{}</table>",
                row("The right ventricle", LEAF_IMG),
                row("The left ventricle", CELL_IMG)
            ),
        ),
        (
            format!("Which organ is shown: heart? {CELL_IMG}"),
            "Which organ is shown: lung? <img src=\"lung.png\">".to_string(),
        ),
        (format!("Abduction {CELL_IMG}"), format!("Adduction {LEAF_IMG}")),
        // Words by pictures that had none say nothing of which is which.
        (format!("{CELL_IMG} {LEAF_IMG}"), format!("Vein {LEAF_IMG} Aorta {CELL_IMG}")),
    ] {
        let (was, now, left) = kept_through((&before, "b"), BOTH, (&after, "b"));
        assert_eq!((now, left), (was, 1), "{after}");
    }
}

#[test]
fn labels_alike_but_for_a_sign_or_a_word_are_two() {
    let asks = "Look at these.";
    for (one, other) in [
        ("Cell wall", "Cell"),
        ("Artery", "Pulmonary artery"),
        ("2.5 mm", "3.5 mm"),
        ("1)", "2)"),
        ("Aa", "AA"),
        ("F", "F#"),
        ("f", "f'"),
        ("n", "n!"),
        ("Is it?", "Is it."),
        ("f;", "f"),
        ("[0, 1]", "(0, 1)"),
        ("Cl", "Cl-"),
        ("Blood type A", "Blood type A-"),
        ("<code>List&lt;int&gt;</code>", "<code>List&lt;str&gt;</code>"),
        ("x<sup>2</sup>", "x<sub>2</sub>"),
    ] {
        let (cell, leaf) = (format!("{one} {CELL_IMG}"), format!("{other} {LEAF_IMG}"));
        let (cell_first, leaf_first) = (format!("{CELL_IMG} {one}"), format!("{LEAF_IMG} {other}"));
        for (before, after) in [
            (format!("{cell}<br>{leaf}"), format!("{leaf}<br>{cell}")),
            (format!("{asks}<br>{cell}<br>{leaf}"), format!("{asks}<br>{leaf}<br>{cell}")),
            (
                format!("{cell_first}<br>{leaf_first}<br>{asks}"),
                format!("{leaf_first}<br>{cell_first}<br>{asks}"),
            ),
        ] {
            let (was, now, left) = kept_through((&before, "b"), BOTH, (&after, "b"));
            // Left as it was, or as it would be had the file held both.
            let whole = kept_through((&after, "b"), BOTH, (&after, "b")).0;
            assert!(now == if left == 1 { was } else { whole }, "{after}: {now:?}, {left}");
        }
    }
    let named = |name: &str, file: &str| format!("<img alt=\"{name}\" src=\"{file}\">");
    let (left_side, right_side) = (named("Left ventricle", "cell.png"), named("Right ventricle", "leaf.png"));
    let (was, now, left) = kept_through(
        (&format!("{left_side} {right_side}"), "b"),
        BOTH,
        (&format!("{right_side} {left_side}"), "b"),
    );
    assert_eq!((now, left), (was, 1));
}

#[test]
fn a_picture_named_in_two_places_that_were_two_pictures_is_not_guessed() {
    let (was, now, left) = kept_through(
        (&format!("Front view {CELL_IMG}"), &format!("Side view {LEAF_IMG}")),
        BOTH,
        (&format!("Front view {CELL_IMG}"), &format!("Side view {CELL_IMG}")),
    );
    assert_eq!((now, left), (was, 1));
}

#[test]
fn a_name_that_two_places_say_is_two_pictures_is_not_guessed() {
    let card = |front: &str, side: &str, top: &str| {
        (format!("Front view {front}"), format!("Side view {side}<br>Top view {top}"))
    };
    for (before, after) in [
        (card(CELL_IMG, LEAF_IMG, LEAF_IMG), card(CELL_IMG, CELL_IMG, LEAF_IMG)),
        (card(CELL_IMG, LEAF_IMG, CELL_IMG), card(LEAF_IMG, LEAF_IMG, CELL_IMG)),
    ] {
        let (was, now, left) = kept_through((&before.0, &before.1), BOTH, (&after.0, &after.1));
        assert_eq!((now, left), (was, 1), "{after:?}");
    }
}

#[test]
fn words_only_written_another_way_keep_their_pictures() {
    let was = "Which part isn't the \"left\" ventricle...";
    for now in [
        "Which <b>part</b> isn't the \"left\" ventricle...",
        "<b>Which part isn't the \"left\" ventricle...</b>",
        "Which part isn't <i>the</i> \"left\" ventricle...",
        "Which <u>part</u> isn't the \"left\" ventricle...",
        "Which <span style=\"color: red\">part</span> isn't the \"left\" ventricle...",
        "which part isn't the \"left\" ventricle...",
        "Which part isn’t the “left” ventricle…",
        "Which part isn't the \"left\" {{c1::ventricle}}...",
    ] {
        for (before, after) in [
            (format!("{was} {CELL_IMG}"), format!("{now} {CELL_IMG}")),
            (format!("{CELL_IMG} {was}"), format!("{CELL_IMG} {now}")),
            (
                format!("{was} {CELL_IMG}<br>The aorta {LEAF_IMG}"),
                format!("{now} {CELL_IMG}<br>The aorta {LEAF_IMG}"),
            ),
        ] {
            let (_, now, left) = kept_through((&before, "b"), BOTH, (&after, "c"));
            assert_eq!((now[1].as_str(), left, now[0].contains("CELL")), ("c", 0, true), "{after}");
        }
    }
    // What tells one thing from another still does, by one picture too.
    for (was, now) in [
        ("Genotype AaBb", "Genotype AABB"),
        ("5 mPa", "5 MPa"),
        ("KRAS locus", "Kras locus"),
        ("\\(\\Omega\\)", "\\(\\omega\\)"),
        ("The curve \\(\\Phi x\\)", "The curve \\(\\phi x\\)"),
        ("<code>List</code>", "<code>list</code>"),
        ("<code>if x:</code>", "<code>if x;</code>"),
        ("<code>2 * 3</code>", "<code>2 ** 3</code>"),
        ("<code>int *p</code>", "<code>int p</code>"),
        ("<code>f(*a, *b)</code>", "<code>f(a, b)</code>"),
        ("\\(a*b*c\\)", "\\(abc\\)"),
        ("&lt;u&gt; is a tag", "&lt;/u&gt; is a tag"),
        ("2.5 mm", "3.5 mm"),
        ("[0, 1]", "(0, 1)"),
        ("Aa", "AA"),
        ("Cl", "Cl-"),
        ("T", "T*"),
        ("f", "f'"),
    ] {
        let (before, now, left) = kept_through(
            (&format!("{was} {CELL_IMG}"), "b"),
            BOTH,
            (&format!("{now} <img src=\"new.png\">"), "b"),
        );
        assert_eq!((now, left), (before, 1), "{was}");
    }
}

#[test]
fn a_picture_on_both_sides_stays_when_another_goes() {
    for (before, after) in [
        (
            (format!("Name {CELL_IMG}"), format!("Femur {CELL_IMG} and {LEAF_IMG}")),
            (format!("Name {CELL_IMG}"), format!("Femur {CELL_IMG}")),
        ),
        (
            (format!("Name {CELL_IMG} hint {LEAF_IMG}"), CELL_IMG.to_string()),
            (format!("Name {CELL_IMG} hint"), CELL_IMG.to_string()),
        ),
    ] {
        let (_, now, left) = kept_through((&before.0, &before.1), BOTH, (&after.0, &after.1));
        assert_eq!((left, now[0].contains("CELL"), now[1].contains("CELL")), (0, true, true), "{now:?}");
    }
}

#[test]
fn bold_around_a_picture_and_its_words_keeps_it() {
    let plain = format!("Femur bone<br>{CELL_IMG}");
    for marked in [
        format!("<b>Femur bone<br>{CELL_IMG}</b>"),
        format!("<i>Femur bone<br>{CELL_IMG}</i>"),
        format!("<b>Femur bone</b><br>{CELL_IMG}"),
        format!("<b><i>Femur</i> bone</b><br>{CELL_IMG}"),
        format!("<i>Femur <b>bone</b></i><br>{CELL_IMG}"),
    ] {
        for (before, after) in [(&plain, &marked), (&marked, &plain)] {
            let (_, now, left) = kept_through((before, "b"), BOTH, (after, "c"));
            assert_eq!(
                (now[1].as_str(), left, now[0].contains("CELL")),
                ("c", 0, true),
                "{before} to {after}"
            );
        }
    }
    // Part of a word too, in more than one word.
    let (_, now, left) = kept_through(
        (&format!("Cardiomyopathy of hepatocytes {CELL_IMG}"), "b"),
        BOTH,
        (&format!("Cardio<b>myo</b>pathy of hepa<i>to</i>cytes {CELL_IMG}"), "c"),
    );
    assert_eq!((now[1].as_str(), left), ("c", 0), "{now:?}");
    // One run of it around two pictures too.
    let two = format!("Femur bone<br>{CELL_IMG}<br>The aorta<br>{LEAF_IMG}");
    let (_, now, left) = kept_through((&two, "b"), BOTH, (&format!("<b>{two}</b>"), "c"));
    assert_eq!((now[1].as_str(), left), ("c", 0), "{now:?}");
}

#[test]
fn a_star_without_its_pair_is_a_sign() {
    // Typed backticks make a field Markdown, where a star is as typed.
    for (was, now) in [
        ("A* search", "A search"),
        ("T", "T*"),
        ("C*-algebra", "C-algebra"),
        ("p = 0.04*", "p = 0.04**"),
        ("x**2", "x*2"),
        ("int *p", "int p"),
    ] {
        for (was, now) in [(was, now), (now, was)] {
            let (before, now, left) = kept_through(
                (&format!("`k` {was} {CELL_IMG}"), "b"),
                BOTH,
                (&format!("`k` {now} <img src=\"new.png\">"), "b"),
            );
            assert_eq!((now, left), (before, 1), "{was}");
        }
    }
}

#[test]
fn stars_by_two_labels_are_no_pair() {
    let table = |rows: &str| format!("<table><tr><td colspan=\"2\">x</td></tr>{rows}</table>");
    let new = "<img src=\"new.png\">";
    for (was, now) in [
        (format!("`k` C*-algebra {CELL_IMG}<br>W*-algebra"), format!("`k` C-algebra {new}<br>W*-algebra")),
        (format!("`k` p = 0.04* {CELL_IMG}<br>p = 0.01*"), format!("`k` p = 0.04 {new}<br>p = 0.01*")),
        (format!("`k` x**2 {CELL_IMG}<br>y**2"), format!("`k` x*2 {new}<br>y**2")),
        (format!("`k` HLA-B*27 {CELL_IMG}<br>HLA-B*57"), format!("`k` HLA-B27 {new}<br>HLA-B*57")),
        (format!("`k` f(*args) {CELL_IMG}<br>g(*args)"), format!("`k` f(args) {new}<br>g(*args)")),
        (format!("`k` *V {CELL_IMG}<br><br>W*"), format!("`k` V {new}<br><br>W*")),
        (
            table(&format!("<tr><td>V* {CELL_IMG}</td><td>W*</td></tr>")),
            table(&format!("<tr><td>V {new}</td><td>W*</td></tr>")),
        ),
        (
            table(&format!("<tr><td>*V {CELL_IMG}</td><td>W*</td></tr>")),
            table(&format!("<tr><td>V {new}</td><td>W*</td></tr>")),
        ),
    ] {
        let (before, after, left) = kept_through((&was, "b"), BOTH, (&now, "b"));
        assert_eq!((after, left), (before, 1), "{was}");
    }
}

#[test]
fn marks_after_code_or_maths_and_lines_added_to_it_keep_a_picture() {
    for (was, now) in [
        ("The curve \\(x\\)", "The curve \\(x\\)."),
        ("What is \\(x\\)", "What is \\(x\\)?"),
        ("Here \\(x\\), as drawn", "Here \\(x\\) as drawn"),
        ("Output of <code>f()</code>", "Output of <code>f()</code>:"),
        ("<pre>let a = 1;<br>let b = 2;</pre>", "<pre>let a = 1;<br>let c = 3;<br>let b = 2;</pre>"),
    ] {
        for (was, now) in [(was, now), (now, was)] {
            let (_, now, left) =
                kept_through((&format!("{was} {CELL_IMG}"), "b"), BOTH, (&format!("{now} {CELL_IMG}"), "c"));
            assert_eq!((now[1].as_str(), left, now[0].contains("CELL")), ("c", 0, true), "{was}");
        }
    }
}

#[test]
fn a_picture_shown_twice_is_one_picture() {
    let (_, now, left) = kept_through(
        (&format!("Femur {CELL_IMG}"), &format!("Femur {CELL_IMG}")),
        BOTH,
        (&format!("The Femur {CELL_IMG}"), &format!("The Femur {CELL_IMG}")),
    );
    assert_eq!((now[0].as_str(), now[1].as_str(), left), ("The Femur ![](CELL)", "The Femur ![](CELL)", 0));
}

#[test]
fn a_description_is_not_taken_for_the_label_before_it() {
    let (heart, valve) =
        ("Heart <img alt=\"valve\" src=\"cell.png\">".to_string(), format!("Heart valve {LEAF_IMG}"));
    let (was, now, left) =
        kept_through((&format!("{heart}<br>{valve}"), "b"), BOTH, (&format!("{valve}<br>{heart}"), "b"));
    assert_eq!((now, left), (was, 1));
}

#[test]
fn pictures_stay_by_words_that_only_changed_a_little() {
    for (before, after, now_is) in [
        (
            format!("Left: {CELL_IMG} Right: {LEAF_IMG}"),
            format!("Left side: {CELL_IMG} Right side: {LEAF_IMG}"),
            "Left side: ![](CELL) Right side: ![](LEAF)",
        ),
        (
            format!("Which? {CELL_IMG} {LEAF_IMG}"),
            format!("Which one? {CELL_IMG} {LEAF_IMG}"),
            "Which one? ![](CELL) ![](LEAF)",
        ),
        (CELL_IMG.to_string(), format!("What is this? {CELL_IMG}"), "What is this? ![](CELL)"),
        (
            format!("The left ventricle {CELL_IMG}<br>The right ventricle {LEAF_IMG}"),
            format!("The left ventricle {CELL_IMG}<br>The right ventricle here: {LEAF_IMG}"),
            "The left ventricle ![](CELL)\nThe right ventricle here: ![](LEAF)",
        ),
    ] {
        let (_, now, left) = kept_through((&before, "b"), BOTH, (&after, "b"));
        assert_eq!((now[0].as_str(), left), (now_is, 0));
    }
}

#[test]
fn a_picture_written_in_a_card_that_cant_be_kept_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let front = "q <img src=\"data:image/svg+xml,%3Csvg%3E%3Crect%3E\">";
    let (package, mut files) = package(dir.path(), &note(front, "b", 5, &[]));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let summary = run(&plan, Some(&mut files), &lib, None);
    assert_eq!(first(&lib).front.trim(), "q");
    assert_eq!(summary.not_kept, [("a picture written into the card “q”".to_string(), Why::NotAnImage)]);
}

#[test]
fn one_picture_under_two_names_is_kept_under_both() {
    let two = "<img src=\"cell.png\"> and <img src=\"copy.png\">";
    let media: &[(&str, &[u8])] = &[("cell.png", CELL), ("copy.png", CELL)];
    let (was, now, left) = kept_through((two, "b"), media, (two, "better"));
    assert_eq!((&now[0], now[1].as_str(), left), (&was[0], "better", 0));
}

#[test]
fn what_an_import_restores_is_what_it_writes_to_whichever_pictures_it_lacks() {
    let front = format!("q {CELL_IMG} {LEAF_IMG}");
    let whole = note(&front, "b", 5, BOTH);
    // It holds both and names one it lacks: nothing here is at risk.
    let more = note(&format!("{front} <img src=\"new.png\">"), "b", 6, BOTH);
    let (_, now, says, updated) = twice(&whole, &more, Again::Update.into());
    assert_eq!((says, updated), (1, 1));
    assert!(now.front.ends_with("![](new.png)"));
    // It holds one, and which of the others was the card's can't be told.
    let mixed = format!("z {CELL_IMG} {LEAF_IMG} <img src=\"new.png\">");
    let fewer = note(&mixed, "b", 6, &[("leaf.png", LEAF)]);
    let (was, now, says, updated) = twice(&whole, &fewer, Again::Update.into());
    assert_eq!((now.front, says, updated), (was.front, 0, 0));
}

#[test]
fn answers_for_a_side_left_out_for_want_of_a_picture_come_back_with_it() {
    use kata_core::ids::PromptKey;
    use kata_core::model::{Grade, NewCard};
    let dir = tempfile::tempdir().unwrap();
    let whole = note("a <img src=\"cell.png\">", "b", 5, &[("cell.png", CELL)]);
    let lib = library(dir.path());
    let (one, mut files) = package(dir.path(), &whole);
    run(&plan::build(&one, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, None);
    let card = first(&lib);
    let mut lib = lib.lock().unwrap();
    let review =
        |key, at_ms| kata_core::store::ImportReview { key, grade: Grade::Good, at_ms, duration_ms: 900 };
    // Left as it was, one-sided, with the back's answer.
    let left = kata_core::store::ImportCard {
        matched: Some(card.id),
        take_fields: false,
        keep_edits: true,
        deck: Vec::new(),
        here: Vec::new(),
        new: NewCard {
            kind: kata_core::model::CardKind::Reversed,
            front: "a".into(),
            back: "b".into(),
            extra: String::new(),
            tags: Vec::new(),
        },
        source: None,
        added: None,
        suspended: false,
        reviews: vec![review(PromptKey::Front, NOW - 9_000), review(PromptKey::Back, NOW - 8_000)],
    };
    let batch = |card| kata_core::store::ImportBatch {
        collection: kata_core::store::ImportCollection::Nowhere,
        cards: vec![card],
        started_ms: NOW,
    };
    lib.import_batch(&batch(left.clone())).unwrap();
    let prompts = |lib: &Library| {
        let card = lib.card(card.id).unwrap().unwrap();
        card.prompts.iter().map(|(key, s)| (*key, s.reps)).collect::<Vec<_>>()
    };
    assert_eq!(prompts(&lib), [(PromptKey::Front, 1)]);
    let whole = kata_core::store::ImportCard { take_fields: true, reviews: Vec::new(), ..left };
    lib.import_batch(&batch(whole)).unwrap();
    assert_eq!(prompts(&lib), [(PromptKey::Front, 1), (PromptKey::Back, 1)]);
}

/// Each deck's name and how many cards it holds itself, by name.
fn held_by_deck(lib: &Mutex<Library>) -> Vec<(String, u32)> {
    let mut held: Vec<(String, u32)> =
        lib.lock().unwrap().decks(&Day::utc(NOW)).unwrap().into_iter().map(|d| (d.name, d.total)).collect();
    held.sort_unstable();
    held
}

fn one_card(front: &str) -> kata_core::model::NewCard {
    kata_core::model::NewCard {
        kind: kata_core::model::CardKind::Basic,
        front: front.into(),
        back: "a back".into(),
        extra: String::new(),
        tags: Vec::new(),
    }
}

/// A deck in no collection with one card made by hand.
fn by_hand(lib: &Mutex<Library>, name: &str) -> kata_core::ids::DeckId {
    let mut lib = lib.lock().unwrap();
    let deck = lib.create_deck(name, None).unwrap();
    lib.add_card(deck, one_card("mine")).unwrap();
    deck
}

#[test]
fn new_cards_join_the_file_s_own_deck_beside_another_of_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    // Made first, so it is the first found by name, and from another file.
    let mine = by_hand(&lib, "Mine");
    let other = SourceMark { id: "anki:other".into(), version: 1 };
    let made = lib.lock().unwrap().add_card(mine, one_card("theirs")).unwrap();
    lib.lock().unwrap().edit_card(made, vec![CardField::Source(other)]).unwrap();
    let (one, mut files) = package(dir.path(), &basic_package(&numbered(1)));
    let plan = plan::build(&one, &HashMap::new(), Again::Update, NOW);
    let name = plan.cards[0].card.deck[0].clone();
    run(&plan, Some(&mut files), &lib, None);
    lib.lock().unwrap().set_deck(mine, vec![DeckField::Name(name.clone())]).unwrap();
    let (more, mut files) = package(dir.path(), &basic_package(&numbered(3)));
    let taken = lib.lock().unwrap().loose_decks_in_use().unwrap();
    let choices = Choices { taken, ..Choices::from(Again::AddNewOnly) };
    run(&plan::build(&more, &known(&lib), choices, NOW), Some(&mut files), &lib, None);
    assert_eq!(held_by_deck(&lib), [(name.clone(), 2), (name, 3)]);
    assert_eq!(lib.lock().unwrap().deck_counts(&[mine]).unwrap().cards, 2);
}

#[test]
fn a_deck_made_here_since_the_plan_keeps_to_its_own_cards() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(600)));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let name = plan.cards[0].card.deck[0].clone();
    by_hand(&lib, &name);
    run(&plan, Some(&mut files), &lib, None);
    assert_eq!(held_by_deck(&lib), [(name.clone(), 1), (format!("{name} 2"), 600)]);
}

/// Runs `plan`, and `then` once its first 500 cards are in.
fn run_and(
    plan: &ImportPlan,
    files: &mut PackageFiles,
    lib: &Mutex<Library>,
    then: &dyn Fn(&mut Library),
) -> ImportSummary {
    let progress = |p: Progress| {
        if p.stage == Stage::Cards && p.done == 500 {
            then(&mut lib.lock().unwrap());
        }
    };
    apply(plan, Some(files), lib, &progress, &AtomicBool::new(false)).unwrap()
}

#[test]
fn a_deck_moved_or_renamed_during_its_import_still_takes_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_100)));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let name = plan.cards[0].card.deck[0].clone();
    let only = |lib: &Library| lib.decks(&Day::utc(NOW)).unwrap()[0].id;
    let moved = Mutex::new(Library::open_in_memory(Box::new(ManualClock::new(NOW))).unwrap());
    let summary = run_and(&plan, &mut files, &moved, &|lib| {
        lib.move_decks_to_new(&[only(lib)], "Uni").unwrap();
    });
    let uni = moved.lock().unwrap().collections().unwrap()[0].id;
    assert_eq!(summary.collections, [(0, None)], "where they were sent");
    assert_eq!(Vec::from_iter(summary.now_in), [Some(uni)], "where they are");
    assert_eq!(held_by_deck(&moved), [(name, 1_100)]);
    let renamed = Mutex::new(Library::open_in_memory(Box::new(ManualClock::new(NOW))).unwrap());
    run_and(&plan, &mut files, &renamed, &|lib| {
        lib.set_deck(only(lib), vec![DeckField::Name("Mine".into())]).unwrap();
    });
    assert_eq!(held_by_deck(&renamed), [("Mine".to_owned(), 1_100)]);
}

#[test]
fn a_deck_renamed_since_the_plan_takes_its_new_cards_not_one_of_its_old_name() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (one, mut files) = package(dir.path(), &basic_package(&numbered(1)));
    run(&plan::build(&one, &HashMap::new(), Again::Update, NOW), Some(&mut files), &lib, None);
    let own = lib.lock().unwrap().decks(&Day::utc(NOW)).unwrap()[0].clone();
    let (more, mut files) = package(dir.path(), &basic_package(&numbered(3)));
    let plan = plan::build(&more, &known(&lib), Again::AddNewOnly, NOW);
    lib.lock().unwrap().set_deck(own.id, vec![DeckField::Name("Renamed".into())]).unwrap();
    by_hand(&lib, &own.name);
    run(&plan, Some(&mut files), &lib, None);
    assert_eq!(held_by_deck(&lib), [(own.name, 1), ("Renamed".to_owned(), 3)]);
}

#[test]
fn of_two_decks_of_one_name_new_cards_join_the_one_with_most_of_the_file_s() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let fewer = by_hand(&lib, "Mine");
    let (some, mut files) = package(dir.path(), &basic_package(&numbered(3)));
    let plan = plan::build(&some, &HashMap::new(), Again::Update, NOW);
    let name = plan.cards[0].card.deck[0].clone();
    run(&plan, Some(&mut files), &lib, None);
    // The file's first card, made before its others.
    let first = known(&lib).values().map(|state| state.card).min().unwrap();
    lib.lock().unwrap().edit_card(first, vec![CardField::Deck(fewer)]).unwrap();
    lib.lock().unwrap().set_deck(fewer, vec![DeckField::Name(name)]).unwrap();
    let (more, mut files) = package(dir.path(), &basic_package(&numbered(6)));
    run(&plan::build(&more, &known(&lib), Again::AddNewOnly, NOW), Some(&mut files), &lib, None);
    assert_eq!(lib.lock().unwrap().deck_counts(&[fewer]).unwrap().cards, 2);
}

#[test]
fn a_deck_moved_while_another_collection_s_cards_come_in_is_named_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_100)));
    let mut plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    plan.collections =
        ["First", "Second"].map(|name| kata_core::store::ImportCollection::New(name.into())).to_vec();
    for (i, planned) in plan.cards.iter_mut().enumerate() {
        planned.into = Some(usize::from(i >= 500));
    }
    let summary = run_and(&plan, &mut files, &lib, &|lib| {
        let first = lib.decks(&Day::utc(NOW)).unwrap()[0].id;
        lib.move_decks_to_new(&[first], "Uni").unwrap();
    });
    let lib = lib.lock().unwrap();
    let id = |name: &str| lib.collections().unwrap().into_iter().find(|c| c.name == name).map(|c| c.id);
    assert_eq!(summary.collections, [(0, id("First")), (1, id("Second"))], "each sent to once");
    assert_eq!(summary.now_in, [id("Second"), id("Uni")].into());
}
