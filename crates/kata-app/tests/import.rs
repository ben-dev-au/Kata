// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Import screen's imports: a dropped file stays here, scratch folders
//! go, and an import cut short by a quit finishes when it's done again.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kata_app::import_check::{NotesOf, Seek};
use kata_app::import_session::{ImportId, Imports};
use kata_app::import_view::{PlanOptions, RunView};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::CardField;
use kata_core::store::Library;
use kata_import::Limits;
use kata_import::apply::LibraryAccess;

const NOW: i64 = 1_803_945_600_000;

fn open(dir: &Path) -> Library {
    Library::open(&dir.join("library.kata"), Box::new(ManualClock::new(NOW))).unwrap()
}

fn cards_in(lib: &Library) -> u32 {
    lib.decks(&Day::utc(NOW)).unwrap().iter().map(|d| d.total).sum()
}

/// `rows` made-up rows of a two-column CSV, written as `name` in `dir`.
fn csv(dir: &Path, name: &str, rows: u32) -> std::path::PathBuf {
    let mut text = String::from("Term,Definition\n");
    for i in 0..rows {
        writeln!(text, "term {i},meaning {i}").unwrap();
    }
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// Waits for the import to finish, as the screen's polling does.
fn finished(imports: &Imports, id: ImportId) -> RunView {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let run = imports.progress(id).unwrap();
        if matches!(run, RunView::Done { .. } | RunView::Failed { .. }) {
            return run;
        }
        assert!(Instant::now() < until, "the import never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_dropped_path_never_reaches_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let private = dir.path().join("a-folder-only-this-machine-knows");
    std::fs::create_dir_all(&private).unwrap();
    let path = csv(&private, "words.csv", 3);
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let id = imports.drop_path(&path).expect("a CSV file is taken");
    assert_eq!(imports.take_dropped(), Some(id));
    assert_eq!(imports.take_dropped(), None, "told once");

    let library = Mutex::new(open(dir.path()));
    let plan = imports.plan(id, &PlanOptions::default(), &library).unwrap();
    assert_eq!(plan.cards, 3);
    assert_eq!(plan.file, "words.csv");
    let sent = serde_json::to_string(&plan).unwrap();
    assert!(!sent.contains("a-folder-only-this-machine-knows"), "{sent}");
    assert!(!sent.contains(&dir.path().display().to_string()));

    // Only a regular file of a kind Kata reads is taken.
    assert_eq!(imports.drop_path(&private), None, "a folder");
    #[cfg(unix)]
    {
        let link = dir.path().join("link.csv");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(imports.drop_path(&link), None, "a link");
    }
    let other = private.join("photo.heic");
    std::fs::write(&other, b"not a deck").unwrap();
    assert_eq!(imports.drop_path(&other), None, "a kind Kata doesn't read");
    assert_eq!(imports.take_dropped(), None);
}

#[test]
fn the_scratch_folder_goes_when_done() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().join("scratch");
    let imports = Imports::new(scratch.clone(), Limits::DEFAULT);
    let bytes = b"Term,Definition\nmitochondria,makes energy\n";
    let id = imports.begin("words.csv", bytes.len() as u64).unwrap();
    let folder = imports.scratch_of(id).unwrap();
    imports.chunk(id, &bytes[..10]).unwrap();
    imports.chunk(id, &bytes[10..]).unwrap();
    assert!(imports.chunk(id, b"more").is_err(), "the file is whole");
    let library = Mutex::new(open(dir.path()));
    assert_eq!(imports.plan(id, &PlanOptions::default(), &library).unwrap().cards, 1);
    assert!(folder.is_dir());

    imports.forget(id);
    assert!(!folder.exists(), "forgetting removes its folder");
    assert!(imports.progress(id).is_err(), "and the import");

    // A folder left by an import cut short goes once the next Kata holds
    // the library; one that can't (a second Kata) leaves it alone.
    let left = imports.begin("again.csv", 4).unwrap();
    let left = imports.scratch_of(left).unwrap();
    let second = Imports::new(scratch, Limits::DEFAULT);
    assert!(left.is_dir(), "a second Kata starting clears nothing");
    // Nor do its own imports, numbered as the first's are.
    for name in ["one.csv", "two.csv"] {
        let id = second.begin(name, 4).unwrap();
        second.forget(id);
    }
    assert!(left.is_dir(), "a second Kata's imports leave the first's alone");
    drop(imports);
    second.clear_left();
    assert!(!left.exists());
}

#[test]
fn a_long_file_name_keeps_its_kind() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let name = format!("{}.csv", "a".repeat(250));
    let id = imports.begin(&name, 4).unwrap();
    imports.chunk(id, b"a,b\n").unwrap();
    let library = Mutex::new(open(dir.path()));
    assert_eq!(imports.plan(id, &PlanOptions::default(), &library).unwrap().cards, 1);
}

