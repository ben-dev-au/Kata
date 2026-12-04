// SPDX-License-Identifier: AGPL-3.0-or-later
//! Daily backups in the sync folder.

mod sim;

use std::io::{BufReader, ErrorKind};

use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_sync::backup::{back_up, backup_path, day_of};
use kata_sync::folder::Folder;
use kata_sync::{FolderTransport, Transport};
use sim::{Faults, Sim, conflict_name};

/// Noon UTC on 5 Dec 2026.
const NOON: i64 = 1_796_472_000_000;
const DAY: i64 = 86_400_000;

fn library() -> Library {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(NOON))).unwrap();
    let deck = lib.create_deck("Deck", None).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: "Q".into(),
        back: "A".into(),
        extra: String::new(),
        tags: vec![],
    };
    lib.add_cards(deck, vec![card]).unwrap();
    lib
}

fn name(days_from_now: i64) -> String {
    backup_path(day_of(NOON + days_from_now * DAY))
}

#[test]
fn backup_names_are_utc_dates() {
    assert_eq!(name(0), "backups/2026-12-05.jsonl");
    assert_eq!(name(27), "backups/2027-01-01.jsonl");
    assert_eq!(backup_path(day_of(0)), "backups/1970-01-01.jsonl");
    assert_eq!(backup_path(day_of(951_782_400_000)), "backups/2000-02-29.jsonl");
}

#[test]
fn one_backup_a_day_across_devices() {
    let sim = Sim::new(1, Faults::NONE);
    let (a, b) = (sim.device(), sim.device());
    let lib = library();
    assert!(back_up(&a, &lib, NOON).unwrap().wrote);
    sim.step();
    assert!(!back_up(&b, &lib, NOON + 3_600_000).unwrap().wrote);
    assert!(back_up(&b, &lib, NOON + DAY).unwrap().wrote, "a new day, a new backup");
}

#[test]
fn backups_past_thirty_days_are_removed() {
    let sim = Sim::new(2, Faults::NONE);
    for days in [-400, -40, -31, -30, -1, 1] {
        sim.put(&name(days), b"old\n");
    }
    sim.put(&conflict_name(&name(-35)), b"a copy\n");
    sim.put(&conflict_name(&name(-3)), b"a recent copy\n");
    sim.put("backups/notes.txt", b"not ours\n");
    let a = sim.device();
    let done = back_up(&a, &library(), NOON).unwrap();
    assert_eq!(done.removed, 4);
    for days in [-400, -40, -31] {
        assert!(!a.has(&name(days)), "{days}");
    }
    assert!(!a.has(&conflict_name(&name(-35))));
    for kept in [name(-30), name(-1), name(0), name(1), conflict_name(&name(-3)), "backups/notes.txt".into()]
    {
        assert!(a.has(&kept), "{kept}");
    }
}

#[test]
fn a_device_with_a_slow_clock_never_removes_a_recent_backup() {
    let sim = Sim::new(3, Faults::NONE);
    for days in [-29, -10, 0] {
        sim.put(&name(days), b"recent\n");
    }
    let a = sim.device();
    // Its clock is 40 days behind: every backup looks recent or future.
    let done = back_up(&a, &library(), NOON - 40 * DAY).unwrap();
    assert_eq!(done.removed, 0);
    for days in [-29, -10, 0] {
        assert!(a.has(&name(days)));
    }
}

#[test]
fn a_backup_restores_the_library() {
    let sim = Sim::new(4, Faults::NONE);
    let a = sim.device();
    let lib = library();
    back_up(&a, &lib, NOON).unwrap();
    let bytes = a.read(&name(0), u64::MAX).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let restored = Library::import_export(
        &dir.path().join("restored.kata"),
        Box::new(ManualClock::new(NOON)),
        &mut BufReader::new(&bytes[..]),
    )
    .unwrap();
    assert!(restored.snapshot().unwrap() == lib.snapshot().unwrap(), "the restore differs");
}

/// A sync round writes the day's backup once, and the next day's when that
/// day comes.
#[test]
fn a_round_backs_up_once_a_day() {
    let sim = Sim::new(3, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert!(sync.sync(&mut lib).unwrap().backed_up);
    assert!(sim.paths().contains(&name(0)));
    assert!(!sync.sync(&mut lib).unwrap().backed_up);
    clock.advance(DAY);
    assert!(sync.sync(&mut lib).unwrap().backed_up);
    assert!(sim.paths().contains(&name(1)));
}

/// A backup that can't be made never stops sync.
#[test]
fn a_bad_backups_folder_never_stops_a_round() {
    let sim = Sim::new(4, Faults::NONE);
    sim.fail("backups", ErrorKind::NotADirectory);
    let mut lib = library();
    let mut sync = FolderTransport::new(sim.device(), Box::new(ManualClock::new(NOON)));
    let report = sync.sync(&mut lib).unwrap();
    assert!(report.published > 0 && !report.backed_up, "{report:?}");
    assert!(report.skipped > 0, "the backup counts as skipped");
}

/// One entry that can't be removed never stops old backups going.
#[test]
fn a_bad_backup_entry_never_stops_pruning() {
    let sim = Sim::new(5, Faults::NONE);
    sim.put(&format!("backups/2020-01-01 {}.jsonl", "x".repeat(195)), b"junk\n");
    sim.put(&name(-40), b"old\n");
    let folder = sim.device();
    sim.step();
    let done = back_up(&folder, &library(), NOON).unwrap();
    assert_eq!(done.removed, 1);
    assert!(!sim.paths().contains(&name(-40)));
}
