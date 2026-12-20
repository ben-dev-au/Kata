// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's handle on sync: a pause held while the library is rewound.

use std::path::Path;
use std::sync::Arc;

use kata_app::state::LIBRARY_FILE;
use kata_app::sync::app::SyncHandle;
use kata_app::sync::folder_choice::{FolderChoice, SyncSettings};
use kata_app::sync::status::SyncState;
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
        sync.status().folder,
        first.path().file_name().map(|n| format!("{} \u{203a} Kata", n.to_string_lossy())),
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

/// A library of its own in a new data folder, with its handle on sync.
fn device() -> (tempfile::TempDir, Library, SyncHandle) {
    let dir = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let sync = SyncHandle::default();
    sync.opened(dir.path(), study.device());
    sync.settle();
    (dir, study, sync)
}

fn round(sync: &SyncHandle) {
    sync.now();
    sync.settle();
}

/// One device picks the shared folder, and another the `Kata` folder Kata
/// made in it: both sync in that one folder.
#[test]
fn picking_the_kata_folder_or_the_one_it_is_in_meets_in_one_place() {
    let shared = tempfile::tempdir().unwrap();
    let drive = shared.path().join("Drive");
    std::fs::create_dir(&drive).unwrap();
    let (_a_dir, mut a, a_sync) = device();
    let (_b_dir, b, b_sync) = device();
    a.create_deck("Made-up deck", None).unwrap();
    a_sync.choose(&drive).unwrap();
    a_sync.settle();
    b_sync.choose(&drive.join("Kata")).unwrap();
    b_sync.settle();
    round(&b_sync);
    assert!(!drive.join("Kata").join("Kata").exists(), "no Kata folder inside the Kata folder");
    assert_eq!(b.decks(&kata_core::day::Day::utc(0)).unwrap().len(), 1, "the deck came in");
    assert_eq!(a_sync.status().folder.as_deref(), Some("Drive \u{203a} Kata"));
    assert_eq!(b_sync.status().folder, a_sync.status().folder, "both name the one folder");
    assert_eq!(b_sync.backup_root(), Some(drive.join("Kata")));
    a_sync.stop();
    b_sync.stop();
}

/// A `Kata` folder made by hand, spelled another way and holding other
/// things, is used as it is, and what else it holds is left alone.
#[test]
fn a_kata_folder_made_by_hand_is_used_and_its_other_files_stay() {
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("kata");
    std::fs::create_dir_all(chosen.join("Kata")).unwrap();
    std::fs::write(chosen.join("Made-up notes.txt"), b"mine").unwrap();
    std::fs::write(chosen.join("Kata").join("kept.txt"), b"also mine").unwrap();
    let (dir, study, sync) = device();
    sync.choose(&chosen).unwrap();
    sync.settle();
    round(&sync);
    assert!(chosen.join("format.json").is_file(), "synced in the folder itself");
    sync.stop();
    // The same folder after Kata is closed and opened.
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert_eq!(sync.backup_root(), Some(chosen.clone()));
    sync.stop();
    assert_eq!(std::fs::read(chosen.join("Made-up notes.txt")).unwrap(), b"mine");
    assert_eq!(files_in(&chosen.join("Kata")), 1, "nothing written one folder down");
}

/// One made by hand as `kata` is found from the folder it is in too, so
/// where names are told apart by case no second one is made beside it.
#[test]
fn a_kata_folder_spelled_another_way_is_found_from_the_folder_it_is_in() {
    let shared = tempfile::tempdir().unwrap();
    std::fs::create_dir(shared.path().join("kata")).unwrap();
    let (_dir, _study, sync) = device();
    sync.choose(shared.path()).unwrap();
    sync.settle();
    assert_eq!(sync.backup_root(), Some(shared.path().join("kata")), "under the name it has");
    assert!(shared.path().join("kata").join("format.json").is_file());
    sync.stop();
}