/// The library as an app killed mid-import leaves it: `left` more steps
/// are written, then nothing is.
struct Killed {
    library: Mutex<Library>,
    left: AtomicI32,
}

impl LibraryAccess for Killed {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        if self.left.fetch_sub(1, Ordering::SeqCst) <= 0 {
            return Err(kata_core::CoreError::Io(std::io::Error::other("the app was killed")));
        }
        f(&mut self.library.lock().unwrap())
    }
}

#[test]
fn a_finished_import_has_let_the_library_go() {
    let dir = tempfile::tempdir().unwrap();
    let path = csv(dir.path(), "words.csv", 1);
    let library = Arc::new(Mutex::new(open(dir.path())));
    for _ in 0..50 {
        let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
        let id = imports.drop_path(&path).unwrap();
        let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
        imports.start(id, plan.version, Arc::clone(&library)).unwrap();
        // Read the moment it shows done, with no pause between looks.
        while !matches!(imports.progress(id).unwrap(), RunView::Done { .. } | RunView::Failed { .. }) {
            std::hint::spin_loop();
        }
        assert_eq!(Arc::strong_count(&library), 1, "the import still holds the library once done");
    }
}

#[test]
fn an_import_after_a_quit_mid_import_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().join("scratch");
    let path = csv(dir.path(), "vocabulary.csv", 1_200);

    let imports = Imports::new(scratch.clone(), Limits::DEFAULT);
    let killed = Arc::new(Killed { library: Mutex::new(open(dir.path())), left: AtomicI32::new(i32::MAX) });
    let id = imports.drop_path(&path).unwrap();
    let plan = imports.plan(id, &PlanOptions::default(), killed.as_ref()).unwrap();
    assert_eq!(plan.cards, 1_200);
    // The start time, then one batch; killed before the second.
    killed.left.store(2, Ordering::SeqCst);
    imports.start(id, plan.version, Arc::clone(&killed)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Failed { .. }));
    drop(imports);
    let Ok(killed) = Arc::try_unwrap(killed) else { panic!("the import thread let the library go") };
    drop(killed);

    // Opened again, the same file brings in just the rest.
    let imports = Imports::new(scratch, Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    assert_eq!(cards_in(&library.lock().unwrap()), 500, "whole batches only");
    let id = imports.drop_path(&path).unwrap();
    let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    assert_eq!(plan.cards, 700);
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    let RunView::Done { summary } = finished(&imports, id) else { panic!("the import failed") };
    assert_eq!(summary.added, 700);
    assert_eq!(summary.stopped_at, None);
    let lib = library.lock().unwrap();
    assert_eq!(cards_in(&lib), 1_200);
    assert_eq!(lib.decks(&Day::utc(NOW)).unwrap().len(), 1, "the rest joins the same deck");
}

/// Sends `bytes` as the screen does: begun under its own name, then in chunks.
fn chosen(imports: &Imports, name: &str, bytes: &[u8]) -> ImportId {
    let id = imports.begin(name, bytes.len() as u64).unwrap();
    for part in bytes.chunks(4096) {
        imports.chunk(id, part).unwrap();
    }
    id
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../kata-import/tests/fixtures").join(name))
        .unwrap()
}

#[test]
fn a_file_names_no_collection() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Mutex::new(open(dir.path()));
    for (name, fixture_name) in [
        ("collection-2026-01-02.apkg", "sample-modern.apkg"),
        ("Made-up cells.mochi", "sample.mochi"),
        ("Made-up words.xlsx", "french.xlsx"),
    ] {
        let id = chosen(&imports, name, &fixture(fixture_name));
        let plan = imports.plan(id, &PlanOptions::default(), &library).unwrap();
        let into = serde_json::to_value(&plan.collections).unwrap();
        assert_eq!(into, serde_json::json!([{ "name": null, "id": null }]), "{name}");
        assert_eq!(plan.rows[0].collection.value, Some(0), "{name}");
    }
}

