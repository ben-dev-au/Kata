// SPDX-License-Identifier: AGPL-3.0-or-later
//! The folder interface on the local file system.

use std::io::ErrorKind;

use kata_sync::folder::{Folder, LocalFolder, PathFolder, valid_path};

fn folder() -> (tempfile::TempDir, LocalFolder) {
    let dir = tempfile::tempdir().unwrap();
    let folder = LocalFolder::new(dir.path().to_path_buf());
    (dir, folder)
}

#[test]
fn create_is_whole_or_absent() {
    let (dir, folder) = folder();
    folder.create("log/w/1-1.jsonl", b"hello").unwrap();
    let names: Vec<_> = folder.list("log/w").unwrap().into_iter().map(|l| l.name).collect();
    assert_eq!(names, ["1-1.jsonl"], "no temporary file is left or listed");
    assert_eq!(std::fs::read_dir(dir.path().join("log/w")).unwrap().count(), 1);
    assert_eq!(folder.read("log/w/1-1.jsonl", 100).unwrap(), b"hello");
}

#[test]
fn create_never_overwrites() {
    let (_dir, folder) = folder();
    folder.create("backups/x.jsonl", b"first").unwrap();
    let again = folder.create("backups/x.jsonl", b"second").unwrap_err();
    assert_eq!(again.kind(), ErrorKind::AlreadyExists);
    assert_eq!(folder.read("backups/x.jsonl", 100).unwrap(), b"first");
}

#[test]
fn read_refuses_past_the_limit() {
    let (_dir, folder) = folder();
    folder.create("a", &[0; 10]).unwrap();
    assert_eq!(folder.read("a", 9).unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(folder.read("a", 10).unwrap().len(), 10);
}

#[test]
fn paths_cannot_escape() {
    let long = "x".repeat(300);
    for bad in
        ["", "../x", "/x", "a//b", "log/../../x", "a/./b", "a\0b", ".hidden", "a\\b", "c:x", "a/b/c/d", &long]
    {
        assert!(!valid_path(bad), "{bad:?} should be refused");
    }
    for good in
        ["format.json", "log/0193a4f0-0000-7000-8000-000000000001/1-5.jsonl", "backups/2026-12-05.jsonl"]
    {
        assert!(valid_path(good), "{good:?} should be allowed");
    }
    let (_dir, folder) = folder();
    assert_eq!(folder.create("../escape", b"x").unwrap_err().kind(), ErrorKind::InvalidInput);
    assert_eq!(folder.read("../escape", 10).unwrap_err().kind(), ErrorKind::InvalidInput);
    assert_eq!(folder.remove("/etc/hosts").unwrap_err().kind(), ErrorKind::InvalidInput);
}

#[test]
fn missing_dir_lists_empty_and_missing_file_removes_fine() {
    let (_dir, folder) = folder();
    assert_eq!(folder.list("log").unwrap(), []);
    folder.remove("log/nothing").unwrap();
}

#[test]
fn listing_shows_files_and_folders_ready() {
    let (_dir, folder) = folder();
    folder.create("log/w/1-2.jsonl", b"abc").unwrap();
    let listed = folder.list("log").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "w");
    assert!(listed[0].ready);
    assert_eq!(folder.list("").unwrap().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["log"]);
    let files = folder.list("log/w").unwrap();
    assert_eq!((files[0].len, files[0].ready), (3, true));
    folder.request("log/w/1-2.jsonl").unwrap();
}

/// Nothing outside the folder is reached through a link inside it: linked
/// folders and files are neither listed, read, written through nor removed.
#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    use std::os::unix::fs::symlink;
    let (root, folder) = folder();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret"), b"x").unwrap();
    symlink(outside.path(), root.path().join("log")).unwrap();
    symlink(outside.path().join("secret"), root.path().join("format.json")).unwrap();
    assert!(folder.list("").unwrap().is_empty(), "links are listed");
    assert!(folder.list("log").is_err() || folder.list("log").unwrap().is_empty());
    assert!(folder.read("format.json", 100).is_err());
    assert!(folder.read("log/secret", 100).is_err());
    assert!(folder.create("log/new", b"x").is_err());
    assert!(!outside.path().join("new").exists(), "wrote through a link");
    let _ = folder.remove("log/secret");
    assert!(outside.path().join("secret").exists(), "removed through a link");
}

