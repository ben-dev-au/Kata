// SPDX-License-Identifier: AGPL-3.0-or-later
//! Backups and libraries: a library kept on this device only still backs
//! up each day, into its own folder; a backup restores into a library of
//! its own, kept on this device only; and the app switches between them.

use std::path::Path;
use std::sync::Arc;

use kata_app::commands::{self, CommandError};
use kata_app::libraries::{Libraries, MAIN, OpenWith, backups};
use kata_app::state::{LIBRARY_FILE, Shared};
use kata_app::sync::app::SyncHandle;
use kata_app::sync::folder_choice::{FolderChoice, SyncSettings};
use kata_app::sync::schedule::Timing;
use kata_app::sync::service::{Parts, SharedClock, SyncService};
use kata_app::unsaved::Notice;
use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_sync::backup::DeviceBackups;
use kata_sync::folder::{Folder, Listed, LocalFolder};

const T0: i64 = 1_800_000_000_000;
const DAY_MS: i64 = 86_400_000;

fn backup_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("backups")).map_or_else(
        |_| Vec::new(),
        |d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(),
    );
    names.sort();
    names
}

#[test]
fn device_only_still_backs_up_daily() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let file = dir.path().join("library.kata");
    let mut study = Library::open(&file, Box::new(clock.clone())).unwrap();
    study.create_deck("Words", None).unwrap();
    let sync = SyncService::start(Parts {
        library: Library::open(&file, Box::new(clock.clone())).unwrap(),
        folder: None,
        data_dir: dir.path().to_path_buf(),
        unsaved: None,
        study_writer: Some(study.device()),
        timing: Timing::WATCHING,
        clock: SharedClock(Arc::new(clock.clone())),
        on_changes: None,
    });
    sync.settle();
    assert_eq!(backup_names(dir.path()), ["2027-01-15.jsonl.gz"]);
    sync.settle();
    assert_eq!(backup_names(dir.path()).len(), 1, "one a day");
    clock.advance(DAY_MS);
    sync.now();
    sync.settle();
    assert_eq!(backup_names(dir.path()), ["2027-01-15.jsonl.gz", "2027-01-16.jsonl.gz"]);
    assert_eq!(sync.status().line, "Not syncing. This library is on this device only.");
}

/// A main library in `root` with a deck and a card showing an image, and
/// today's backup of it in `root`'s `backups/`; the card's id.
fn main_with_card(root: &Path, clock: &ManualClock) -> (Library, kata_core::ids::CardId) {
    let mut lib = Library::open(&root.join(LIBRARY_FILE), Box::new(clock.clone())).unwrap();
    let deck = lib.create_deck("Words", None).unwrap();
    // A made-up PNG: its signature, then filler.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[7; 500]);
    let image = lib.add_media(&png).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: format!("Which? ![]({image})"),
        back: "This".into(),
        extra: String::new(),
        tags: vec![],
    };
    let card = lib.add_cards(deck, vec![card]).unwrap()[0];
    DeviceBackups::new(LocalFolder::new(root.to_path_buf()), Box::new(clock.clone()))
        .back_up(&mut lib)
        .unwrap();
    (lib, card)
}

fn main_with_backup(root: &Path, clock: &ManualClock) -> Library {
    main_with_card(root, clock).0
}

fn backup_id(root: &Path) -> String {
    backups(&LocalFolder::new(root.to_path_buf())).unwrap().remove(0).id
}

/// Two folders' backups of one day share a name: one listed from a folder no
/// longer in use is refused, never restored from the folder in use now.
#[test]
fn a_backup_listed_from_another_folder_is_refused() {
    let clock = ManualClock::new(T0);
    let (before, now) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    main_with_backup(before.path(), &clock);
    let main = main_with_backup(now.path(), &clock);
    assert_eq!(backup_names(before.path()), backup_names(now.path()), "the same name in both");
    let libraries = Libraries::new(now.path());
    let folder = LocalFolder::new(now.path().to_path_buf());
    let refused = libraries.restore(&folder, &backup_id(before.path()), &main, Box::new(clock.clone()));
    assert!(matches!(refused, Err(CommandError::BadId { .. })), "{refused:?}");
    assert_eq!(libraries.list(None).len(), 1, "nothing restored");
    libraries.restore(&folder, &backup_id(now.path()), &main, Box::new(clock.clone())).unwrap();
}