#[test]
fn a_text_file_imported_again_skips_every_row_already_in() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    // More rows than one page of the deck's cards.
    let path = csv(dir.path(), "made-up terms.csv", 5_100);
    let bytes = std::fs::read(&path).unwrap();
    let first = chosen(&imports, "made-up terms.csv", &bytes);
    let plan = imports.plan(first, &PlanOptions::default(), library.as_ref()).unwrap();
    assert_eq!(plan.cards, 5_100);
    imports.start(first, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, first), RunView::Done { .. }));
    imports.forget(first);

    let again = chosen(&imports, "made-up terms.csv", &bytes);
    let plan = imports.plan(again, &PlanOptions::default(), library.as_ref()).unwrap();
    assert_eq!(plan.cards, 0, "every row is already in the deck");
}

/// Imports `bytes` as `name` and waits for it to finish.
fn import_whole(imports: &Imports, library: &Arc<Mutex<Library>>, name: &str, bytes: &[u8]) {
    let id = chosen(imports, name, bytes);
    let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    imports.start(id, plan.version, Arc::clone(library)).unwrap();
    assert!(matches!(finished(imports, id), RunView::Done { .. }));
    imports.forget(id);
}

fn archived_names(library: &Mutex<Library>) -> Vec<String> {
    library.lock().unwrap().archived().unwrap().into_iter().map(|a| a.name).collect()
}

#[test]
fn a_text_file_imported_again_after_its_deck_was_archived_adds_only_new_rows_and_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let bytes = std::fs::read(csv(dir.path(), "made-up terms.csv", 3)).unwrap();
    import_whole(&imports, &library, "made-up terms.csv", &bytes);
    {
        let mut lib = library.lock().unwrap();
        let deck = lib.decks(&Day::utc(NOW)).unwrap().into_iter().find(|d| d.parent.is_none()).unwrap();
        lib.set_archived(kata_core::event::EntityRef::Deck(deck.id), true).unwrap();
    }
    let grown = std::fs::read(csv(dir.path(), "made-up terms.csv", 4)).unwrap();
    let again = chosen(&imports, "made-up terms.csv", &grown);
    let plan = imports.plan(again, &PlanOptions::default(), library.as_ref()).unwrap();
    assert_eq!(plan.cards, 1, "the rows already in its archived deck are known");
    assert_eq!(plan.comes_back, archived_names(&library));
    assert_ne!(plan.comes_back, Vec::<String>::new());
    imports.start(again, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, again), RunView::Done { .. }));
    assert_eq!(archived_names(&library), Vec::<String>::new());
    assert_eq!(cards_in(&library.lock().unwrap()), 4);
}

#[test]
fn a_file_imported_again_names_its_archived_collection_and_says_it_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let bytes = std::fs::read(csv(dir.path(), "made-up terms.csv", 3)).unwrap();
    import_whole(&imports, &library, "made-up terms.csv", &bytes);
    let collection = {
        let mut lib = library.lock().unwrap();
        let deck = lib.decks(&Day::utc(NOW)).unwrap()[0].id;
        lib.move_decks_to_new(&[deck], "Terms").unwrap();
        let collection = lib.collections().unwrap().remove(0);
        lib.set_archived(kata_core::event::EntityRef::Collection(collection.id), true).unwrap();
        collection.name
    };
    let grown = std::fs::read(csv(dir.path(), "made-up terms.csv", 4)).unwrap();
    let again = chosen(&imports, "made-up terms.csv", &grown);
    let plan = imports.plan(again, &PlanOptions::default(), library.as_ref()).unwrap();
    assert_eq!(plan.collections[0].name.as_ref(), Some(&collection));
    assert_eq!(plan.comes_back, [collection]);
    imports.start(again, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, again), RunView::Done { .. }));
    assert_eq!(archived_names(&library), Vec::<String>::new());
    assert_eq!(library.lock().unwrap().collections().unwrap().len(), 1);
}

/// A library whose every use panics, as a bug on the import thread would.
struct Panics;

impl LibraryAccess for Panics {
    fn with<T>(&self, _: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        panic!("a bug while importing");
    }
}

#[test]
fn a_panic_while_importing_ends_the_run_as_failed() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let id = imports.text("a,b\nc,d\n".into()).unwrap();
    let library = Mutex::new(open(dir.path()));
    let plan = imports.plan(id, &PlanOptions::default(), &library).unwrap();
    imports.start(id, plan.version, Arc::new(Panics)).unwrap();
    let RunView::Failed { message } = finished(&imports, id) else { panic!("not failed") };
    assert!(message.contains("went wrong"), "{message}");
}