/// A pipe named like a sync file is skipped at once, never waited on.
#[cfg(unix)]
#[test]
fn a_pipe_is_never_read() {
    let (root, folder) = folder();
    let status = std::process::Command::new("mkfifo").arg(root.path().join("format.json")).status().unwrap();
    assert!(status.success());
    assert!(folder.list("").unwrap().is_empty(), "a pipe is listed");
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(folder.read("format.json", 100).is_err()));
    assert_eq!(
        receive.recv_timeout(std::time::Duration::from_secs(2)),
        Ok(true),
        "the read hung or succeeded"
    );
}

/// A name part long enough that the temporary name couldn't be made is
/// refused up front.
#[test]
fn names_leave_room_for_the_temporary_name() {
    assert!(valid_path(&"a".repeat(200)));
    assert!(!valid_path(&"a".repeat(201)));
}

/// A temporary file a crash left behind (a day old or more) is removed when
/// the session first makes a file beside it; a newer one may be another
/// device's and stays.
#[test]
fn stale_temporary_files_are_cleared() {
    let (root, folder) = folder();
    let dir = root.path().join("log/w");
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join(".2.tmp-0123456789abcdef0123456789abcdef");
    let new = dir.join(".3.tmp-0123456789abcdef0123456789abcdee");
    for path in [&old, &new] {
        std::fs::write(path, b"part").unwrap();
    }
    let two_days_ago = std::time::SystemTime::now() - std::time::Duration::from_hours(48);
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(two_days_ago).unwrap();
    folder.create("log/w/4", b"x").unwrap();
    assert!(!old.exists(), "the stale temporary file stayed");
    assert!(new.exists(), "a recent temporary file was removed");
}

/// An iCloud placeholder (`.name.icloud`, a file not downloaded) is listed
/// under its file's name, not ready, so a file seen only as a placeholder
/// is never taken for missing.
#[test]
fn placeholders_are_listed_not_ready() {
    let (dir, folder) = folder();
    std::fs::create_dir_all(dir.path().join("archive")).unwrap();
    std::fs::write(dir.path().join("archive/.a.cover.json.icloud"), b"plist").unwrap();
    std::fs::write(dir.path().join("archive/.hidden"), b"x").unwrap();
    std::fs::write(dir.path().join("archive/..icloud"), b"x").unwrap();
    let listed = folder.list("archive").unwrap();
    let names: Vec<_> = listed.iter().map(|l| (l.name.as_str(), l.ready)).collect();
    assert_eq!(names, [("a.cover.json", false)]);
}

#[test]
fn only_empty_folders_are_removed() {
    let (dir, folder) = folder();
    folder.create("wanted/a/x.json", b"{}").unwrap();
    folder.remove_dir("wanted/a").unwrap();
    assert!(dir.path().join("wanted/a/x.json").exists(), "a folder with a file stays");
    folder.remove("wanted/a/x.json").unwrap();
    folder.remove_dir("wanted/a").unwrap();
    assert!(!dir.path().join("wanted/a").exists());
    folder.remove_dir("wanted/a").unwrap();
    assert_eq!(folder.remove_dir("../x").unwrap_err().kind(), ErrorKind::InvalidInput);
}

#[cfg(unix)]
#[test]
fn removing_a_folder_never_follows_a_link() {
    let (dir, folder) = folder();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("empty");
    std::fs::create_dir(&target).unwrap();
    std::fs::create_dir(dir.path().join("wanted")).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("wanted/a")).unwrap();
    let _ = folder.remove_dir("wanted/a");
    assert!(target.exists(), "the folder the link points at stays");
}

/// Run hourly rounds over a folder holding one empty request folder and
/// one with a file that isn't Kata's, with gaps of `gaps` hours between
/// rounds; return whether the empty folder still stands after each.
fn empty_folder_after(gaps: &[i64]) -> Vec<bool> {
    empty_folder_in_after("wanted", gaps)
}