#[test]
fn an_unknown_library_id_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let libraries = Libraries::new(dir.path());
    assert_eq!(libraries.folder_of(MAIN), Some(dir.path().to_path_buf()));
    for id in ["../elsewhere", "", "0190a5a0-0000-7000-8000-000000000000", "libraries"] {
        assert_eq!(libraries.folder_of(id), None, "{id:?}");
    }
    let shared = Arc::new(Shared::default());
    let sync = Arc::new(SyncHandle::default());
    let local = tempfile::tempdir().unwrap();
    let refused = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        "../elsewhere",
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(matches!(refused, Err(CommandError::BadId { .. })), "{refused:?}");
}

#[test]
fn a_restored_backup_opens_in_its_own_folder_with_sync_off() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    assert_eq!(restored.label, "Backup of 15 Jan 2027");
    assert_eq!(restored.missing_images, 0);
    let folder = libraries.folder_of(&restored.id).unwrap();
    assert_eq!(folder, dir.path().join("libraries").join(&restored.id));
    let lib = Library::open(&folder.join(LIBRARY_FILE), Box::new(clock.clone())).unwrap();
    let decks: Vec<String> =
        lib.decks(&kata_core::day::Day::utc(T0)).unwrap().into_iter().map(|d| d.name).collect();
    assert_eq!(decks, ["Words"]);
    assert_eq!(SyncSettings::load(&folder).unwrap().choice, Some(FolderChoice::DeviceOnly));
    let listed: Vec<(String, bool)> = libraries.list(None).into_iter().map(|l| (l.label, l.open)).collect();
    assert_eq!(listed, [("Your library".into(), true), ("Backup of 15 Jan 2027".into(), false)]);
}

#[test]
fn two_restores_on_one_day_both_keep() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder = LocalFolder::new(dir.path().to_path_buf());
    let id = backup_id(dir.path());
    let first = libraries.restore(&folder, &id, &main, Box::new(clock.clone())).unwrap();
    let second = libraries.restore(&folder, &id, &main, Box::new(clock.clone())).unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(second.label, "Backup of 15 Jan 2027 (2)");
    for restored in [&first, &second] {
        assert!(libraries.folder_of(&restored.id).unwrap().join(LIBRARY_FILE).is_file());
    }
    assert_eq!(libraries.list(None).len(), 3);
    let missing = libraries.restore(&folder, "2027-01-15 partial.jsonl.gz", &main, Box::new(clock.clone()));
    assert!(matches!(missing, Err(CommandError::BadId { .. })), "{missing:?}");
}

#[test]
fn a_list_that_cant_be_read_for_now_isnt_written_over() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder = LocalFolder::new(dir.path().to_path_buf());
    let id = backup_id(dir.path());
    libraries.restore(&folder, &id, &main, Box::new(clock.clone())).unwrap();
    let file = dir.path().join("libraries.json");
    let before = std::fs::read(&file).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let refused = libraries.restore(&folder, &id, &main, Box::new(clock.clone()));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(refused.is_err(), "not taken for an empty list");
    assert_eq!(std::fs::read(&file).unwrap(), before, "the first restore is still listed");
    assert_eq!(libraries.list(None).len(), 2);
    let kept = std::fs::read_dir(dir.path().join("libraries")).unwrap().count();
    assert_eq!(kept, 1, "the refused restore leaves no folder behind");
}

#[test]
fn a_restore_whose_list_cant_be_saved_leaves_no_folder() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder = LocalFolder::new(dir.path().to_path_buf());
    let id = backup_id(dir.path());
    libraries.restore(&folder, &id, &main, Box::new(clock.clone())).unwrap();
    // The list's folder can't be written for now; the libraries folder can.
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let refused = libraries.restore(&folder, &id, &main, Box::new(clock.clone()));
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(refused.is_err());
    assert_eq!(std::fs::read_dir(dir.path().join("libraries")).unwrap().count(), 1, "nothing left unlisted");
}

#[test]
fn a_damaged_list_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    std::fs::write(dir.path().join("libraries.json"), b"{ not json").unwrap();
    let folder = LocalFolder::new(dir.path().to_path_buf());
    libraries.restore(&folder, &backup_id(dir.path()), &main, Box::new(clock.clone())).unwrap();
    assert_eq!(std::fs::read(dir.path().join("libraries.json.damaged")).unwrap(), b"{ not json");
}