/// A folder synced before whose `Kata` folder isn't listed at launch (iCloud
/// still starting, or the folder gone) has none made for it: where names are
/// told apart by case, that could be a second one beside the real `kata`.
#[test]
fn a_known_folder_not_listed_at_launch_has_no_kata_folder_made() {
    let shared = tempfile::tempdir().unwrap();
    let away = tempfile::tempdir().unwrap();
    let used = shared.path().join("kata");
    std::fs::create_dir(&used).unwrap();
    let (dir, study, sync) = device();
    sync.choose(shared.path()).unwrap();
    sync.settle();
    sync.stop();
    std::fs::rename(&used, away.path().join("kata")).unwrap();
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert_eq!(std::fs::read_dir(shared.path()).unwrap().count(), 0, "nothing made in it");
    // Listed now: it goes on there.
    std::fs::rename(away.path().join("kata"), &used).unwrap();
    round(&sync);
    assert_eq!(sync.backup_root(), Some(used));
    assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
    sync.stop();
}

/// The `Kata` folder in the one picked is settled once, as it is picked: one
/// that turns up later under another spelling may hold other cards, and is
/// never moved to without being asked.
#[test]
fn a_kata_folder_that_turns_up_later_is_never_moved_to() {
    let shared = tempfile::tempdir().unwrap();
    let used = shared.path().join("kata");
    std::fs::create_dir(&used).unwrap();
    let (dir, study, sync) = device();
    sync.choose(shared.path()).unwrap();
    sync.settle();
    sync.stop();
    std::fs::remove_dir_all(&used).unwrap();
    std::fs::create_dir(shared.path().join("Kata")).unwrap();
    sync.opened(dir.path(), study.device());
    sync.settle();
    sync.focus(true);
    sync.settle();
    assert_eq!(sync.backup_root(), Some(used), "still the one it used");
    sync.stop();
}

/// A `Kata` folder picked itself that goes before its first round is said
/// to be missing, not made again; made again once the person says to use it.
#[test]
fn a_picked_kata_folder_gone_before_its_first_round_is_missing() {
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata");
    std::fs::create_dir(&chosen).unwrap();
    let (_dir, _study, sync) = device();
    let sync = Arc::new(sync);
    let held = sync.pause();
    sync.choose(&chosen).unwrap();
    std::fs::remove_dir(&chosen).unwrap();
    drop(held);
    round(&sync);
    assert!(!chosen.exists(), "not made again");
    assert_eq!(sync.status().state, SyncState::FolderGone);
    sync.use_folder().unwrap();
    sync.settle();
    assert!(chosen.join("format.json").is_file(), "asked for, so made");
    assert!(!chosen.join("Kata").exists());
    assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
    sync.stop();
}

/// Use this folder, pressed while the folder it goes in is away (a drive
/// not mounted), changes nothing it keeps, so sync goes on in the same
/// folder once it is back, and none is made beside it.
#[test]
fn use_this_folder_with_its_drive_away_changes_nothing() {
    let shared = tempfile::tempdir().unwrap();
    let (drive, away) = (shared.path().join("Drive"), shared.path().join("away"));
    std::fs::create_dir_all(drive.join("kata")).unwrap();
    let (dir, _study, sync) = device();
    let sync = Arc::new(sync);
    let held = sync.pause();
    sync.choose(&drive).unwrap();
    std::fs::rename(&drive, &away).unwrap();
    drop(held);
    round(&sync);
    assert_eq!(sync.status().state, SyncState::FolderGone);
    let before = std::fs::read(dir.path().join("sync.json")).unwrap();
    assert!(sync.use_folder().is_err(), "said to have failed");
    assert_eq!(std::fs::read(dir.path().join("sync.json")).unwrap(), before);
    assert!(!drive.exists());
    std::fs::rename(&away, &drive).unwrap();
    round(&sync);
    assert_eq!(sync.backup_root(), Some(drive.join("kata")));
    assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
    sync.stop();
}