/// The same, for an empty folder in `parent`.
fn empty_folder_in_after(parent: &str, gaps: &[i64]) -> Vec<bool> {
    use kata_core::clock::ManualClock;
    use kata_core::store::Library;
    use kata_sync::{FolderTransport, Transport};

    const T0: i64 = 1_764_800_000_000;
    const HOUR: i64 = 60 * 60 * 1000;
    let clock = ManualClock::new(T0);
    let (dir, folder) = folder();
    let empty = dir.path().join(format!("{parent}/{}", uuid::Uuid::new_v4()));
    let busy = dir.path().join(format!("{parent}/{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::create_dir_all(&busy).unwrap();
    std::fs::write(busy.join("notes.txt"), b"not Kata's").unwrap();
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let mut sync = FolderTransport::new(folder, Box::new(clock.clone()));
    let mut stands = Vec::new();
    for gap in std::iter::once(&0).chain(gaps) {
        clock.advance(gap * HOUR);
        sync.sync(&mut lib).unwrap();
        stands.push(empty.exists());
        assert!(busy.join("notes.txt").exists());
    }
    stands
}

/// A request folder seen empty for a day is removed, so gone devices'
/// folders don't slow every round down (1,000 of them took a quiet round
/// from about 2 ms to 61 ms). Not sooner: across a cloud provider, removing
/// a folder may meet a request another device has just written there.
#[test]
fn request_folders_seen_empty_a_day_are_removed() {
    let stands = empty_folder_after(&[1; 25]);
    assert!(stands[..25].iter().all(|&s| s), "removed within the day");
    assert!(!stands[25], "kept past the day");
}

/// A writer's folder emptied by compaction goes the same way, since every
/// session writes under a new writer (found by review: 771 empty folders
/// after 1,000 sessions took a quiet round from 17 ms to 58 ms).
#[test]
fn writer_folders_seen_empty_a_day_are_removed() {
    let stands = empty_folder_in_after("log", &[1; 25]);
    assert!(stands[..25].iter().all(|&s| s), "removed within the day");
    assert!(!stands[25], "kept past the day");
}

/// Sleep between rounds doesn't restart the day for an empty folder: a lost
/// request is only asked again, so phones that never sync a day straight
/// still clear them (found by review). But never in the first round after
/// a gap, when this device's copy of the folder is at its most out of date
/// (found by review).
#[test]
fn a_gap_doesnt_restart_an_empty_folders_day() {
    assert_eq!(empty_folder_after(&[12, 13, 1]), [true, true, true, false]);
    assert_eq!(empty_folder_after(&[25]), [true, true]);
}

#[test]
fn removing_a_file_removes_its_placeholder() {
    let (dir, folder) = folder();
    std::fs::create_dir_all(dir.path().join("archive")).unwrap();
    std::fs::write(dir.path().join("archive/.a.cover.json.icloud"), b"plist").unwrap();
    folder.remove("archive/a.cover.json").unwrap();
    assert_eq!(folder.list("archive").unwrap(), []);
}

/// With the picked folder gone, listing fails, so the round fails at its
/// first look rather than taking the folder for empty; a missing `Kata`
/// folder inside a picked folder that is there lists as empty.
#[test]
fn listing_with_the_picked_folder_gone_fails() {
    let dir = tempfile::tempdir().unwrap();
    let missing = LocalFolder::new(dir.path().join("Drive/Kata"));
    assert_eq!(missing.list("log").unwrap_err().kind(), ErrorKind::NotFound);
    assert_eq!(missing.list("").unwrap_err().kind(), ErrorKind::NotFound);
    let fresh = LocalFolder::new(dir.path().join("Kata"));
    assert_eq!(fresh.list("log").unwrap().len(), 0);
    assert_eq!(fresh.list("").unwrap().len(), 0);
}

/// A folder picked as the sync folder itself is missing once it is gone,
/// though the folder it was in is there: nothing lists it as empty or makes
/// it again.
#[test]
fn a_picked_root_that_is_gone_is_missing_and_never_made() {
    fn check(gone: &impl Folder, root: &std::path::Path) {
        assert_eq!(gone.list("").unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(gone.list("log").unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(gone.create("format.json", b"{}").unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(gone.create("log/w/1-1.jsonl", b"x").unwrap_err().kind(), ErrorKind::NotFound);
        assert!(!root.exists());
        std::fs::create_dir(root).unwrap();
        assert_eq!(gone.list("log").unwrap().len(), 0, "a folder inside it not made yet is empty");
        gone.create("log/w/1-1.jsonl", b"x").unwrap();
        assert_eq!(gone.read("log/w/1-1.jsonl", 10).unwrap(), b"x");
    }
    for picked_by_path in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Kata");
        if picked_by_path {
            check(&PathFolder::picked(root.clone()), &root);
        } else {
            check(&LocalFolder::picked(root.clone()), &root);
        }
    }
}

/// A `Kata` folder that is a link to nowhere is reported as missing, and
/// nothing is made at its target (found by review: it read as a damaged
/// `format.json`).
#[cfg(unix)]
#[test]
fn a_broken_kata_link_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(dir.path().join("gone"), dir.path().join("Kata")).unwrap();
    let folder = LocalFolder::new(dir.path().join("Kata"));
    assert_eq!(folder.create("format.json", b"{}").unwrap_err().kind(), ErrorKind::NotFound);
    assert!(!dir.path().join("gone").exists());
}

/// A `Kata` folder that is a link, even to a folder that is there, is
/// refused: following it would read, write and remove outside the picked
/// folder (found by review: a round filled the link's target).
#[cfg(unix)]
#[test]
fn a_kata_link_to_a_real_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("format.json"), b"{}\n").unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.path().join("Kata")).unwrap();
    let folder = LocalFolder::new(dir.path().join("Kata"));
    assert!(folder.create("log/w/1-1.jsonl", b"x").is_err());
    assert!(folder.list("").is_err());
    assert!(folder.list("log").is_err());
    assert!(folder.read("format.json", 100).is_err());
    assert!(folder.remove("format.json").is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1, "nothing made or removed there");
}