/// A backup that doesn't read whole (cut short, or changed on the way) is
/// `Unreadable`, which the page words as "it may still be downloading".
#[test]
fn a_damaged_backup_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder = LocalFolder::new(dir.path().to_path_buf());
    let id = backup_id(dir.path());
    let file = dir.path().join("backups").join(&backup_names(dir.path())[0]);
    let whole = std::fs::read(&file).unwrap();
    // A gzip file ends with its checksum and length: change the checksum.
    let mut changed = whole.clone();
    let end = changed.len();
    for b in &mut changed[end - 8..end - 4] {
        *b ^= 0xff;
    }
    for (how, bytes) in [("cut short", whole[..whole.len() / 2].to_vec()), ("changed", changed)] {
        std::fs::write(&file, &bytes).unwrap();
        let refused = libraries.restore(&folder, &id, &main, Box::new(clock.clone()));
        assert!(matches!(refused, Err(CommandError::Unreadable { .. })), "{how}: {refused:?}");
    }
}

/// A folder that notes each file asked for from the provider.
struct Asking {
    inner: LocalFolder,
    asked: std::sync::Mutex<Vec<String>>,
}

impl Folder for Asking {
    fn list(&self, dir: &str) -> std::io::Result<Vec<Listed>> {
        self.inner.list(dir)
    }
    fn request(&self, path: &str) -> std::io::Result<()> {
        self.asked.lock().unwrap().push(path.to_owned());
        self.inner.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> std::io::Result<Vec<u8>> {
        self.inner.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.create(path, bytes)
    }
    fn remove(&self, path: &str) -> std::io::Result<()> {
        self.inner.remove(path)
    }
    fn remove_dir(&self, dir: &str) -> std::io::Result<()> {
        self.inner.remove_dir(dir)
    }
    fn place(&self) -> String {
        self.inner.place()
    }
    fn round_begins(&self) {
        self.inner.round_begins();
    }
    fn round_ends(&self) {
        self.inner.round_ends();
    }
}

/// A backup the cloud provider hasn't downloaded yet (an iCloud
/// placeholder) is `Unreadable`, so the page says it may still be
/// downloading rather than only "Try again".
#[test]
fn a_backup_not_downloaded_yet_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder =
        Asking { inner: LocalFolder::new(dir.path().to_path_buf()), asked: std::sync::Mutex::default() };
    let id = backup_id(dir.path());
    let backups = dir.path().join("backups");
    let name = backup_names(dir.path()).remove(0);
    std::fs::rename(backups.join(&name), backups.join(format!(".{name}.icloud"))).unwrap();
    assert_eq!(backup_id(dir.path()), id, "the placeholder is listed under the backup's own name");
    let refused = libraries.restore(&folder, &id, &main, Box::new(clock.clone()));
    assert!(matches!(refused, Err(CommandError::Unreadable { .. })), "{refused:?}");
    assert_eq!(*folder.asked.lock().unwrap(), [format!("backups/{name}")], "and asked for");
}

#[test]
fn a_second_damaged_list_keeps_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder = LocalFolder::new(dir.path().to_path_buf());
    std::fs::write(dir.path().join("libraries.json"), b"{ first").unwrap();
    libraries.restore(&folder, &backup_id(dir.path()), &main, Box::new(clock.clone())).unwrap();
    std::fs::write(dir.path().join("libraries.json"), b"{ second").unwrap();
    libraries.restore(&folder, &backup_id(dir.path()), &main, Box::new(clock.clone())).unwrap();
    assert_eq!(std::fs::read(dir.path().join("libraries.json.damaged")).unwrap(), b"{ first");
    assert_eq!(std::fs::read(dir.path().join("libraries.json.damaged 2")).unwrap(), b"{ second");
}

#[test]
fn removing_images_in_a_restored_library_leaves_the_main_ones() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let (main, card) = main_with_card(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let folder = libraries.folder_of(&restored.id).unwrap();
    let mut lib = Library::open(&folder.join(LIBRARY_FILE), Box::new(clock.clone())).unwrap();
    let image = lib.media_in_use().unwrap().into_iter().next().unwrap();
    assert!(lib.media_path(&image).is_some(), "the image came with it");
    lib.edit_card(card, vec![kata_core::event::CardField::Front("Which?".into())]).unwrap();
    // Past the day a newly kept image is left alone (decision 156).
    clock.advance(DAY_MS);
    assert_eq!(commands::unused(&lib).unwrap().count, 1);
    commands::remove_unused(&mut lib).unwrap();
    assert!(lib.media_path(&image).is_none(), "gone from the restored library");
    assert!(main.media_path(&image).is_some(), "the main library keeps its own");
}