#[test]
fn only_so_many_imports_are_open_at_once_and_the_oldest_idle_one_goes() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let first = imports.text("a,b\n".into()).unwrap();
    let mut ids = vec![first];
    for _ in 1..kata_app::import_session::MAX_OPEN {
        ids.push(imports.text("a,b\n".into()).unwrap());
    }
    let first_dir = imports.scratch_of(first).unwrap();
    let next = imports.text("a,b\n".into()).unwrap();
    assert!(imports.progress(first).is_err(), "the oldest is let go");
    assert!(!first_dir.exists());
    assert!(imports.progress(next).is_ok());
    assert!(imports.progress(ids[1]).is_ok());
}

#[test]
fn a_drop_the_screen_never_took_goes_when_another_lands() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let first = imports.drop_path(&csv(dir.path(), "one.csv", 2)).unwrap();
    let second = imports.drop_path(&csv(dir.path(), "two.csv", 2)).unwrap();
    assert!(imports.progress(first).is_err(), "the untaken drop is let go");
    assert_eq!(imports.take_dropped(), Some(second));
}

#[test]
fn only_the_latest_plan_can_be_imported() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let id = imports.text("a,b\nc,d\n".into()).unwrap();
    let library = Arc::new(Mutex::new(open(dir.path())));
    let first = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    let second = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    assert!(second.version > first.version);
    assert!(imports.start(id, first.version, Arc::clone(&library)).is_err(), "a plan no longer shown");
    imports.start(id, second.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Done { .. }));
}

#[test]
fn a_row_whose_card_was_edited_here_never_comes_in_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = csv(dir.path(), "vocabulary.csv", 3);
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let id = imports.drop_path(&path).unwrap();
    let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Done { .. }));
    {
        let mut lib = library.lock().unwrap();
        let deck = lib.decks(&Day::utc(NOW)).unwrap()[0].id;
        let card = lib.cards_page(deck, None, 10).unwrap()[0].id;
        lib.edit_card(card, vec![kata_core::event::CardField::Back("edited here".into())]).unwrap();
    }
    let again = imports.drop_path(&path).unwrap();
    assert_eq!(imports.plan(again, &PlanOptions::default(), library.as_ref()).unwrap().cards, 0);
}

#[test]
fn a_dropped_package_moved_or_changed_after_its_plan_is_refused_with_why() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kata-import/tests/fixtures/sample.mochi");
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let path = dir.path().join("deck.mochi");
    // Dropped and planned, then the file at its path moved or replaced.
    let planned = || {
        std::fs::copy(&fixture, &path).unwrap();
        let id = imports.drop_path(&path).unwrap();
        (id, imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap().version)
    };
    let refused = |id, version| match imports.start(id, version, Arc::clone(&library)) {
        Err(kata_app::commands::CommandError::Unreadable { message }) => {
            assert!(message.contains("moved or changed"), "{message}");
        }
        other => panic!("started anyway: {other:?}"),
    };
    let (id, version) = planned();
    std::fs::rename(&path, dir.path().join("moved.mochi")).unwrap();
    refused(id, version);

    let (id, version) = planned();
    let mut bytes = std::fs::read(&fixture).unwrap();
    bytes.extend_from_slice(b"another file now");
    std::fs::write(&path, bytes).unwrap();
    refused(id, version);

    // Left where it was, it imports.
    let (id, version) = planned();
    imports.start(id, version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Done { .. }));
}

/// The library held shut until the test opens it: an import started on it
/// stays running meanwhile.
struct Gate {
    library: Mutex<Library>,
    open: Mutex<bool>,
    opened: std::sync::Condvar,
}

impl LibraryAccess for Gate {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
        drop(open);
        f(&mut self.library.lock().unwrap())
    }
}

