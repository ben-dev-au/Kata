// SPDX-License-Identifier: AGPL-3.0-or-later
//! Applying a plan: whole batches of 500, each storing its images first,
//! the library held one batch at a time, and Stop between batches.

mod common;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{basic_package, basic_package_answered, fixture, numbered, read, write};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::store::{Library, SourceState};
use kata_import::apply::{ImportSummary, LibraryAccess, Progress, Stage, apply};
use kata_import::plan::{self, Again, ImportPlan, SkipWhy, Why};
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
    assert_eq!((summary.added, summary.updated, summary.stopped_at), (280, 0, None));
    assert_eq!(cards_in(&lib), 280);

    // Every graded answer on a kept card came in, counted from the package.
    let io = package.types.iter().find(|(_, t)| t.name == "Image Occlusion").map(|(id, _)| *id).unwrap();
    let kept: std::collections::HashSet<i64> =
        package.notes.iter().filter(|n| n.mid != io).map(|n| n.id).collect();
    let on_kept: std::collections::HashSet<i64> =
        package.cards.iter().filter(|c| kept.contains(&c.note)).map(|c| c.id).collect();
    let answers = package.reviews.iter().filter(|r| on_kept.contains(&r.card)).count();
    assert_eq!(summary.answers as usize, answers);
    let guard = lib.lock().unwrap();
    let reps: u32 = guard
        .sources("anki:")
        .unwrap()
        .values()
        .map(|s| guard.card(s.card).unwrap().unwrap().prompts.iter().map(|(_, p)| p.reps).sum::<u32>())
        .sum();
    assert_eq!(reps as usize, answers, "the library folded every answer");

    // The image is stored and linked; the sounds and the missing image are listed.
    let linked: Vec<String> = guard
        .sources("anki:")
        .unwrap()
        .values()
        .map(|s| guard.card(s.card).unwrap().unwrap())
        .flat_map(|c| [c.front, c.back, c.extra])
        .filter_map(|f| f.split("](media/").nth(1).map(|rest| rest[..rest.find(')').unwrap()].to_string()))
        .collect();
    assert_eq!(linked.len(), 1, "{linked:?}");
    assert!(guard.media_path(&linked[0]).is_some(), "the image is stored");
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
    assert_eq!(lib.lock().unwrap().collections().unwrap().len(), 1, "the rest join the same collection");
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
    assert_eq!(cards_in(&lib), 280);
}

#[test]
fn progress_reaches_the_total() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let (package, mut files) = package(dir.path(), &basic_package(&numbered(1_200)));
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    let seen = Mutex::new(Vec::new());
    let stop = AtomicBool::new(false);
    apply(&plan, Some(&mut files), &lib, &|p| seen.lock().unwrap().push(p), &stop).unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(seen.windows(2).all(|w| w[0].done <= w[1].done), "{seen:?}");
    assert!(seen.iter().all(|p| p.total == 1_200));
    let cards: Vec<u32> = seen.iter().filter(|p| p.stage == Stage::Cards).map(|p| p.done).collect();
    assert_eq!(cards, [500, 1_000, 1_200]);
    assert_eq!(
        lib.lock().unwrap().collections().unwrap().len(),
        1,
        "later batches join the first's collection"
    );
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