#[test]
fn switching_library_restarts_sync_under_the_new_writer() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    assert_eq!(sync.study_writer(), Some(main_writer));
    let switch = |id: &str| {
        kata_app::libraries::switch(&shared, &sync, &libraries, id, local.path(), None, &OpenWith::default())
    };
    switch(&restored.id).unwrap();
    let folder = libraries.folder_of(&restored.id).unwrap();
    let writer = shared.with(|lib| Ok(lib.device())).unwrap();
    assert_ne!(writer, main_writer, "the restored library writes as itself");
    assert_eq!(sync.study_writer(), Some(writer));
    assert_eq!(sync.data_dir(), Some(folder.clone()));
    assert!(sync.running(), "backing up on this device only");
    assert_eq!(sync.status().folder, None);
    assert_eq!(Libraries::new(dir.path()).open_folder(), folder, "opened again at the next launch");
    switch(MAIN).unwrap();
    // Each opening writes under a writer of its own.
    let reopened = shared.with(|lib| Ok(lib.device())).unwrap();
    assert!(![main_writer, writer].contains(&reopened));
    assert_eq!(sync.study_writer(), Some(reopened));
    assert_eq!(sync.data_dir(), Some(dir.path().to_path_buf()));
    assert_eq!(Libraries::new(dir.path()).open_folder(), dir.path());
    sync.stop();
}

/// A `kata` command working directly on the library switched to, begun
/// while it wasn't open, finishes before Kata uses it, and Kata says so.
#[test]
fn a_switch_waits_for_a_command_working_on_that_library_directly() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    assert_eq!(shared.opening_notices(), Ok(vec![]));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    let folder = libraries.folder_of(&restored.id).unwrap();
    let turn = kata_api::lock::direct_turn(&folder).unwrap().unwrap();
    // An image the command is part way through adding.
    let half = folder.join("media").join(".half-added.tmp");
    std::fs::create_dir_all(half.parent().unwrap()).unwrap();
    std::fs::write(&half, b"half an image").unwrap();
    let (told, switched) = std::sync::mpsc::channel();
    let switching = {
        let (shared, sync, root, local) =
            (Arc::clone(&shared), Arc::clone(&sync), dir.path().to_owned(), local.path().to_owned());
        let id = restored.id.clone();
        std::thread::spawn(move || {
            let done = kata_app::libraries::switch(
                &shared,
                &sync,
                &Libraries::new(&root),
                &id,
                &local,
                None,
                &OpenWith::default(),
            );
            told.send(done.is_ok()).unwrap();
        })
    };
    // Held once the switch is under way. It can't finish while the command
    // is at work, so however slow the run this never fails wrongly; without
    // the wait, opening takes milliseconds and it would finish in this time.
    let started = std::time::Instant::now();
    while !kata_api::lock::kata_is_open(&folder) {
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "the switch never began");
        std::thread::yield_now();
    }
    assert!(
        switched.recv_timeout(std::time::Duration::from_millis(300)).is_err(),
        "Kata waits for the command"
    );
    assert!(half.exists(), "opening the library waits too: it clears what a write left half done");
    assert!(kata_api::lock::kata_is_open(&folder), "held while it waits, so no new command begins on it");
    assert!(kata_api::lock::kata_is_open(dir.path()), "the open library stays held until the switch");
    drop(turn);
    assert_eq!(switched.recv_timeout(std::time::Duration::from_secs(5)), Ok(true));
    switching.join().unwrap();
    // Said only if the switch reached its wait before the command ended,
    // which can't be told from here; what the wait says is tested where it can be.
    let told = shared.opening_notices().unwrap();
    assert!(told.is_empty() || told == [Notice::WaitedForCommand { finished: true }], "{told:?}");
    assert!(!kata_api::lock::kata_is_open(dir.path()), "the library switched from is let go");
    sync.stop();
}

#[test]
fn a_switch_that_cant_hold_the_folder_keeps_syncing_the_open_library() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    // Another Kata has the restored library open.
    let other = Shared::default();
    other.hold_folder(&libraries.folder_of(&restored.id).unwrap(), local.path()).unwrap();
    let refused = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &restored.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(refused.is_err());
    assert!(sync.running(), "the open library still syncs");
    assert_eq!(sync.data_dir(), Some(dir.path().to_path_buf()));
    assert_eq!(shared.with(|lib| Ok(lib.device())).unwrap(), main_writer, "the open library stays open");
    sync.stop();
}