#[test]
fn a_second_import_waits_for_the_one_running() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Mutex::new(open(dir.path()));
    let first = imports.drop_path(&csv(dir.path(), "first.csv", 3)).unwrap();
    assert_eq!(imports.take_dropped(), Some(first));
    let second = imports.drop_path(&csv(dir.path(), "second.csv", 3)).unwrap();
    let first_plan = imports.plan(first, &PlanOptions::default(), &library).unwrap();
    let second_plan = imports.plan(second, &PlanOptions::default(), &library).unwrap();
    let gate = Arc::new(Gate { library, open: Mutex::new(false), opened: std::sync::Condvar::new() });
    imports.start(first, first_plan.version, Arc::clone(&gate)).unwrap();
    assert!(imports.start(second, second_plan.version, Arc::clone(&gate)).is_err(), "one import at a time");
    *gate.open.lock().unwrap() = true;
    gate.opened.notify_all();
    assert!(matches!(finished(&imports, first), RunView::Done { .. }));
    // Planned again now the first has written.
    let second_plan = imports.plan(second, &PlanOptions::default(), gate.as_ref()).unwrap();
    imports.start(second, second_plan.version, Arc::clone(&gate)).unwrap();
    assert!(matches!(finished(&imports, second), RunView::Done { .. }));
}

#[test]
fn a_plan_made_before_another_import_wrote_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let path = csv(dir.path(), "words.csv", 3);
    let first = imports.drop_path(&path).unwrap();
    assert_eq!(imports.take_dropped(), Some(first));
    let second = imports.drop_path(&path).unwrap();
    let first_plan = imports.plan(first, &PlanOptions::default(), library.as_ref()).unwrap();
    let second_plan = imports.plan(second, &PlanOptions::default(), library.as_ref()).unwrap();
    imports.start(first, first_plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, first), RunView::Done { .. }));
    assert!(
        imports.start(second, second_plan.version, Arc::clone(&library)).is_err(),
        "planned before the first wrote"
    );
    let again = imports.plan(second, &PlanOptions::default(), library.as_ref()).unwrap();
    assert_eq!(again.cards, 0);
    imports.start(second, again.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, second), RunView::Done { .. }));
    assert_eq!(cards_in(&library.lock().unwrap()), 3);
}

#[test]
fn an_import_let_go_while_writing_still_holds_the_next_back() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Mutex::new(open(dir.path()));
    let first = imports.drop_path(&csv(dir.path(), "first.csv", 3)).unwrap();
    assert_eq!(imports.take_dropped(), Some(first));
    let second = imports.drop_path(&csv(dir.path(), "second.csv", 3)).unwrap();
    let first_plan = imports.plan(first, &PlanOptions::default(), &library).unwrap();
    let gate = Arc::new(Gate { library, open: Mutex::new(false), opened: std::sync::Condvar::new() });
    imports.start(first, first_plan.version, Arc::clone(&gate)).unwrap();
    imports.forget(first);
    // Planned on a library of its own, since the first holds the gated one.
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let second_plan = imports.plan(second, &PlanOptions::default(), &Mutex::new(open(&other))).unwrap();
    assert!(
        imports.start(second, second_plan.version, Arc::clone(&gate)).is_err(),
        "the first is still writing"
    );
    *gate.open.lock().unwrap() = true;
    gate.opened.notify_all();
}

/// The options as the page sends them.
fn options(json: serde_json::Value) -> PlanOptions {
    serde_json::from_value(json).unwrap()
}

#[test]
fn the_table_takes_what_the_page_sends_and_sends_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let id = chosen(&imports, "words.csv", b"Term,Definition\nuno,one\ndos,two\ntres,three\n");
    let before = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    let sent = serde_json::to_value(&before.rows).unwrap();
    assert_eq!(sent.as_array().unwrap().len(), 2, "everything, then its one deck");
    assert_eq!(sent[1]["path"], serde_json::json!(["words"]));
    assert_eq!(sent[1]["tick"], "on");
    assert_eq!(sent[1]["kind"], serde_json::json!({ "value": "basic", "set": false, "differ": 0 }));

    let path = vec!["words".to_string()];
    let rows = imports.cards(id, &path, 1, 50, library.as_ref()).unwrap();
    assert_eq!(rows.iter().map(|r| r.front.as_str()).collect::<Vec<_>>(), ["dos", "tres"], "from the second");
    let key = rows[0].key.clone();
    let chosen = options(serde_json::json!({
        "decks": [
            { "path": [], "row": { "collection": { "name": " Languages " }, "tags": { "words": "add" } } },
            { "path": ["words"], "row": { "kind": "typed" } },
        ],
        "cards": { key.clone(): { "kind": "reversed", "tags": { "words": "out" } } },
    }));
    let plan = imports.plan(id, &chosen, library.as_ref()).unwrap();
    assert_eq!(plan.collections[0].name.as_deref(), Some("Languages"));
    let row = &serde_json::to_value(&plan.rows).unwrap()[1];
    assert_eq!(row["kind"], serde_json::json!({ "value": "typed", "set": true, "differ": 1 }));
    assert_eq!(
        row["tags"][0],
        serde_json::json!({ "name": "words", "cards": 3, "tick": "some", "added": "above" })
    );
    let card = imports.card(id, &path, &key, library.as_ref()).unwrap().expect("it can come in");
    assert_eq!((card.front.as_str(), card.back.as_str(), card.tags.len()), ("dos", "two", 0));
    let menu = imports.tags(id, &path, Some(&key)).unwrap();
    assert_eq!(serde_json::to_value(&menu).unwrap()[0]["tick"], "off", "left out, and still offered");
    assert_eq!(imports.card(id, &path, "no such card", library.as_ref()).unwrap(), None);

    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    let RunView::Done { summary } = finished(&imports, id) else { panic!("the import failed") };
    let into: Vec<&str> = summary.collections.iter().filter_map(|c| c.name.as_deref()).collect();
    assert_eq!(into, ["Languages"]);
    let [now] = summary.now_in.as_slice() else { panic!("{summary:?}") };
    assert_eq!(now.name.as_deref(), Some("Languages"));
    assert_eq!(now.id, summary.collections[0].id, "for its Open button");
}

