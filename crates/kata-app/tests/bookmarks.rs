// SPDX-License-Identifier: AGPL-3.0-or-later
//! The iPhone's sync folder, kept as a bookmark: made a folder again at
//! launch, refreshed when stale, and said to be missing when it's gone.
//! The bookmarks here are made up; the iPhone's own come from Files.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kata_app::state::LIBRARY_FILE;
use kata_app::sync::app::{Bookmarks, Resolved, SyncHandle};
use kata_app::sync::folder_choice::{FolderChoice, SyncSettings};
use kata_app::sync::status::SyncState;
use kata_core::clock::SystemClock;
use kata_core::ids::DeviceId;
use kata_core::store::Library;

/// Bookmarks as Files would give them back: `folder` for any but
/// "gone", with `fresh` when the kept one had gone stale.
struct Fake {
    folder: PathBuf,
    fresh: Option<Vec<u8>>,
    asked: Mutex<Vec<Vec<u8>>>,
}

impl Bookmarks for Fake {
    fn resolve(&self, bookmark: &[u8]) -> io::Result<Resolved> {
        self.asked.lock().unwrap().push(bookmark.to_vec());
        if bookmark == b"gone" {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the folder was deleted"));
        }
        Ok(Resolved { path: self.folder.clone(), fresh: self.fresh.clone() })
    }
}

/// A data folder with a library in it, and the writer study uses.
fn data_folder(dir: &Path) -> DeviceId {
    let lib = Library::open(&dir.join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    lib.device()
}

fn keep(dir: &Path, choice: FolderChoice, seen_format: bool) {
    let mut settings = SyncSettings::load(dir).unwrap();
    settings.choose(choice);
    settings.seen_format = seen_format;
    settings.save(dir).unwrap();
}

#[test]
fn a_kept_bookmark_syncs_through_its_folder_at_launch() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let folder = shared.path().join("Shared");
    std::fs::create_dir(&folder).unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"kept".to_vec()), false);
    let fake = Arc::new(Fake { folder: folder.clone(), fresh: None, asked: Mutex::default() });
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::clone(&fake) as Arc<dyn Bookmarks>);
    sync.opened(dir.path(), writer);
    sync.settle();
    assert_eq!(*fake.asked.lock().unwrap(), [b"kept".to_vec()]);
    let status = sync.status();
    assert_eq!(status.folder.as_deref(), Some("Shared \u{203a} Kata"), "its name, never its path");
    assert_eq!(status.state, SyncState::Synced, "{}", status.line);
    assert!(folder.join("Kata").join("format.json").is_file(), "synced into its Kata folder");
    assert_eq!(sync.backup_root(), Some(folder.join("Kata")));
    sync.stop();
}

#[test]
fn a_stale_bookmark_is_kept_fresh_and_the_folder_stays_known() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"stale".to_vec()), true);
    let fake = Arc::new(Fake {
        folder: shared.path().to_path_buf(),
        fresh: Some(b"fresh".to_vec()),
        asked: Mutex::default(),
    });
    let sync = SyncHandle::default();
    sync.bookmarks(fake);
    sync.opened(dir.path(), writer);
    sync.stop();
    let settings = SyncSettings::load(dir.path()).unwrap();
    assert_eq!(settings.choice, Some(FolderChoice::Bookmark(b"fresh".to_vec())));
    assert!(settings.seen_format, "the same folder, so still known to hold a format");
}

#[test]
fn a_bookmark_that_no_longer_resolves_says_the_folder_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    let fake = Fake { folder: PathBuf::from("/made/up"), fresh: None, asked: Mutex::default() };
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::new(fake));
    sync.opened(dir.path(), writer);
    sync.settle();
    let status = sync.status();
    // Missing at once: a bookmark that didn't resolve isn't a folder still
    // listing, so it doesn't wait out the first minute (and every return
    // to Kata tries the bookmark again).
    assert_eq!(status.state, SyncState::FolderGone, "{}", status.line);
    // Backups still run, beside the library.
    assert_eq!(sync.backup_root(), Some(dir.path().to_path_buf()));
    let made = std::fs::read_dir(dir.path().join("backups")).map_or(0, Iterator::count);
    assert_eq!(made, 1, "today's backup is made while the folder is missing");
    assert_eq!(
        SyncSettings::load(dir.path()).unwrap().choice,
        Some(FolderChoice::Bookmark(b"gone".to_vec())),
        "kept, so the folder can come back"
    );
    sync.stop();
}

#[test]
fn a_picked_folder_is_kept_as_its_bookmark() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let writer = data_folder(dir.path());
    let sync = SyncHandle::default();
    sync.opened(dir.path(), writer);
    sync.choose_bookmark(b"picked".to_vec(), shared.path()).unwrap();
    sync.settle();
    assert_eq!(
        SyncSettings::load(dir.path()).unwrap().choice,
        Some(FolderChoice::Bookmark(b"picked".to_vec()))
    );
    assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
    assert_eq!(sync.backup_root(), Some(shared.path().join("Kata")));
    sync.stop();
}