/// The folder made again, but the choice not kept: it was used as asked, so
/// nothing is said to have failed, and it is kept once it can be.
#[test]
fn use_this_folder_goes_on_though_the_choice_isnt_kept() {
    for guard_up in [false, true] {
        let shared = tempfile::tempdir().unwrap();
        let chosen = shared.path().join("Kata");
        std::fs::create_dir(&chosen).unwrap();
        let (dir, _study, sync) = device();
        let sync = Arc::new(sync);
        let held = sync.pause();
        sync.choose(&chosen).unwrap();
        std::fs::remove_dir(&chosen).unwrap();
        drop(held);
        round(&sync);
        assert_eq!(sync.status().state, SyncState::FolderGone);
        // The guard as the file has it, and up if an earlier run had synced.
        let mut kept = SyncSettings::load(dir.path()).unwrap();
        kept.seen_format = guard_up;
        kept.save(dir.path()).unwrap();
        // Where the settings are written first: in the way, so none are kept.
        let in_the_way = dir.path().join(".sync.json.new");
        std::fs::create_dir(&in_the_way).unwrap();
        sync.use_folder().unwrap();
        sync.settle();
        assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
        assert!(chosen.join("format.json").is_file());
        std::fs::remove_dir(&in_the_way).unwrap();
        round(&sync);
        assert!(SyncSettings::load(dir.path()).unwrap().seen_format, "the guard is up for the next launch");
        sync.stop();
    }
}

/// A choice used but not saved yet is gone on with when the next one can't
/// be saved either, rather than the older one in the file.
#[test]
fn a_choice_that_isnt_kept_leaves_an_unsaved_one_as_it_was() {
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata");
    std::fs::create_dir(&chosen).unwrap();
    let (dir, _study, sync) = device();
    let sync = Arc::new(sync);
    let held = sync.pause();
    sync.choose(&chosen).unwrap();
    std::fs::remove_dir(&chosen).unwrap();
    drop(held);
    round(&sync);
    assert_eq!(sync.status().state, SyncState::FolderGone);
    // The guard as an earlier run that had synced would leave it.
    let mut kept = SyncSettings::load(dir.path()).unwrap();
    kept.seen_format = true;
    kept.save(dir.path()).unwrap();
    // Where the settings are written first: in the way, so none are kept.
    std::fs::create_dir(dir.path().join(".sync.json.new")).unwrap();
    let held = sync.pause();
    sync.use_folder().unwrap();
    assert!(sync.device_only().is_err());
    drop(held);
    round(&sync);
    assert_eq!(sync.status().state, SyncState::Synced, "{}", sync.status().line);
    assert!(chosen.join("format.json").is_file());
    sync.stop();
}

/// Cards that come in a round stopped by a damaged `format.json` came in.
#[test]
fn a_round_that_stops_after_bringing_cards_in_says_it_brought_them() {
    let shared = tempfile::tempdir().unwrap();
    let (root, aside) = (shared.path().join("Kata"), shared.path().join("aside"));
    let (_a_dir, mut a, a_sync) = device();
    a.create_deck("Made-up deck", None).unwrap();
    a_sync.choose(shared.path()).unwrap();
    a_sync.settle();
    a_sync.stop();
    std::fs::rename(root.join("log"), &aside).unwrap();
    std::fs::write(root.join("format.json"), b"damaged").unwrap();
    let (_b_dir, _b, b_sync) = device();
    b_sync.choose(shared.path()).unwrap();
    b_sync.settle();
    for _ in 0..3 {
        round(&b_sync);
    }
    let status = b_sync.status();
    assert!(matches!(status.state, SyncState::Damaged { .. }), "{:?}", status.state);
    assert_eq!(status.brought_ms, None);
    std::fs::rename(&aside, root.join("log")).unwrap();
    round(&b_sync);
    assert!(b_sync.status().brought_ms.is_some());
    b_sync.stop();
}