#[test]
fn a_collection_deleted_since_it_was_chosen_is_no_choice() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let collection = library.lock().unwrap().create_collection("Languages").unwrap();
    let id = imports.text("uno,one\n".into()).unwrap();
    let into = options(serde_json::json!({
        "decks": [{ "path": [], "row": { "collection": { "id": collection.to_string() } } }],
    }));
    let plan = imports.plan(id, &into, library.as_ref()).unwrap();
    assert_eq!(plan.collections[0].id, Some(collection.to_string()));
    library.lock().unwrap().delete(kata_core::event::EntityRef::Collection(collection)).unwrap();
    let plan = imports.plan(id, &into, library.as_ref()).unwrap();
    assert_eq!((&plan.collections[0].name, &plan.collections[0].id), (&None, &None), "in none instead");
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Done { .. }));
}

#[test]
fn a_package_card_is_shown_as_its_import_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Mutex::new(open(dir.path()));
    let id = chosen(&imports, "sample.apkg", &fixture("sample-modern.apkg"));
    assert!(imports.cards(id, &[], 0, 50, &library).is_err(), "no plan yet");
    let plan = imports.plan(id, &PlanOptions::default(), &library).unwrap();
    let mut seen = 0;
    for row in plan.rows.iter().filter(|row| row.own > 0) {
        let cards = imports.cards(id, &row.path, 0, 200, &library).unwrap();
        assert_eq!(cards.len(), row.own as usize);
        for card in cards {
            assert!(!card.front.is_empty() && !card.front.contains("{{c"), "{card:?}");
            let shown = imports.card(id, &row.path, &card.key, &library).unwrap();
            assert_eq!(shown.is_some(), card.why.is_none(), "{card:?}");
            assert!(shown.is_none_or(|shown| shown.kind == card.kind));
            seen += 1;
        }
    }
    assert_eq!(seen, plan.rows[0].total);
}

#[test]
fn a_new_collection_is_shown_by_the_name_it_will_get() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    library.lock().unwrap().create_collection("Medicine").unwrap();
    let id = chosen(&imports, "Medicine.csv", b"uno,one\ndos,two\n");
    let names = |view: &kata_app::import_view::PlanView| -> Vec<Option<String>> {
        view.collections.iter().map(|c| c.name.clone()).collect()
    };
    // Asked for by name all the same (an archived one the page doesn't list).
    let asked = options(serde_json::json!({
        "decks": [{ "path": [], "row": { "collection": { "name": "Medicine" } } }],
    }));
    let plan = imports.plan(id, &asked, library.as_ref()).unwrap();
    assert_eq!(names(&plan), [Some("Medicine 2".to_string())]);
    assert_eq!(plan.rows[0].collection.value, Some(0));
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    let RunView::Done { summary } = finished(&imports, id) else { panic!("the import failed") };
    assert_eq!((summary.collections[0].name.as_deref(), summary.collections[0].at), (Some("Medicine 2"), 0));
}