/// Bookmarks Files can't resolve until `ready`, as at a launch before
/// iCloud has started.
struct NotYet {
    folder: PathBuf,
    ready: std::sync::atomic::AtomicBool,
}

impl Bookmarks for NotYet {
    fn resolve(&self, _bookmark: &[u8]) -> io::Result<Resolved> {
        if self.ready.load(std::sync::atomic::Ordering::SeqCst) {
            Ok(Resolved { path: self.folder.clone(), fresh: None })
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, "iCloud hasn't started"))
        }
    }
}

#[test]
fn a_bookmark_that_resolves_later_syncs_when_kata_comes_to_the_front() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let folder = shared.path().join("Shared");
    std::fs::create_dir(&folder).unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"kept".to_vec()), false);
    let files = Arc::new(NotYet { folder: folder.clone(), ready: false.into() });
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::clone(&files) as Arc<dyn Bookmarks>);
    sync.opened(dir.path(), writer);
    sync.settle();
    assert!(!folder.join("Kata").join("format.json").exists());
    files.ready.store(true, std::sync::atomic::Ordering::SeqCst);
    sync.focus(true);
    sync.settle();
    let status = sync.status();
    assert_eq!(status.state, SyncState::Synced, "{}", status.line);
    assert!(folder.join("Kata").join("format.json").is_file(), "synced into its Kata folder");
    sync.stop();
}

/// "Use this folder" on a bookmark that can't be reached tries the
/// bookmark again; it never turns off the guard against writing into a
/// folder that was emptied or swapped meanwhile.
#[test]
fn use_this_folder_on_an_unreachable_bookmark_keeps_the_guard() {
    let dir = tempfile::tempdir().unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    let fake = Arc::new(Fake { folder: PathBuf::from("/made/up"), fresh: None, asked: Mutex::default() });
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::clone(&fake) as Arc<dyn Bookmarks>);
    sync.opened(dir.path(), writer);
    sync.settle();
    let asked = || fake.asked.lock().unwrap().len();
    assert_eq!(asked(), 1, "tried at launch");
    assert!(sync.use_folder().is_err(), "said to have failed");
    sync.settle();
    assert_eq!(asked(), 2, "tried again on the press");
    assert!(SyncSettings::load(dir.path()).unwrap().seen_format, "still guarded");
    assert_eq!(sync.status().state, SyncState::FolderGone);
    sync.focus(true);
    sync.settle();
    assert_eq!(asked(), 3, "still unreachable, so tried again at the next focus");
    sync.stop();
}

/// Files' answer for an old bookmark, held until the test lets it go.
struct Held {
    armed: std::sync::atomic::AtomicBool,
    asked: std::sync::mpsc::Sender<()>,
    answer: Mutex<std::sync::mpsc::Receiver<()>>,
    folder: PathBuf,
}

impl Bookmarks for Held {
    fn resolve(&self, bookmark: &[u8]) -> io::Result<Resolved> {
        if bookmark == b"gone" {
            if self.armed.load(std::sync::atomic::Ordering::SeqCst) {
                self.asked.send(()).unwrap();
                self.answer.lock().unwrap().recv().unwrap();
            }
            return Err(io::Error::new(io::ErrorKind::NotFound, "the folder was deleted"));
        }
        Ok(Resolved { path: self.folder.clone(), fresh: None })
    }
}

/// A folder chosen while the old, unreachable bookmark is being tried
/// again (Kata coming to the front as the picker closes) wins: the old
/// one's answer can't say the new folder is missing.
#[test]
fn a_choice_made_while_an_old_bookmark_is_retried_wins() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let folder = shared.path().join("Shared");
    std::fs::create_dir(&folder).unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"gone".to_vec()), false);
    let (asked, asking) = std::sync::mpsc::channel();
    let (answer, answering) = std::sync::mpsc::channel();
    let files =
        Arc::new(Held { armed: false.into(), asked, answer: Mutex::new(answering), folder: folder.clone() });
    let sync = Arc::new(SyncHandle::default());
    sync.bookmarks(Arc::clone(&files) as Arc<dyn Bookmarks>);
    sync.opened(dir.path(), writer);
    sync.settle();
    assert_eq!(sync.status().state, SyncState::FolderGone);
    files.armed.store(true, std::sync::atomic::Ordering::SeqCst);
    let front = std::thread::spawn({
        let sync = Arc::clone(&sync);
        move || sync.focus(true)
    });
    asking.recv().unwrap();
    let (chosen, choosing) = std::sync::mpsc::channel();
    let choose = std::thread::spawn({
        let (sync, folder) = (Arc::clone(&sync), folder.clone());
        move || {
            sync.choose_bookmark(b"new".to_vec(), &folder).unwrap();
            chosen.send(()).unwrap();
        }
    });
    // A choice that doesn't wait for the retry is made by now.
    let _ = choosing.recv_timeout(std::time::Duration::from_millis(500));
    answer.send(()).unwrap();
    front.join().unwrap();
    choose.join().unwrap();
    sync.settle();
    let status = sync.status();
    assert_eq!(status.state, SyncState::Synced, "{}", status.line);
    assert_eq!(status.folder.as_deref(), Some("Shared \u{203a} Kata"));
    sync.stop();
}