/// After a switch the list couldn't record, a later switch that fails
/// keeps syncing the library actually open, not the one the list names.
#[test]
fn a_failed_switch_resumes_the_library_open_not_the_one_listed() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let backups = LocalFolder::new(dir.path().to_path_buf());
    let first = libraries.restore(&backups, &backup_id(dir.path()), &main, Box::new(clock.clone())).unwrap();
    let second = libraries.restore(&backups, &backup_id(dir.path()), &main, Box::new(clock.clone())).unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    // The list can't be written for now: the switch happens, unrecorded.
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let unrecorded = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &first.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(unrecorded.is_ok(), "it is open, so the page reloads into it: {unrecorded:?}");
    assert_eq!(libraries.open_id(), MAIN, "the switch really went unrecorded");
    let first_folder = libraries.folder_of(&first.id).unwrap();
    assert_eq!(sync.data_dir(), Some(first_folder.clone()));
    // Another Kata has the second open.
    let other = Shared::default();
    other.hold_folder(&libraries.folder_of(&second.id).unwrap(), local.path()).unwrap();
    let refused = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &second.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(refused.is_err());
    assert_eq!(sync.data_dir(), Some(first_folder), "the library open still syncs");
    sync.stop();
}

/// After a switch the list couldn't record, the list names a library that
/// isn't open. Switching back to it really switches, and "Open now" marks
/// the library actually open.
#[test]
fn a_switch_the_list_missed_still_goes_by_the_library_open() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let backups = LocalFolder::new(dir.path().to_path_buf());
    let restored =
        libraries.restore(&backups, &backup_id(dir.path()), &main, Box::new(clock.clone())).unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
    let unrecorded = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &restored.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(unrecorded.is_ok(), "it is open, so the page reloads into it: {unrecorded:?}");
    assert_eq!(libraries.open_id(), MAIN, "the switch really went unrecorded");
    let open_now = |listed: Vec<kata_app::libraries::LibraryInfo>| {
        listed.into_iter().filter(|l| l.open).map(|l| l.id).collect::<Vec<_>>()
    };
    assert_eq!(open_now(libraries.list(shared.open_folder().as_deref())), vec![restored.id.clone()]);
    kata_app::libraries::switch(&shared, &sync, &libraries, MAIN, local.path(), None, &OpenWith::default())
        .unwrap();
    assert_eq!(sync.data_dir(), Some(dir.path().to_path_buf()), "back on the main library");
    assert_eq!(shared.open_folder(), Some(dir.path().to_path_buf()));
    assert_eq!(open_now(libraries.list(shared.open_folder().as_deref())), vec![MAIN.to_string()]);
    sync.stop();
}

#[test]
fn a_switch_waits_for_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let (main, card) = main_with_card(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(main));
    shared.hold_writer();
    let prompt = commands::PromptInput { card: card.to_string(), key: "front".into() };
    shared
        .review_later(&prompt, kata_core::model::Grade::Good, kata_core::model::StudyMode::Flip, 1_000)
        .unwrap();
    let sync = Arc::new(SyncHandle::default());
    let refused = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &restored.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(matches!(refused, Err(CommandError::AnswersWaiting { answers: 1, .. })), "{refused:?}");
    assert_eq!(libraries.open_id(), MAIN, "the open library stays open");
}