/// A Mac keeps some iCloud files without their data ("dataless"): the name
/// and size stay, and reading one waits for the whole download. Each lists
/// not ready, so sync asks for it and waits rather than stalling a round.
/// Run on a Mac, naming a folder that holds dataless files (none of its
/// names are printed):
/// `KATA_DATALESS_DIR=/some/folder cargo test -p kata-sync dataless -- --ignored`
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs KATA_DATALESS_DIR, a folder holding files iCloud keeps without their data"]
fn dataless_files_list_not_ready_and_stay_dataless() {
    use std::collections::BTreeSet;
    use std::os::macos::fs::MetadataExt;
    const DATALESS: u32 = 0x4000_0000;
    let dir = std::path::PathBuf::from(std::env::var("KATA_DATALESS_DIR").expect("set KATA_DATALESS_DIR"));
    // The names of files kept dataless, and of those old placeholders
    // (`.name.icloud`) stand in for, which list not ready too.
    let names = || -> (BTreeSet<String>, BTreeSet<String>) {
        let mut dataless = BTreeSet::new();
        let mut placeholders = BTreeSet::new();
        for entry in std::fs::read_dir(&dir).unwrap().filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(file) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
                placeholders.insert(file.to_owned());
            } else if !name.starts_with('.')
                && entry.metadata().is_ok_and(|m| m.is_file() && m.st_flags() & DATALESS != 0)
            {
                dataless.insert(name);
            }
        }
        (dataless, placeholders)
    };
    let (before, placeholders) = names();
    assert!(!before.is_empty(), "no dataless files in KATA_DATALESS_DIR");
    let listed = LocalFolder::new(dir.clone()).list("").unwrap();
    let not_ready: BTreeSet<String> = listed.iter().filter(|l| !l.ready).map(|l| l.name.clone()).collect();
    println!(
        "dataless {}, listed not ready {}, still dataless {}",
        before.len(),
        not_ready.len(),
        names().0.len()
    );
    assert!(before.is_subset(&not_ready), "a dataless file listed ready");
    assert!(
        not_ready.iter().all(|n| before.contains(n) || placeholders.contains(n)),
        "a file with its data listed not ready"
    );
    assert!(
        listed.iter().filter(|l| before.contains(&l.name)).all(|l| l.len > 0),
        "a dataless file lost its size"
    );
    assert_eq!(names().0, before, "listing downloaded a file");
}