/// A bookmark still out of reach on a return to Kata is tried again, and
/// sync goes on as it was: no service stopped and started for nothing.
#[test]
fn a_bookmark_still_out_of_reach_keeps_sync_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let writer = data_folder(dir.path());
    keep(dir.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    let fake = Arc::new(Fake { folder: PathBuf::from("/made/up"), fresh: None, asked: Mutex::default() });
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::clone(&fake) as Arc<dyn Bookmarks>);
    sync.opened(dir.path(), writer);
    sync.settle();
    let started = sync.services_started();
    sync.focus(true);
    sync.focus(true);
    sync.settle();
    assert_eq!(fake.asked.lock().unwrap().len(), 3, "tried again on each return");
    assert_eq!(sync.services_started(), started, "the same service goes on");
    assert_eq!(sync.status().state, SyncState::FolderGone);
    sync.stop();
}

/// "Use this folder" pressed for a library another has opened in place of
/// changes nothing for the one open now.
#[test]
fn use_this_folder_for_a_library_switched_away_from_does_nothing() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let writer = data_folder(first.path());
    let other = data_folder(second.path());
    keep(first.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    keep(second.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    let fake = Arc::new(Fake { folder: PathBuf::from("/made/up"), fresh: None, asked: Mutex::default() });
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::clone(&fake) as Arc<dyn Bookmarks>);
    sync.opened(first.path(), writer);
    let page = sync.data_dir();
    sync.opened(second.path(), other);
    sync.settle();
    let asked = || fake.asked.lock().unwrap().len();
    assert_eq!(asked(), 2);
    sync.use_folder_for(page.as_deref()).unwrap();
    sync.settle();
    assert_eq!(asked(), 2, "not tried for the library open now");
    assert!(sync.use_folder_for(sync.data_dir().as_deref()).is_err(), "still unreachable");
    sync.settle();
    assert_eq!(asked(), 3, "pressed for the library open: tried again");
    sync.stop();
}

/// "Use this folder" pressed mid-switch, with no library open, does
/// nothing for the library that opens next.
#[test]
fn use_this_folder_pressed_mid_switch_does_nothing_for_the_next_library() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let writer = data_folder(first.path());
    let other = data_folder(second.path());
    keep(first.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    keep(second.path(), FolderChoice::Bookmark(b"gone".to_vec()), true);
    let fake = Arc::new(Fake { folder: PathBuf::from("/made/up"), fresh: None, asked: Mutex::default() });
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::clone(&fake) as Arc<dyn Bookmarks>);
    sync.opened(first.path(), writer);
    sync.closing();
    let page = sync.data_dir();
    sync.opened(second.path(), other);
    sync.settle();
    let asked = || fake.asked.lock().unwrap().len();
    assert_eq!(asked(), 2);
    sync.use_folder_for(page.as_deref()).unwrap();
    sync.settle();
    assert_eq!(asked(), 2, "not tried for the library opened since");
    sync.stop();
}

/// The iPhone's `Kata` folder, picked in Files, is the sync folder itself:
/// when picked, after a relaunch, and once its bookmark is made afresh.
#[test]
fn a_picked_kata_folder_is_the_sync_folder_itself() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let folder = shared.path().join("Kata");
    std::fs::create_dir(&folder).unwrap();
    let writer = data_folder(dir.path());
    let fake = Fake { folder: folder.clone(), fresh: Some(b"fresh".to_vec()), asked: Mutex::default() };
    let sync = SyncHandle::default();
    sync.bookmarks(Arc::new(fake));
    sync.opened(dir.path(), writer);
    sync.choose_bookmark(b"picked".to_vec(), &folder).unwrap();
    sync.settle();
    assert!(folder.join("format.json").is_file());
    sync.stop();
    for _ in 0..2 {
        sync.opened(dir.path(), writer);
        sync.settle();
        assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
        assert_eq!(sync.backup_root(), Some(folder.clone()));
        sync.stop();
    }
    assert!(!folder.join("Kata").exists(), "no Kata folder inside it");
}
