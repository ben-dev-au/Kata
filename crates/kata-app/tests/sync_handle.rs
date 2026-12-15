// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's handle on sync: a pause held while the library is rewound.

use std::path::Path;
use std::sync::Arc;

use kata_app::state::LIBRARY_FILE;
use kata_app::sync::app::SyncHandle;
use kata_app::sync::folder_choice::{FolderChoice, SyncSettings};
use kata_core::clock::SystemClock;
use kata_core::store::Library;

fn files_in(dir: &Path) -> usize {
    walk(dir)
}

fn walk(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .map(|e| e.unwrap().path())
            .map(|p| if p.is_dir() { walk(&p) } else { 1 })
            .sum()
    })
}

#[test]
fn a_held_pause_runs_no_round_until_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let mut study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(shared.path().to_path_buf()));
    settings.save(dir.path()).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    sync.settle();
    let root = shared.path().join("Kata");
    let before = files_in(&root);
    assert!(before > 0, "the first round wrote the folder");
    let held = sync.pause();
    study.create_deck("Made while paused", None).unwrap();
    sync.now();
    sync.settle();
    assert_eq!(files_in(&root), before, "no round while held");
    drop(held);
    sync.now();
    sync.settle();
    assert!(files_in(&root) > before, "the round runs once let go");
    sync.stop();
}

/// A pause outlasts a restart: the service that starts while it is held
/// (another folder chosen, a bookmark tried again) runs no round either.
#[test]
fn a_held_pause_holds_a_service_started_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    sync.choose(first.path()).unwrap();
    sync.settle();
    let held = sync.pause();
    sync.choose(second.path()).unwrap();
    sync.now();
    sync.settle();
    let root = second.path().join("Kata");
    assert_eq!(files_in(&root), 0, "no round while held");
    drop(held);
    sync.now();
    sync.settle();
    assert!(files_in(&root) > 0, "the round runs once let go");
    sync.stop();
}

#[test]
fn a_chosen_folder_deleted_meanwhile_isnt_made_again_at_launch() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata sync");
    std::fs::create_dir(&chosen).unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(chosen.clone()));
    settings.save(dir.path()).unwrap();
    let sync = SyncHandle::default();
    sync.opened(dir.path(), study.device());
    sync.settle();
    sync.stop();
    assert!(chosen.join("Kata").join("format.json").is_file());
    // Deleted while Kata was closed.
    std::fs::remove_dir_all(&chosen).unwrap();
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert!(!chosen.exists(), "the chosen folder isn't made again");
    sync.stop();
}

#[test]
fn a_choice_that_cant_be_kept_changes_nothing() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let sync = SyncHandle::default();
    sync.opened(dir.path(), study.device());
    sync.choose(first.path()).unwrap();
    sync.settle();
    // The data folder can't be written for now.
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let kept = sync.choose(second.path());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(kept.is_err(), "the page hears it wasn't kept");
    sync.settle();
    assert_eq!(sync.status().folder.as_deref(), first.path().file_name().and_then(|n| n.to_str()), "still the first");
    assert!(!second.path().join("Kata").exists(), "nothing written to the second");
    assert_eq!(
        SyncSettings::load(dir.path()).unwrap().choice,
        Some(FolderChoice::Path(first.path().to_path_buf()))
    );
    sync.stop();
}

/// A chosen folder missing at launch (a drive not yet mounted) is watched
/// once it is there and Kata comes to the front, so changes from other
/// devices don't wait for the safety round all session.
#[test]
fn a_folder_that_comes_back_is_watched_from_the_next_focus() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata sync");
    std::fs::create_dir(&chosen).unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(chosen.clone()));
    settings.save(dir.path()).unwrap();
    std::fs::remove_dir(&chosen).unwrap();
    let sync = SyncHandle::default();
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert!(!sync.watching(), "nothing to watch yet");
    // The drive is mounted, its Kata folder with it.
    std::fs::create_dir_all(chosen.join("Kata")).unwrap();
    sync.focus(true);
    assert!(sync.watching());
    sync.stop();
}