/// A link to a folder is still refused however the root is spelled: a
/// trailing slash or a `.` makes the system follow the link before looking,
/// and `..` reaches through it (found by review). A real folder spelled
/// with a trailing slash still works.
#[test]
fn a_kata_link_is_refused_however_it_is_spelled() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.path().join("Kata")).unwrap();
    let base = dir.path().display();
    for root in [format!("{base}/Kata/"), format!("{base}/Kata/."), format!("{base}/Kata/../Kata")] {
        let folder = LocalFolder::new(root.clone().into());
        let made = folder.create("format.json", b"x");
        assert!(made.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound), "{root}: {made:?}");
    }
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "something was made there");
    std::fs::create_dir(dir.path().join("Real")).unwrap();
    let real = LocalFolder::new(format!("{base}/Real/").into());
    real.create("format.json", b"x").unwrap();
    assert_eq!(std::fs::read(dir.path().join("Real/format.json")).unwrap(), b"x");
}

/// A folder swapped for a link between two calls is never followed: the
/// next call refuses it, and nothing lands outside.
#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_mid_round_is_never_followed() {
    let (root, folder) = folder();
    folder.round_begins();
    folder.create("log/w/1-1.jsonl", b"x").unwrap();
    assert_eq!(folder.list("log").unwrap().len(), 1);
    let outside = tempfile::tempdir().unwrap();
    std::fs::rename(root.path().join("log"), root.path().join("moved")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("log")).unwrap();
    assert!(folder.create("log/w/1-2.jsonl", b"x").is_err());
    assert!(folder.create("log/new.jsonl", b"x").is_err());
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0, "wrote through a link");
}

/// The sync folder itself turned into a link (to a folder that is there)
/// after a round has used it is refused.
#[cfg(unix)]
#[test]
fn a_root_that_becomes_a_link_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    std::fs::create_dir(&root).unwrap();
    let folder = LocalFolder::new(root.clone());
    folder.round_begins();
    folder.create("format.json", b"{}").unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::rename(&root, dir.path().join("old")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &root).unwrap();
    folder.round_ends();
    folder.round_begins();
    assert!(folder.create("log/w/1-1.jsonl", b"x").is_err());
    assert!(folder.list("").is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "something was made there");
}

/// A sync folder replaced by another folder is used from the next round.
#[test]
fn a_root_replaced_by_another_folder_is_used_from_the_next_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    std::fs::create_dir(&root).unwrap();
    let folder = LocalFolder::new(root.clone());
    folder.round_begins();
    folder.create("format.json", b"{}").unwrap();
    std::fs::rename(&root, dir.path().join("old")).unwrap();
    std::fs::create_dir(&root).unwrap();
    folder.round_ends();
    folder.round_begins();
    folder.create("format.json", b"[]").unwrap();
    assert_eq!(std::fs::read(root.join("format.json")).unwrap(), b"[]");
    assert_eq!(std::fs::read(dir.path().join("old/format.json")).unwrap(), b"{}");
}

/// A round reads and writes one folder: one swapped in under its path
/// mid-round stops the round, and nothing is written to the new one
/// until the next round begins.
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[test]
fn a_root_replaced_mid_round_stops_the_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    std::fs::create_dir(&root).unwrap();
    let folder = LocalFolder::new(root.clone());
    folder.round_begins();
    folder.create("format.json", b"{}").unwrap();
    std::fs::rename(&root, dir.path().join("old")).unwrap();
    std::fs::create_dir(&root).unwrap();
    let mid = folder.create("log/w/1-1.jsonl", b"x");
    assert_eq!(mid.map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "wrote to the new folder mid-round");
}

/// A root the round already held, removed mid-round, is gone: it never
/// lists as an empty folder (only a root not made yet does).
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[test]
fn a_root_removed_mid_round_fails_its_listing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    std::fs::create_dir(&root).unwrap();
    let folder = LocalFolder::new(root.clone());
    folder.round_begins();
    folder.create("format.json", b"{}").unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(folder.list("").map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    assert_eq!(folder.list("log").map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    folder.round_ends();
}