#[test]
fn a_deck_can_be_told_to_go_in_no_collection_and_never_joins_another_files() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    import_whole(&imports, &library, "words.csv", b"uno,one\n");
    // Another file of the same name, with none of the first's rows.
    let id = chosen(&imports, "words.csv", b"dos,two\n");
    let asked = options(serde_json::json!({
        "decks": [
            { "path": [], "row": { "collection": { "name": "All" } } },
            { "path": ["words"], "row": { "collection": "nowhere" } },
        ],
    }));
    let plan = imports.plan(id, &asked, library.as_ref()).unwrap();
    assert_eq!((&plan.collections[0].name, plan.rows[1].collection.value), (&None, Some(0)));
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    let RunView::Done { summary } = finished(&imports, id) else { panic!("the import failed") };
    let [went] = summary.collections.as_slice() else { panic!("{summary:?}") };
    assert_eq!((&went.name, &went.id, went.at), (&None, &None, 0), "in no collection");
    let [now] = summary.now_in.as_slice() else { panic!("{summary:?}") };
    assert_eq!((&now.name, &now.id), (&None, &None));
    let lib = library.lock().unwrap();
    assert_eq!(lib.collections().unwrap(), []);
    let decks = lib.decks(&Day::utc(NOW)).unwrap();
    let decks: Vec<_> = decks.iter().map(|d| (d.name.as_str(), d.total)).collect();
    assert_eq!(decks, [("words", 1), ("words 2", 1)]);
}

#[test]
fn a_card_that_stays_as_it_is_shows_what_it_is_here() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let sheet: &[u8] = b"Term,Definition\nuno,one\ndos,two\n";
    let id = chosen(&imports, "words.csv", sheet);
    let plan = imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Done { .. }));
    let edit = |front: &str, back: &str| {
        let mut lib = library.lock().unwrap();
        let known = lib.sources("").unwrap();
        let card = known.values().map(|s| s.card).find(|&c| lib.card(c).unwrap().unwrap().front == "uno");
        lib.edit_card(card.unwrap(), vec![CardField::Front(front.into()), CardField::Back(back.into())])
            .unwrap();
    };
    edit("my own words", "mine");

    let id = chosen(&imports, "words.csv", sheet);
    imports.plan(id, &PlanOptions::default(), library.as_ref()).unwrap();
    let path = vec!["words".to_string()];
    let rows = imports.cards(id, &path, 0, 50, library.as_ref()).unwrap();
    assert_eq!(
        rows.iter().map(|r| (r.front.as_str(), r.takes)).collect::<Vec<_>>(),
        [("my own words", false), ("dos", false)]
    );
    let card = imports.card(id, &path, &rows[0].key, library.as_ref()).unwrap().unwrap();
    assert_eq!((card.front.as_str(), card.back.as_str(), card.images), ("my own words", "mine", 0));
}

/// Three rows, the last two with a word and no meaning but a note beside it.
const LACKING: &[u8] = b"Term,Definition,Note\nsol,sun,\nluna,,moon\nmar,,sea\n";

