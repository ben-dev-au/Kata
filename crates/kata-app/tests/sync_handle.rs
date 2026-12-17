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
        entries.map(|e| e.unwrap().path()).map(|p| if p.is_dir() { walk(&p) } else { 1 }).sum()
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
    assert_eq!(
        sync.status().folder.as_deref(),
        first.path().file_name().and_then(|n| n.to_str()),
        "still the first"
    );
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

/// The folder sync was asked to use, kept in sync.json, couldn't be read
/// at launch: sync starts on the device alone, and the next return to
/// Kata reads it again and syncs, even if reading it fails once more first.
#[test]
fn a_choice_that_couldnt_be_read_is_read_again_on_return() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    // A folder where the file belongs: reading it fails, as a bad disk does.
    std::fs::create_dir(dir.path().join("sync.json")).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert_eq!(sync.status().folder, None);
    sync.focus(true);
    sync.settle();
    assert_eq!(sync.status().folder, None, "still unreadable");
    std::fs::remove_dir(dir.path().join("sync.json")).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(shared.path().to_path_buf()));
    settings.save(dir.path()).unwrap();
    sync.focus(true);
    sync.settle();
    assert!(sync.status().folder.is_some(), "read again, and syncing");
    sync.stop();
}

/// Backups are listed from the folder sync uses, whatever reading the
/// choice again finds.
#[test]
fn backups_are_listed_from_the_folder_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    sync.choose(shared.path()).unwrap();
    sync.settle();
    std::fs::remove_file(dir.path().join("sync.json")).unwrap();
    std::fs::create_dir(dir.path().join("sync.json")).unwrap();
    assert_eq!(sync.backup_root(), Some(shared.path().join("Kata")));
    sync.stop();
}

/// A folder picked for one library while another opened in its place (the
/// picker was up during a switch) is kept for neither: nothing changes.
#[test]
fn a_choice_made_for_a_library_switched_away_from_changes_nothing() {
    let main = tempfile::tempdir().unwrap();
    let restored = tempfile::tempdir().unwrap();
    let picked = tempfile::tempdir().unwrap();
    let study = Library::open(&main.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let other = Library::open(&restored.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let mut settings = SyncSettings::load(restored.path()).unwrap();
    settings.choose(FolderChoice::DeviceOnly);
    settings.save(restored.path()).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(main.path(), study.device());
    let asked = sync.data_dir();
    sync.opened(restored.path(), other.device());
    let refused = sync.choose_for(asked.as_deref(), picked.path());
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(SyncSettings::load(restored.path()).unwrap().choice, Some(FolderChoice::DeviceOnly));
    assert_eq!(sync.status().folder, None, "the library open still syncs as it did");
    let mine = sync.choose_for(sync.data_dir().as_deref(), picked.path());
    assert!(mine.is_ok(), "asked about the library open: kept {mine:?}");
    sync.stop();
}

/// Once a switch lets the library go, nothing starts sync on it again: a
/// return to Kata that would read the choice again, or a choice made, in
/// the moment before the next library opens.
#[test]
fn nothing_starts_sync_on_a_library_closed_for_a_switch() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    std::fs::create_dir(dir.path().join("sync.json")).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    let asked = sync.data_dir();
    sync.closing();
    std::fs::remove_dir(dir.path().join("sync.json")).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(shared.path().to_path_buf()));
    settings.save(dir.path()).unwrap();
    sync.focus(true);
    sync.settle();
    assert_eq!(sync.status().folder, None, "not read again for a library let go");
    assert!(sync.choose_for(asked.as_deref(), shared.path()).is_err(), "a choice for it is refused");
    assert_eq!(sync.status().folder, None);
    sync.stop();
}

/// A choice made after the kept one couldn't be read at launch stands: it
/// isn't read again on return, so a read that fails then doesn't undo it.
#[test]
fn a_choice_made_after_an_unread_launch_isnt_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    std::fs::create_dir(dir.path().join("sync.json")).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    std::fs::remove_dir(dir.path().join("sync.json")).unwrap();
    sync.choose(shared.path()).unwrap();
    sync.settle();
    assert!(sync.status().folder.is_some());
    std::fs::remove_file(dir.path().join("sync.json")).unwrap();
    std::fs::create_dir(dir.path().join("sync.json")).unwrap();
    sync.focus(true);
    sync.settle();
    assert!(sync.status().folder.is_some(), "still syncing to the folder chosen");
    sync.stop();
}

/// A choice that couldn't be kept, made while the kept one couldn't be
/// read, leaves it to be read again on return, as before.
#[test]
fn a_choice_not_kept_leaves_an_unread_one_to_be_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let kept = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    std::fs::create_dir(dir.path().join("sync.json")).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), study.device());
    assert!(sync.choose(first.path()).is_err(), "nowhere to keep it");
    std::fs::remove_dir(dir.path().join("sync.json")).unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(kept.path().to_path_buf()));
    settings.save(dir.path()).unwrap();
    sync.focus(true);
    sync.settle();
    assert!(sync.status().folder.is_some(), "read again, and syncing");
    sync.stop();
}

/// A choice asked for in the moment a switch has let one library go and
/// the next isn't open yet names no library: once the next opens, it is
/// refused, not kept for it.
#[test]
fn a_choice_asked_for_mid_switch_isnt_kept_for_the_library_opened() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let picked = tempfile::tempdir().unwrap();
    let a = Library::open(&first.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let b = Library::open(&second.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let mut settings = SyncSettings::load(second.path()).unwrap();
    settings.choose(FolderChoice::DeviceOnly);
    settings.save(second.path()).unwrap();
    let sync = Arc::new(SyncHandle::default());
    sync.opened(first.path(), a.device());
    sync.closing();
    let asked = sync.data_dir();
    sync.opened(second.path(), b.device());
    assert!(sync.choose_for(asked.as_deref(), picked.path()).is_err());
    assert!(sync.device_only_for(asked.as_deref()).is_err());
    assert_eq!(SyncSettings::load(second.path()).unwrap().choice, Some(FolderChoice::DeviceOnly));
    assert_eq!(sync.status().folder, None);
    sync.stop();
}
