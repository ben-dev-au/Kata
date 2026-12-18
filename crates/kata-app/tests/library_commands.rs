// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync and backups' commands on the open library, without Tauri: export
//! and images no card uses.

use kata_app::commands::{self, Unused};
use kata_core::clock::{ManualClock, WallClock as _};
use kata_core::day::Day;
use kata_core::store::Library;

const T0: i64 = 1_764_800_000_000;

/// Past the day a newly kept image is left alone (decision 156).
const A_DAY_MS: i64 = 86_400_000;

/// A library on disk (images live beside it), with a deck.
fn library(dir: &std::path::Path) -> Library {
    library_at(dir, &ManualClock::new(T0))
}

fn library_at(dir: &std::path::Path, clock: &ManualClock) -> Library {
    let mut lib = Library::open(&dir.join("library.kata"), Box::new(clock.clone())).unwrap();
    lib.create_deck("Words", None).unwrap();
    lib
}

#[test]
fn export_saves_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let out = dir.path().join("Kata export.jsonl");
    commands::export_to(&lib, &out).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    let header: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(header["kata_export"], 1);
    assert!(header["events"].as_u64().unwrap() >= 1, "the deck's creation is in it");
    assert_eq!(text.lines().count() as u64, 1 + header["events"].as_u64().unwrap());
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(
        !left.iter().any(|n| n.to_string_lossy().ends_with(".part")),
        "nothing half written left: {left:?}"
    );
}

#[test]
fn an_export_never_replaces_the_open_library() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    // Picked in the save panel, by its own name or another way to it.
    let mut picked = vec![
        dir.path().join("library.kata"),
        dir.path().join(".").join("library.kata"),
        dir.path().join("library.kata-wal"),
        dir.path().join("Library.KATA"),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("library.kata"), dir.path().join("link.kata")).unwrap();
        picked.push(dir.path().join("link.kata"));
    }
    for over in picked {
        assert!(commands::export_to(&lib, &over).is_err(), "{} refused", over.display());
    }
    let head = std::fs::read(dir.path().join("library.kata")).unwrap();
    assert!(head.starts_with(b"SQLite format 3\0"), "the library is still a library");
    drop(lib);
    let again = Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    let names: Vec<String> = again.decks(&Day::utc(T0)).unwrap().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["Words"]);
}

#[test]
fn an_export_that_cant_be_written_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let out = dir.path().join("gone").join("Kata export.jsonl");
    assert!(commands::export_to(&lib, &out).is_err());
    assert!(!out.exists());
    assert!(!dir.path().join("gone").exists());
}

/// The export's own half-written file has a name of its own, so a file the
/// person keeps beside the export under a similar name is never touched.
#[test]
fn an_export_leaves_a_neighbour_named_like_its_temporary_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let out = dir.path().join("Kata export.jsonl");
    let neighbour = dir.path().join("Kata export.jsonl.part");
    std::fs::write(&neighbour, "keep").unwrap();
    commands::export_to(&lib, &out).unwrap();
    assert_eq!(std::fs::read_to_string(&neighbour).unwrap(), "keep", "after an export");
    // One that fails: a folder stands where the export would go.
    let blocked = dir.path().join("Blocked.jsonl");
    std::fs::create_dir(&blocked).unwrap();
    let beside = dir.path().join("Blocked.jsonl.part");
    std::fs::write(&beside, "keep").unwrap();
    assert!(commands::export_to(&lib, &blocked).is_err());
    assert_eq!(std::fs::read_to_string(&beside).unwrap(), "keep", "after a failed export");
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.iter().filter(|n| n.to_string_lossy().ends_with(".part")).count(), 2, "{left:?}");
}

/// A long name the system allows is still one the export can be written
/// under, though its half-written file's name is longer.
#[test]
fn an_export_with_a_long_name_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let out = dir.path().join(format!("{}.jsonl", "a".repeat(240)));
    commands::export_to(&lib, &out).unwrap();
    assert!(out.is_file());
}

/// On the iPhone the export is written to a private folder first, then
/// handed to the Files picker to save a copy where the person chooses
/// (decision 155). The file is named for the picker, holds the whole
/// export, and goes with its folder once the picker is done with it, so
/// no copy is left behind; two at once never share a file.
#[test]
fn a_staged_export_is_the_whole_export_and_goes_when_done() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path());
    let staging = dir.path().join("tmp");
    let whole = dir.path().join("whole.jsonl");
    commands::export_to(&lib, &whole).unwrap();
    let staged = commands::stage_export(&lib, &staging).unwrap();
    let other = commands::stage_export(&lib, &staging).unwrap();
    assert_eq!(staged.path().file_name().unwrap(), "Kata export.jsonl");
    assert_ne!(staged.path(), other.path(), "each has its own");
    assert_eq!(std::fs::read(staged.path()).unwrap(), std::fs::read(&whole).unwrap());
    let path = staged.path().to_path_buf();
    drop(staged);
    assert!(!path.exists(), "gone once done");
    assert!(!path.parent().unwrap().exists(), "and its folder");
    assert!(other.path().exists(), "the other is still there");
    drop(other);
    assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 0, "nothing left behind");
}