/// Other apps reach the main library: Kata answers them only while it has
/// that one open, and says where it listens again once it does.
#[test]
fn connections_answer_only_while_the_main_library_is_open() {
    use kata_api::config::Config;
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    Config { on: true, port: 0, ..Config::fresh().unwrap() }.save(dir.path()).unwrap();
    let backend = Arc::new(kata_app::api_backend::ApiBackend::new(
        Arc::clone(&shared),
        Arc::new(kata_app::api_backend::Window::default()),
    ));
    let connections = kata_app::connections::Connections::start(dir.path(), backend, None, true).unwrap();
    assert!(kata_api::listening::read(dir.path()).is_some());
    let switch = |id: &str| {
        kata_app::libraries::switch(
            &shared,
            &sync,
            &libraries,
            id,
            local.path(),
            None,
            &OpenWith { connections: Some(&connections), ..OpenWith::default() },
        )
    };
    switch(&restored.id).unwrap();
    assert_eq!(kata_api::listening::read(dir.path()), None, "a restored library open: nothing listens");
    assert!(!matches!(connections.view().state, kata_api::server::State::Listening(_)));
    // Changed meanwhile where they are kept (by whatever had the main
    // library then): taken up as kept, not as they were.
    let kept = Config { on: true, port: 0, ..Config::fresh().unwrap() };
    kept.save(dir.path()).unwrap();
    switch(MAIN).unwrap();
    let (port, _) = kata_api::listening::read(dir.path()).expect("listening again on the main library");
    assert_eq!(connections.view().state, kata_api::server::State::Listening(port));
    assert_eq!(connections.view().key, kept.key, "the key kept, not the one from before");
    connections.stop();
    sync.stop();
}

/// While one library opens in the other's place, nothing else changes
/// which is open, and no answer is taken: it would be written into
/// whichever library is open by the time it is written.
#[test]
fn while_a_library_opens_a_second_switch_and_new_answers_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let (main, card) = main_with_card(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restore = || {
        libraries
            .restore(
                &LocalFolder::new(dir.path().to_path_buf()),
                &backup_id(dir.path()),
                &main,
                Box::new(clock.clone()),
            )
            .unwrap()
    };
    let (first, second) = (restore(), restore());
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    let folder = libraries.folder_of(&first.id).unwrap();
    // A `kata` command at work on the first keeps its switch waiting.
    let turn = kata_api::lock::direct_turn(&folder).unwrap().unwrap();
    let switching = {
        let (shared, sync, root, local) =
            (Arc::clone(&shared), Arc::clone(&sync), dir.path().to_owned(), local.path().to_owned());
        let id = first.id.clone();
        std::thread::spawn(move || {
            kata_app::libraries::switch(
                &shared,
                &sync,
                &Libraries::new(&root),
                &id,
                &local,
                None,
                &OpenWith::default(),
            )
        })
    };
    // Held once the switch is under way, which can't finish meanwhile.
    let started = std::time::Instant::now();
    while !kata_api::lock::kata_is_open(&folder) {
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "the switch never began");
        std::thread::yield_now();
    }
    let second_switch = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &second.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(matches!(second_switch, Err(CommandError::NotYet { .. })), "{second_switch:?}");
    let prompt = commands::PromptInput { card: card.to_string(), key: "front".into() };
    let answer =
        shared.review_later(&prompt, kata_core::model::Grade::Good, kata_core::model::StudyMode::Flip, 1_000);
    assert!(matches!(answer, Err(CommandError::Failed { .. })), "{answer:?}");
    drop(turn);
    switching.join().unwrap().unwrap();
    assert_eq!(shared.open_folder(), Some(folder.clone()), "the first switch finishes");
    assert_eq!(libraries.open_id(), first.id);
    assert!(shared.unsaved().is_empty(), "nothing queued for it");
    let later =
        shared.review_later(&prompt, kata_core::model::Grade::Good, kata_core::model::StudyMode::Flip, 1_000);
    assert!(later.is_ok(), "answers are taken again once it is open: {later:?}");
    sync.stop();
}

/// A screen import writes to the library open: none runs across a switch,
/// so a switch is refused while one runs, and one can't begin mid-switch.
#[test]
fn a_switch_and_a_screen_import_never_overlap() {
    use kata_app::import_session::Imports;
    use kata_import::Limits;
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    let imports = Arc::new(Imports::new(dir.path().join("scratch"), Limits::DEFAULT));
    let importing = imports.claim().unwrap();
    let with = OpenWith { imports: Some(&imports), ..OpenWith::default() };
    let refused =
        kata_app::libraries::switch(&shared, &sync, &libraries, &restored.id, local.path(), None, &with);
    assert!(matches!(refused, Err(CommandError::NotYet { .. })), "{refused:?}");
    assert_eq!(shared.open_folder(), Some(dir.path().to_path_buf()), "the main library stays open");
    drop(importing);
    let folder = libraries.folder_of(&restored.id).unwrap();
    let turn = kata_api::lock::direct_turn(&folder).unwrap().unwrap();
    let switching = {
        let (shared, sync, root, local, imports) = (
            Arc::clone(&shared),
            Arc::clone(&sync),
            dir.path().to_owned(),
            local.path().to_owned(),
            Arc::clone(&imports),
        );
        let id = restored.id.clone();
        std::thread::spawn(move || {
            let with = OpenWith { imports: Some(&imports), ..OpenWith::default() };
            kata_app::libraries::switch(&shared, &sync, &Libraries::new(&root), &id, &local, None, &with)
        })
    };
    let started = std::time::Instant::now();
    while !kata_api::lock::kata_is_open(&folder) {
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "the switch never began");
        std::thread::yield_now();
    }
    assert!(imports.claim().is_err(), "no import begins mid-switch");
    drop(turn);
    switching.join().unwrap().unwrap();
    assert!(imports.claim().is_ok(), "imports go on once it is open");
    sync.stop();
}