/// A file given up on that no other device can be asked for (the folder
/// can't be written to) may hold cards, so the folder isn't said to be empty.
#[test]
fn a_file_given_up_on_leaves_the_folder_not_all_read() {
    let shared = tempfile::tempdir().unwrap();
    let root = shared.path().join("Kata");
    let (_a_dir, mut a, a_sync) = device();
    a.create_deck("Made-up deck", None).unwrap();
    a_sync.choose(shared.path()).unwrap();
    a_sync.settle();
    a_sync.stop();
    let writer = std::fs::read_dir(root.join("log")).unwrap().next().unwrap().unwrap().path();
    for segment in std::fs::read_dir(writer).unwrap() {
        let segment = segment.unwrap().path();
        let damaged = vec![b'x'; usize::try_from(segment.metadata().unwrap().len()).unwrap()];
        std::fs::write(segment, damaged).unwrap();
    }
    std::fs::write(root.join("wanted"), b"in the way").unwrap();
    let (_b_dir, _b, b_sync) = device();
    b_sync.choose(shared.path()).unwrap();
    b_sync.settle();
    for _ in 0..3 {
        round(&b_sync);
    }
    let status = b_sync.status();
    assert_eq!(status.state, SyncState::Synced, "{}", status.line);
    assert!(status.unread);
    b_sync.stop();
}

/// A folder that can't all be read is said to be so, so an empty library is
/// never taken for an empty folder. What it can't write there is no such case.
#[test]
fn a_folder_that_cant_all_be_read_is_said_to_be_so() {
    use std::os::unix::fs::PermissionsExt as _;
    let shared = tempfile::tempdir().unwrap();
    let (_a_dir, mut a, a_sync) = device();
    a.create_deck("Made-up deck", None).unwrap();
    a_sync.choose(shared.path()).unwrap();
    a_sync.settle();
    assert!(!a_sync.status().unread);
    a_sync.stop();
    let log = shared.path().join("Kata").join("log");
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o000)).unwrap();
    let (_b_dir, _b, b_sync) = device();
    b_sync.choose(shared.path()).unwrap();
    b_sync.settle();
    let unread = b_sync.status().unread;
    b_sync.stop();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(unread);
    // A file where the backups go: none can be made, but every card is read.
    let backups = shared.path().join("Kata").join("backups");
    std::fs::remove_dir_all(&backups).unwrap();
    std::fs::write(&backups, b"in the way").unwrap();
    let (_c_dir, _c, c_sync) = device();
    c_sync.choose(shared.path()).unwrap();
    c_sync.settle();
    assert!(!c_sync.status().unread);
    assert!(c_sync.status().brought_ms.is_some(), "the deck came in");
    let brought = c_sync.status().brought_ms;
    round(&c_sync);
    assert_eq!(c_sync.status().brought_ms, brought, "kept through a round that brought nothing");
    c_sync.stop();
}

/// A choice kept before a `Kata` folder could be used as it is goes on in
/// the folder it has been syncing in, so no device moves on its own.
#[test]
fn a_kata_folder_chosen_before_goes_on_where_it_was() {
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata");
    std::fs::create_dir(&chosen).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let study = Library::open(&dir.path().join(LIBRARY_FILE), Box::new(SystemClock)).unwrap();
    let kept = serde_json::json!({
        "install": "0193a4f0-1c2d-7e3f-8a9b-0c1d2e3f4a5b",
        "choice": { "path": chosen },
        "seenFormat": false,
    });
    std::fs::write(dir.path().join("sync.json"), kept.to_string()).unwrap();
    let sync = SyncHandle::default();
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert!(chosen.join("Kata").join("format.json").is_file(), "still one folder down");
    assert!(!chosen.join("format.json").exists());
    assert_eq!(sync.backup_root(), Some(chosen.join("Kata")));
    // Chosen again, it is used as it is.
    sync.choose(&chosen).unwrap();
    sync.settle();
    assert!(chosen.join("format.json").is_file());
    sync.stop();
}