#[test]
fn unused_images_show_their_size_and_remove() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = library_at(dir.path(), &clock);
    // A made-up PNG: its signature, then filler.
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[7; 1_000]);
    lib.add_media(&png).unwrap();
    clock.advance(A_DAY_MS);
    assert_eq!(commands::unused(&lib).unwrap(), Unused { count: 1, bytes: png.len() as u64 });
    assert_eq!(commands::remove_unused(&mut lib).unwrap(), png.len() as u64);
    assert_eq!(commands::unused(&lib).unwrap(), Unused { count: 0, bytes: 0 });
}

#[test]
fn only_images_are_counted_and_removed_as_images() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = library_at(dir.path(), &clock);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[7; 1_000]);
    lib.add_media(&png).unwrap();
    // A long field kept beside a card, which no card names now.
    let text = lib.add_text(&"long ".repeat(2_000)).unwrap();
    clock.advance(A_DAY_MS);
    assert_eq!(commands::unused(&lib).unwrap(), Unused { count: 1, bytes: png.len() as u64 });
    assert_eq!(commands::remove_unused(&mut lib).unwrap(), png.len() as u64);
    assert!(dir.path().join(&text).exists(), "the text is left alone");
}

#[test]
fn a_rewind_is_listed_with_the_point_that_undoes_it() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = library_at(dir.path(), &clock);
    let names = |lib: &Library| -> Vec<String> {
        lib.decks(&Day::utc(clock.now_ms())).unwrap().into_iter().map(|d| d.name).collect()
    };
    let before = lib.rewind_points().unwrap().remove(0).key;
    clock.advance(2 * 3_600_000);
    lib.create_deck("Later", None).unwrap();
    clock.advance(2 * 3_600_000);
    lib.rewind(&before, &|_, _| {}).unwrap();
    assert_eq!(names(&lib), ["Words"]);
    let rewinds = commands::rewinds(&lib).unwrap();
    assert_eq!(rewinds.len(), 1);
    assert_eq!(rewinds[0].point, before);
    clock.advance(3_600_000);
    lib.rewind(&rewinds[0].undo, &|_, _| {}).unwrap();
    assert_eq!(names(&lib), ["Later", "Words"], "undoing the rewind brings the later deck back");
}

#[test]
fn rewinds_that_cant_be_read_say_so_rather_than_leave_one_out() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = library_at(dir.path(), &clock);
    let before = lib.rewind_points().unwrap().remove(0).key;
    clock.advance(2 * 3_600_000);
    lib.create_deck("Later", None).unwrap();
    clock.advance(2 * 3_600_000);
    lib.rewind(&before, &|_, _| {}).unwrap();
    // The changes can't be read now (another program holds them away).
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("ALTER TABLE events RENAME TO events_away").unwrap();
    let listed = commands::rewinds(&lib);
    other.execute_batch("ALTER TABLE events_away RENAME TO events").unwrap();
    assert!(listed.is_err(), "not a list missing the rewind: {listed:?}");
}

#[test]
fn a_rewind_record_that_doesnt_read_is_left_out_and_the_rest_listed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = library_at(dir.path(), &clock);
    let before = lib.rewind_points().unwrap().remove(0).key;
    clock.advance(2 * 3_600_000);
    lib.create_deck("Later", None).unwrap();
    clock.advance(2 * 3_600_000);
    lib.rewind(&before, &|_, _| {}).unwrap();
    // A record a newer Kata wrote, with a key this one can't read.
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    let list: String =
        other.query_row("SELECT value FROM settings WHERE name = 'rewinds'", [], |r| r.get(0)).unwrap();
    let mut records: Vec<serde_json::Value> = serde_json::from_str(&list).unwrap();
    let mut odd = records[0].clone();
    odd["first_change"] = "zz".into();
    records.insert(0, odd);
    other
        .execute(
            "UPDATE settings SET value = ?1 WHERE name = 'rewinds'",
            [serde_json::to_string(&records).unwrap()],
        )
        .unwrap();
    let listed = commands::rewinds(&lib).unwrap();
    assert_eq!(listed.len(), 1, "the readable one still offered");
}