#[test]
fn cards_that_lack_a_side_are_listed_with_their_fields_and_settled() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Arc::new(Mutex::new(open(dir.path())));
    let id = chosen(&imports, "words.csv", LACKING);
    let sent = |view: &kata_app::import_view::PlanView| {
        let view = serde_json::to_value(view).unwrap();
        (view["cards"].clone(), view["checks"].clone(), view["skipped"].clone())
    };
    let roles = serde_json::json!(["front", "back", "skip"]);
    let plan = imports.plan(id, &options(serde_json::json!({ "roles": roles })), library.as_ref()).unwrap();
    let group = |asks: u32, together: u32| serde_json::json!([{ "type": "", "why": "emptyBack", "cards": 2, "asks": asks, "alone": [], "kept": together, "together": together }]);
    assert_eq!(sent(&plan), (1.into(), group(2, 0), serde_json::json!([])));

    let of = serde_json::from_value(serde_json::json!({ "type": "", "within": { "lacking": "emptyBack" } }));
    let of: NotesOf = of.unwrap();
    // A page that starts at a card looked for, and at the first to settle from a place on.
    let seek = |seek: Seek, from| {
        let page = imports.notes(id, &NotesOf { seek: Some(seek), ..of.clone() }, from, 1).unwrap();
        (page.from, page.notes.first().map(|note| note.key.clone()))
    };
    let (_, first) = seek(Seek::Asks, 0);
    let (at, second) = seek(Seek::Asks, 1);
    assert_eq!((at, seek(Seek::Card(second.clone().unwrap()), 0)), (1, (1, second.clone())));
    assert_ne!(first, second);
    assert_eq!(seek(Seek::Asks, 2), (2, None));
    let page = serde_json::to_value(imports.notes(id, &of, 0, 50).unwrap()).unwrap();
    assert_eq!(page["holding"], serde_json::json!([2, 0, 2]));
    let first = &page["notes"][0];
    assert_eq!(first["front"], "luna");
    assert_eq!(first["fields"][2], serde_json::json!({ "text": "moon", "picture": null, "held": "words" }));
    assert_eq!(first["sides"], serde_json::json!(["front", "back", "out"]));
    let key = first["key"].as_str().unwrap().to_owned();
    let path = vec!["words".to_string()];
    // Its deck's row counts them, and says where they start.
    let first_asking = serde_json::json!({ "key": key, "path": path, "type": "", "why": "emptyBack" });
    let asks = serde_json::json!({ "cards": 2, "first": first_asking });
    assert_eq!(serde_json::to_value(&plan.rows[1].asks).unwrap(), asks);
    let shown = imports.card(id, &path, &key, library.as_ref()).unwrap().unwrap();
    assert_eq!((&*shown.front, &*shown.back, shown.lacks.is_some()), ("luna", "", true));

    assert_eq!(first["given"], serde_json::Value::Null);

    // One asked about by itself is told with what its fields hold.
    let asked = options(
        serde_json::json!({ "roles": roles, "settled": { &key: { "why": "emptyBack", "settle": "asked" } } }),
    );
    let plan = imports.plan(id, &asked, library.as_ref()).unwrap();
    let alone = serde_json::json!([{ "key": key, "path": ["words"], "held": ["words", "nothing", "words"], "given": null }]);
    assert_eq!(sent(&plan).1[0]["alone"], alone);
    let settled = options(serde_json::json!({
        "roles": roles,
        "settled": { &key: { "why": "emptyBack", "settle": { "keep": { "back": { "field": 2 } } } } },
        "groups": [{ "type": "", "why": "emptyBack", "settle": "out", "except": [["another deck"]] }],
    }));
    let plan = imports.plan(id, &settled, library.as_ref()).unwrap();
    assert_eq!(sent(&plan), (2.into(), group(0, 1), serde_json::json!([])));
    assert_eq!(
        serde_json::to_value(&plan.rows[0].left).unwrap(),
        serde_json::json!([{ "type": "", "why": "emptyBack" }])
    );
    assert!(plan.rows.iter().all(|row| row.asks.is_none()));
    assert_eq!(plan.cards_at.iter().map(|at| &at.key).collect::<Vec<_>>(), [&key]);
    imports.start(id, plan.version, Arc::clone(&library)).unwrap();
    assert!(matches!(finished(&imports, id), RunView::Done { .. }));
    assert_eq!(cards_in(&library.lock().unwrap()), 2);
}

#[test]
fn a_files_pictures_show_before_they_are_imported() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Imports::new(dir.path().join("scratch"), Limits::DEFAULT);
    let library = Mutex::new(open(dir.path()));
    let id = chosen(&imports, "sample.apkg", &fixture("sample-modern.apkg"));
    let plan = imports.plan(id, &PlanOptions::default(), &library).unwrap();
    assert!(plan.in_file.images > 0 && plan.in_file.reviews > 0, "{:?}", plan.in_file);
    let mut seen = 0;
    for row in plan.rows.iter().filter(|row| row.own > 0) {
        for card in imports.cards(id, &row.path, 0, 200, &library).unwrap() {
            let Some(card) = imports.card(id, &row.path, &card.key, &library).unwrap() else { continue };
            let text = format!("{}{}{}", card.front, card.back, card.extra);
            for link in text.split("](media/").skip(1) {
                let name = link.split(')').next().unwrap();
                assert!(imports.picture(name).is_some(), "{name}");
                seen += 1;
            }
        }
        for t in &row.types {
            let of = serde_json::json!({ "type": t.id, "within": { "deck": row.path } });
            let page = imports.notes(id, &serde_json::from_value(of).unwrap(), 0, 200).unwrap();
            assert_eq!(page.notes.len(), t.own as usize);
        }
    }
    assert!(seen > 0, "no card showed a picture");
    assert!(imports.picture("../library.kata").is_none());
    let scratch = imports.scratch_of(id).unwrap();
    imports.forget(id);
    assert!(!scratch.exists(), "they go with the import");
}