/// A command from the page reaches only the library open when it was
/// asked for: one asked for before or during a switch is refused once the
/// switch has begun, and one asked for after reaches the new library.
#[test]
fn commands_asked_for_before_or_during_a_switch_never_reach_the_other_library() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    let before = shared.era();
    assert_eq!(shared.with(|_| shared.same_era(before)), Ok(()), "nothing has changed yet");
    let folder = libraries.folder_of(&restored.id).unwrap();
    let turn = kata_api::lock::direct_turn(&folder).unwrap().unwrap();
    let switching = {
        let (shared, sync, root, local) =
            (Arc::clone(&shared), Arc::clone(&sync), dir.path().to_owned(), local.path().to_owned());
        let id = restored.id.clone();
        std::thread::spawn(move || {
            kata_app::libraries::switch(
                &shared,
                &sync,
                &Libraries::new(&root),
                &id,
                &local,
                None,
                &OpenWith::default(),
            )
        })
    };
    let started = std::time::Instant::now();
    while !kata_api::lock::kata_is_open(&folder) {
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "the switch never began");
        std::thread::yield_now();
    }
    let during = shared.era();
    assert!(shared.with(|_| shared.same_era(before)).is_err(), "asked for before the switch");
    assert!(shared.with(|_| shared.same_era(during)).is_err(), "asked for during it");
    drop(turn);
    switching.join().unwrap().unwrap();
    let after = shared.era();
    assert!(shared.with(|_| shared.same_era(before)).is_err(), "still refused once it is done");
    assert!(shared.with(|_| shared.same_era(during)).is_err());
    assert_eq!(shared.with(|_| shared.same_era(after)), Ok(()), "asked for after: the new library");
    sync.stop();
}

/// A switch that can't open the library changes nothing, so a command
/// asked for before it still reaches the library open.
#[test]
fn a_switch_that_fails_leaves_commands_on_the_library_open() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    // Another Kata has it open.
    let other = Shared::default();
    other.hold_folder(&libraries.folder_of(&restored.id).unwrap(), local.path()).unwrap();
    let before = shared.era();
    let refused = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &restored.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(shared.with(|_| shared.same_era(before)), Ok(()), "nothing changed");
}

/// A restored library whose file has gone (removed by hand) can't be
/// opened: none is made empty in its place, and the library open stays.
#[test]
fn a_restored_library_whose_file_is_gone_isnt_made_again_empty() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    let file = libraries.folder_of(&restored.id).unwrap().join(LIBRARY_FILE);
    std::fs::remove_file(&file).unwrap();
    let refused = kata_app::libraries::switch(
        &shared,
        &sync,
        &libraries,
        &restored.id,
        local.path(),
        None,
        &OpenWith::default(),
    );
    assert!(matches!(refused, Err(CommandError::OpenFailed(_))), "{refused:?}");
    assert!(!file.exists(), "none made in its place");
    assert_eq!(shared.open_folder(), Some(dir.path().to_path_buf()));
}

