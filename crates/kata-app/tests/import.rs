// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Import screen's imports: a dropped file stays here, scratch folders
//! go, and an import cut short by a quit finishes when it's done again.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kata_app::import_session::{ImportId, Imports};
use kata_app::import_view::{PlanOptions, RunView};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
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
    let link = dir.path().join("link.csv");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert_eq!(imports.drop_path(&link), None, "a link");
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

    // A folder left by an import cut short goes when the app next opens.
    let left = imports.begin("again.csv", 4).unwrap();
    let left = imports.scratch_of(left).unwrap();
    drop(imports);
    assert!(left.is_dir());
    let _imports = Imports::new(scratch, Limits::DEFAULT);
    assert!(!left.exists());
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
fn an_import_after_a_quit_mid_import_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().join("scratch");
    let path = csv(dir.path(), "vocabulary.csv", 1_200);

    let imports = Imports::new(scratch.clone(), Limits::DEFAULT);
    let killed = Arc::new(Killed { library: Mutex::new(open(dir.path())), left: AtomicI32::new(i32::MAX) });
    let id = imports.drop_path(&path).unwrap();
    assert_eq!(imports.plan(id, &PlanOptions::default(), killed.as_ref()).unwrap().cards, 1_200);
    // The start time, then one batch; killed before the second.
    killed.left.store(2, Ordering::SeqCst);
    imports.start(id, Arc::clone(&killed)).unwrap();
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
    imports.start(id, Arc::clone(&library)).unwrap();
    let RunView::Done { summary } = finished(&imports, id) else { panic!("the import failed") };
    assert_eq!(summary.added, 700);
    assert_eq!(summary.stopped_at, None);
    let lib = library.lock().unwrap();
    assert_eq!(cards_in(&lib), 1_200);
    assert_eq!(lib.collections().unwrap().len(), 1, "the rest joins the same collection");
}