/// Two devices syncing one `Kata` folder too deep choose again, each its
/// own way: every deck is in the one folder, whichever moves first, and the
/// old folder is left as it was.
#[test]
fn devices_one_kata_folder_too_deep_move_up_with_their_cards() {
    let shared = tempfile::tempdir().unwrap();
    let drive = shared.path().join("Drive");
    let outer = drive.join("Kata");
    let inner = outer.join("Kata");
    std::fs::create_dir_all(&inner).unwrap();
    let decks = |lib: &Library| lib.decks(&kata_core::day::Day::utc(0)).unwrap().len();
    let (_a_dir, mut a, a_sync) = device();
    let (_b_dir, mut b, b_sync) = device();
    a.create_deck("Made on one", None).unwrap();
    b.create_deck("Made on the other", None).unwrap();
    for sync in [&a_sync, &b_sync] {
        sync.choose(&inner).unwrap();
        sync.settle();
    }
    round(&a_sync);
    assert_eq!((decks(&a), decks(&b)), (2, 2), "both in step in the inner folder");
    let left = files_in(&inner);
    a_sync.choose(&drive).unwrap();
    a_sync.settle();
    // Made while the two sync in different folders.
    b.create_deck("Made in between", None).unwrap();
    b_sync.choose(&outer).unwrap();
    b_sync.settle();
    round(&b_sync);
    round(&a_sync);
    assert_eq!((decks(&a), decks(&b)), (3, 3));
    assert_eq!(a_sync.backup_root(), b_sync.backup_root());
    assert!(files_in(&inner) >= left, "nothing in the old folder is removed");
    a_sync.stop();
    b_sync.stop();
    // A device new to the folder finds them all in it.
    let (_c_dir, c, c_sync) = device();
    c_sync.choose(&drive).unwrap();
    c_sync.settle();
    round(&c_sync);
    assert_eq!(decks(&c), 3, "the one folder holds every deck");
    c_sync.stop();
}

/// A choice that can't be kept goes back to the folder before it, in the
/// same place.
#[test]
fn a_kata_folder_stays_in_use_when_another_choice_cant_be_kept() {
    use std::os::unix::fs::PermissionsExt as _;
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata");
    std::fs::create_dir(&chosen).unwrap();
    let other = tempfile::tempdir().unwrap();
    let (dir, _study, sync) = device();
    sync.choose(&chosen).unwrap();
    sync.settle();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let kept = sync.choose(other.path());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(kept.is_err());
    sync.settle();
    assert_eq!(sync.backup_root(), Some(chosen.clone()));
    assert!(!chosen.join("Kata").exists());
    sync.stop();
}

#[test]
fn a_kata_folder_deleted_meanwhile_isnt_made_again_at_launch() {
    let shared = tempfile::tempdir().unwrap();
    let chosen = shared.path().join("Kata");
    std::fs::create_dir(&chosen).unwrap();
    let (dir, study, sync) = device();
    sync.choose(&chosen).unwrap();
    sync.settle();
    sync.stop();
    assert!(chosen.join("format.json").is_file());
    std::fs::remove_dir_all(&chosen).unwrap();
    sync.opened(dir.path(), study.device());
    sync.settle();
    assert!(!chosen.exists(), "the chosen folder isn't made again");
    sync.stop();
}

/// A link picked is followed once, as it is picked: the folder it leads to
/// is the one kept, so a link called Kata isn't refused as a sync folder.
#[test]
fn a_picked_link_is_kept_as_the_folder_it_leads_to() {
    let shared = tempfile::tempdir().unwrap();
    let real = shared.path().join("Drive").join("Kata");
    std::fs::create_dir_all(&real).unwrap();
    let link = shared.path().join("Kata");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let (_dir, _study, sync) = device();
    sync.choose(&link).unwrap();
    sync.settle();
    assert!(real.join("format.json").is_file(), "{}", sync.status().line);
    assert!(!real.join("Kata").exists());
    sync.stop();
}