/// A `kata` command still at work on the library switched to once the
/// wait is up: the switch is refused, as opening would clear what the
/// command has half written, and the library open stays as it was.
#[test]
fn a_switch_is_refused_while_a_command_is_still_at_work_on_that_library() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let main_writer = main.device();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    sync.opened(dir.path(), main_writer);
    let folder = libraries.folder_of(&restored.id).unwrap();
    let turn = kata_api::lock::direct_turn(&folder).unwrap().unwrap();
    let half = folder.join("media").join(".half-added.tmp");
    std::fs::create_dir_all(half.parent().unwrap()).unwrap();
    std::fs::write(&half, b"half an image").unwrap();
    let with = OpenWith { commands_time: Some(std::time::Duration::from_millis(50)), ..OpenWith::default() };
    let refused =
        kata_app::libraries::switch(&shared, &sync, &libraries, &restored.id, local.path(), None, &with);
    assert!(matches!(refused, Err(CommandError::NotYet { .. })), "{refused:?}");
    assert!(half.exists(), "what the command has half written is left alone");
    assert_eq!(shared.open_folder(), Some(dir.path().to_path_buf()), "the library open stays");
    assert!(!kata_api::lock::kata_is_open(&folder), "let go, so the command can finish");
    assert_eq!(sync.data_dir(), Some(dir.path().to_path_buf()), "sync stays on it");
    assert_eq!(shared.opening_notices(), Ok(vec![]), "nothing to say about a switch that didn't happen");
    drop(turn);
    sync.stop();
}

/// Connections never kept (never turned on) keep the key the page shows
/// over a switch away and back: none kept is no change.
#[test]
fn connections_never_kept_keep_their_key_over_a_switch() {
    let dir = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let restored = libraries
        .restore(
            &LocalFolder::new(dir.path().to_path_buf()),
            &backup_id(dir.path()),
            &main,
            Box::new(clock.clone()),
        )
        .unwrap();
    let shared = Arc::new(Shared::default());
    shared.hold_folder(dir.path(), local.path()).unwrap();
    shared.opener().finish(Ok(main));
    let sync = Arc::new(SyncHandle::default());
    let backend = Arc::new(kata_app::api_backend::ApiBackend::new(
        Arc::clone(&shared),
        Arc::new(kata_app::api_backend::Window::default()),
    ));
    let connections = kata_app::connections::Connections::start(dir.path(), backend, None, true).unwrap();
    let before = connections.view().key;
    let with = OpenWith { connections: Some(&connections), ..OpenWith::default() };
    kata_app::libraries::switch(&shared, &sync, &libraries, &restored.id, local.path(), None, &with).unwrap();
    kata_app::libraries::switch(&shared, &sync, &libraries, MAIN, local.path(), None, &with).unwrap();
    assert_eq!(connections.view().key, before);
    connections.stop();
    sync.stop();
}

/// A folder that counts what is asked of it outside any round, and the
/// outermost rounds begun.
struct Counting {
    inner: LocalFolder,
    open: std::sync::atomic::AtomicI64,
    outside: std::sync::atomic::AtomicU64,
    outermost: std::sync::atomic::AtomicU64,
}

impl Counting {
    fn note(&self) {
        if self.open.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            self.outside.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

impl kata_sync::folder::Folder for Counting {
    fn round_begins(&self) {
        if self.open.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            self.outermost.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        self.inner.round_begins();
    }
    fn round_ends(&self) {
        self.open.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.round_ends();
    }
    fn list(&self, dir: &str) -> std::io::Result<Vec<kata_sync::folder::Listed>> {
        self.note();
        self.inner.list(dir)
    }
    fn request(&self, path: &str) -> std::io::Result<()> {
        self.note();
        self.inner.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> std::io::Result<Vec<u8>> {
        self.note();
        self.inner.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.note();
        self.inner.create(path, bytes)
    }
    fn remove(&self, path: &str) -> std::io::Result<()> {
        self.note();
        self.inner.remove(path)
    }
    fn remove_dir(&self, dir: &str) -> std::io::Result<()> {
        self.note();
        self.inner.remove_dir(dir)
    }
    fn place(&self) -> String {
        self.inner.place()
    }
}

/// Restoring lists the backups and reads one in a single round, so the
/// backup read is from the folder listed, and the round is ended.
#[test]
fn a_restore_lists_and_reads_in_one_round() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let main = main_with_backup(dir.path(), &clock);
    let libraries = Libraries::new(dir.path());
    let folder = Counting {
        inner: LocalFolder::new(dir.path().to_path_buf()),
        open: 0.into(),
        outside: 0.into(),
        outermost: 0.into(),
    };
    let id = backup_id(dir.path());
    libraries.restore(&folder, &id, &main, Box::new(clock.clone())).unwrap();
    assert_eq!(
        folder.outside.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "asked of the folder outside a round"
    );
    assert_eq!(folder.open.load(std::sync::atomic::Ordering::SeqCst), 0, "the round was left open");
    assert_eq!(
        folder.outermost.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "listed and read in more than one round"
    );
}
