// SPDX-License-Identifier: AGPL-3.0-or-later
//! Daily backups in the sync folder.

mod sim;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::io::{self, ErrorKind};

use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::backup::{Seen, back_up, backup_path, day_of, reader};
use kata_sync::folder::{Folder, Listed};
use kata_sync::{FolderTransport, Transport};
use sim::{Faults, Sim, SimFolder, conflict_name};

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
    assert_eq!(name(0), "backups/2026-12-05.jsonl.gz");
    assert_eq!(name(27), "backups/2027-01-01.jsonl.gz");
    assert_eq!(backup_path(day_of(0)), "backups/1970-01-01.jsonl.gz");
    assert_eq!(backup_path(day_of(951_782_400_000)), "backups/2000-02-29.jsonl.gz");
}

#[test]
fn one_backup_a_day_across_devices() {
    let sim = Sim::new(1, Faults::NONE);
    let (a, b) = (sim.device(), sim.device());
    let lib = library();
    assert!(back_up(&a, &lib, NOON, true, &mut Seen::default()).unwrap().wrote);
    sim.step();
    assert!(!back_up(&b, &lib, NOON + 3_600_000, true, &mut Seen::default()).unwrap().wrote);
    assert!(
        back_up(&b, &lib, NOON + DAY, true, &mut Seen::default()).unwrap().wrote,
        "a new day, a new backup"
    );
}

/// Put a backup in the folder for each of the 30 days before today.
fn month_of_backups(sim: &Sim) {
    for days in -30..0 {
        sim.put(&name(days), b"recent\n");
    }
}

/// The 7 newest dates are kept, and the oldest in each of the 4 weeks of
/// age after (counted at a first look from the dates in their names),
/// copies of them too; the rest go (owner decision 21).
#[test]
fn backups_past_the_kept_dates_are_removed() {
    let sim = Sim::new(2, Faults::NONE);
    month_of_backups(&sim);
    for days in [-400, -40, -31] {
        sim.put(&name(days), b"old\n");
    }
    sim.put(&conflict_name(&name(-35)), b"a copy\n");
    sim.put(&conflict_name(&name(-3)), b"a recent copy\n");
    sim.put("backups/notes.txt", b"not ours\n");
    let a = sim.device();
    let done = back_up(&a, &library(), NOON, true, &mut Seen::default()).unwrap();
    let kept = [-31, -27, -20, -13, -6, -5, -4, -3, -2, -1, 0];
    for days in (-31..=0).chain([-400, -40]) {
        assert_eq!(a.has(&name(days)), kept.contains(&days), "{days}");
    }
    assert!(!a.has(&conflict_name(&name(-35))));
    for kept in [conflict_name(&name(-3)), "backups/notes.txt".into()] {
        assert!(a.has(&kept), "{kept}");
    }
    assert_eq!(done.removed, 24);
}

/// A device whose clock is fast never empties the history: the newest
/// backups are kept by when they appeared, not by its idea of their age
/// (found by review: 61 days fast left only its own).
#[test]
fn a_device_with_a_fast_clock_never_empties_the_history() {
    let sim = Sim::new(6, Faults::NONE);
    month_of_backups(&sim);
    let a = sim.device();
    back_up(&a, &library(), NOON + 61 * DAY, true, &mut Seen::default()).unwrap();
    for days in -6..0 {
        assert!(a.has(&name(days)), "{days}");
    }
}

/// Devices whose clocks disagree by weeks never take turns writing and
/// removing backups (found by review: a full export every round).
#[test]
fn clocks_that_disagree_never_churn_backups() {
    for skew in [-365 * DAY, 61 * DAY] {
        let sim = Sim::new(9, Faults::NONE);
        month_of_backups(&sim);
        let (good, wrong) = (sim.device(), sim.device());
        let lib = library();
        let (mut written, mut removed) = (0, 0);
        let mut seen = [Seen::default(), Seen::default()];
        // A first round each settles what each keeps; then nothing churns.
        for (i, (folder, now)) in [(&good, NOON), (&wrong, NOON + skew)].into_iter().enumerate() {
            back_up(folder, &lib, now, true, &mut seen[i]).unwrap();
            sim.step();
        }
        for round in 1..10 {
            for (i, (folder, now)) in [(&good, NOON + round * 60_000), (&wrong, NOON + round * 60_000 + skew)]
                .into_iter()
                .enumerate()
            {
                let done = back_up(folder, &lib, now, true, &mut seen[i]).unwrap();
                written += u32::from(done.wrote);
                removed += done.removed;
                sim.step();
            }
        }
        assert!(written == 0 && removed == 0, "skew {skew}: wrote {written}, removed {removed}");
    }
}

/// A device that hasn't taken in all the folder claims leaves the day's
/// backup to one that has (found by review: a new device wrote one holding
/// nothing, and the others then wrote none that day)...
#[test]
fn a_device_behind_leaves_the_day_s_backup() {
    let sim = Sim::new(8, Faults::NONE);
    let a = sim.device();
    let lib = library();
    back_up(&a, &lib, NOON - DAY, true, &mut Seen::default()).unwrap();
    sim.step();
    assert!(!back_up(&a, &lib, NOON, false, &mut Seen::default()).unwrap().wrote);
    assert!(back_up(&a, &lib, NOON, true, &mut Seen::default()).unwrap().wrote);
}

/// ...but writes a partial one when yesterday's is missing too, so a folder
/// that never catches up (a gone device's events lost) still gets backups.
#[test]
fn a_device_behind_still_backs_up_every_other_day() {
    let sim = Sim::new(10, Faults::NONE);
    let a = sim.device();
    assert!(back_up(&a, &library(), NOON, false, &mut Seen::default()).unwrap().wrote);
    sim.step();
    assert!(sim.paths().contains(&name(0).replace(".jsonl", " partial.jsonl")));
}

/// A sync round only counts as caught up once it holds all the folder
/// claims.
#[test]
fn a_round_behind_the_folder_leaves_the_backup() {
    let sim = Sim::new(11, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut a = library();
    let mut sync_a = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert!(sync_a.sync(&mut a).unwrap().backed_up);
    sim.step();
    for path in sim.paths().into_iter().filter(|p| p.starts_with("log/")) {
        sim.stick(&path);
    }
    clock.advance(DAY);
    let mut b = Library::open_in_memory(Box::new(ManualClock::new(NOON))).unwrap();
    let mut sync_b = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert!(!sync_b.sync(&mut b).unwrap().backed_up, "a device behind wrote the backup");
    sim.step();
    assert!(sync_a.sync(&mut a).unwrap().backed_up);
}

#[test]
fn a_device_with_a_slow_clock_never_removes_a_recent_backup() {
    let sim = Sim::new(3, Faults::NONE);
    for days in [-29, -10, 0] {
        sim.put(&name(days), b"recent\n");
    }
    let a = sim.device();
    // Its clock is 40 days behind: every backup looks recent or future.
    let done = back_up(&a, &library(), NOON - 40 * DAY, true, &mut Seen::default()).unwrap();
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
    back_up(&a, &lib, NOON, true, &mut Seen::default()).unwrap();
    let bytes = a.read(&name(0), u64::MAX).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let restored = Library::import_export(
        &dir.path().join("restored.kata"),
        Box::new(ManualClock::new(NOON)),
        &mut reader(&bytes[..]),
    )
    .unwrap();
    assert!(restored.snapshot().unwrap() == lib.snapshot().unwrap(), "the restore differs");
}

/// A backup is gzip, a quarter or less of the export's size for a library
/// of a few hundred cards (owner decision 18).
#[test]
fn a_backup_is_compressed() {
    let sim = Sim::new(4, Faults::NONE);
    let a = sim.device();
    let mut lib = library();
    let deck = lib.create_deck("Words", None).unwrap();
    let cards = (0..200)
        .map(|i| NewCard {
            kind: CardKind::Basic,
            front: format!("What does word {i} mean?"),
            back: format!("Meaning number {i}, with an example sentence."),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, cards).unwrap();
    back_up(&a, &lib, NOON, true, &mut Seen::default()).unwrap();
    let bytes = a.read(&name(0), u64::MAX).unwrap();
    assert_eq!(bytes[..2], [0x1f, 0x8b], "not gzip");
    let mut export = Vec::new();
    lib.export(&mut export).unwrap();
    assert!(bytes.len() * 4 <= export.len(), "{} of {}", bytes.len(), export.len());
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
    month_of_backups(&sim);
    sim.put(&format!("backups/2020-01-01 {}.jsonl.gz", "x".repeat(195)), b"junk\n");
    sim.put(&name(-40), b"old\n");
    let folder = sim.device();
    sim.step();
    back_up(&folder, &library(), NOON, true, &mut Seen::default()).unwrap();
    sim.step();
    assert!(!sim.paths().contains(&name(-40)));
}

/// The events a backup in the folder restores.
fn restores(sim: &Sim, path: &str) -> usize {
    let bytes = sim.device().read(path, u64::MAX).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let restored = Library::import_export(
        &dir.path().join("restored.kata"),
        Box::new(ManualClock::new(NOON)),
        &mut reader(&bytes[..]),
    )
    .unwrap();
    restored.events_since(&VersionVector::default()).unwrap().len()
}

/// After a day nobody synced, a device still behind writes the day's backup
/// only as a partial one, so the device holding everything still writes the
/// full one (found by review: the day's only backup held nothing).
#[test]
fn a_skipped_day_never_lets_a_device_behind_write_the_full_backup() {
    let sim = Sim::new(12, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut a = library();
    let mut sync_a = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert!(sync_a.sync(&mut a).unwrap().backed_up);
    sim.step();
    for path in sim.paths().into_iter().filter(|p| p.starts_with("log/")) {
        sim.stick(&path);
    }
    clock.advance(2 * DAY);
    let mut b = Library::open_in_memory(Box::new(ManualClock::new(NOON))).unwrap();
    let mut sync_b = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    let behind = sync_b.sync(&mut b).unwrap();
    assert!(!behind.backed_up && behind.partial_backup, "{behind:?}");
    sim.step();
    let full = sync_a.sync(&mut a).unwrap();
    assert!(full.backed_up && !full.partial_backup, "{full:?}");
    let held = a.events_since(&VersionVector::default()).unwrap().len();
    assert_eq!(restores(&sim, &name(2)), held, "the day's backup misses events the folder held");
    let partial = name(2).replace(".jsonl", " partial.jsonl");
    assert!(sim.paths().contains(&partial), "{:?}", sim.paths());
}

/// A round that couldn't list a writer's folder doesn't know what that
/// writer published, so it leaves the day's backup (found by review: no
/// test needed the survey to be whole).
#[test]
fn a_writer_folder_that_can_t_be_listed_leaves_the_backup() {
    let sim = Sim::new(13, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut a = library();
    let mut sync_a = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert!(sync_a.sync(&mut a).unwrap().backed_up);
    sim.step();
    clock.advance(DAY);
    let writer = format!("log/{}", a.device());
    sim.fail(&writer, ErrorKind::PermissionDenied);
    let mut b = Library::open_in_memory(Box::new(ManualClock::new(NOON))).unwrap();
    let mut sync_b = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert!(!sync_b.sync(&mut b).unwrap().backed_up, "a round that missed a writer wrote the backup");
}

/// A partial backup counts as a copy of its date's: it expires with it
/// (found by review: nothing failed with partials never expiring).
#[test]
fn a_partial_backup_expires_with_its_date() {
    let sim = Sim::new(14, Faults::NONE);
    month_of_backups(&sim);
    let old = name(-40).replace(".jsonl", " partial.jsonl");
    sim.put(&old, b"old\n");
    let a = sim.device();
    back_up(&a, &library(), NOON, true, &mut Seen::default()).unwrap();
    assert!(!a.has(&old));
}

/// A device whose clock runs a year fast never stops the others' backups:
/// backups are kept in the order they appear, not by the dates in their
/// names (owner decision 20; before, the history paused for a year).
#[test]
fn a_fast_clock_never_stops_the_history() {
    let sim = Sim::new(15, Faults::NONE);
    let real = ManualClock::new(NOON);
    let fast = ManualClock::new(NOON + 365 * DAY);
    let (mut lib_a, mut lib_f) = (library(), library());
    let mut a = FolderTransport::new(sim.device(), Box::new(real.clone()));
    let mut f = FolderTransport::new(sim.device(), Box::new(fast.clone()));
    for day in 0..40 {
        let mut written = 0;
        for _ in 0..3 {
            f.sync(&mut lib_f).unwrap();
            written += u32::from(a.sync(&mut lib_a).unwrap().backed_up);
            sim.step();
        }
        assert!(written <= 1, "day {day}: today's backup written {written} times");
        assert!(sim.paths().contains(&name(day)), "day {day}: today's backup is missing");
        real.advance(DAY);
        fast.advance(DAY);
    }
    // Its backups share the newest 7 with the real ones, two a day.
    let paths = sim.paths();
    let gone: Vec<i64> = (37..40).filter(|&day| !paths.contains(&name(day))).collect();
    assert!(gone.is_empty(), "recent days gone: {gone:?}");
}

/// The order backups appeared in is kept in the library, so a restart
/// never ranks them by the dates in their names again.
#[test]
fn the_order_backups_appeared_in_outlasts_a_restart() {
    let sim = Sim::new(16, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let future = name(400);
    sim.put(&future, b"from a clock far ahead\n");
    sim.step();
    let mut lib = library();
    for _ in 0..40 {
        let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
        sync.sync(&mut lib).unwrap();
        sim.step();
        clock.advance(DAY);
    }
    // The weekly backups reach 34 back; the first to appear is older.
    assert!(!sim.paths().contains(&future), "the first to appear outlived 39 newer ones");
}

/// A clock a year out is reported on the device whose clock is behind the
/// other's: it sees a new backup dated ahead. The device ahead is not
/// warned itself; the others are.
#[test]
fn a_clock_far_off_is_reported() {
    let sim = Sim::new(17, Faults::NONE);
    month_of_backups(&sim);
    let real = ManualClock::new(NOON);
    let fast = ManualClock::new(NOON + 365 * DAY);
    let (mut lib_a, mut lib_f) = (library(), library());
    let mut a = FolderTransport::new(sim.device(), Box::new(real.clone()));
    let mut f = FolderTransport::new(sim.device(), Box::new(fast.clone()));
    sim.step();
    assert_eq!(f.sync(&mut lib_f).unwrap().clock_doubt, None, "nothing new at a first look");
    sim.step();
    let behind = a.sync(&mut lib_a).unwrap();
    assert_eq!(behind.clock_doubt.map(|d| d.to_string()).as_deref(), Some("2027-12-05"), "{behind:?}");
}

/// Ordinary backups raise no doubt: months of them at a first look, one
/// a little ahead (midnight on a clock a minute fast), or one written
/// offline and uploaded a week late.
#[test]
fn ordinary_backups_raise_no_clock_doubt() {
    let sim = Sim::new(18, Faults::NONE);
    // A folder synced about once a week: its backups go back months.
    for weeks in 2..20 {
        sim.put(&name(-7 * weeks), b"weekly\n");
    }
    sim.put(&name(1), b"a clock a minute fast, just past midnight\n");
    sim.step();
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    assert_eq!(sync.sync(&mut lib).unwrap().clock_doubt, None);
    sim.put(&name(-7), b"uploaded a week late\n");
    sim.step();
    assert_eq!(sync.sync(&mut lib).unwrap().clock_doubt, None);
}

/// A device whose clock ran weeks fast and was put right (or retired) never
/// stops the backups: a date its backups already hold gets a fresh one, on
/// devices restarted daily too (found by review: 12 days in a row with
/// none).
#[test]
fn a_fast_clock_put_right_never_stops_the_history() {
    let sim = Sim::new(19, Faults::NONE);
    let real = ManualClock::new(NOON);
    let fast = ManualClock::new(NOON + 20 * DAY);
    let (mut lib_a, mut lib_f) = (library(), library());
    let mut f = FolderTransport::new(sim.device(), Box::new(fast.clone()));
    for day in 0..55 {
        // Restarted each day: when it first saw each date outlasts that.
        let mut a = FolderTransport::new(sim.device(), Box::new(real.clone()));
        let mut written = 0;
        for _ in 0..3 {
            if day < 30 {
                f.sync(&mut lib_f).unwrap();
            }
            written += u32::from(a.sync(&mut lib_a).unwrap().backed_up);
            sim.step();
        }
        assert!(day < 30 || written == 1, "day {day}: written {written} times after the fast clock stopped");
        real.advance(DAY);
        fast.advance(DAY);
    }
}

/// A folder that lists `backups/` as nothing for a round.
struct Blind<'a> {
    folder: &'a SimFolder,
    blind: Cell<bool>,
}

impl Folder for Blind<'_> {
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        if self.blind.get() && dir == "backups" { Ok(Vec::new()) } else { self.folder.list(dir) }
    }

    fn request(&self, path: &str) -> io::Result<()> {
        self.folder.request(path)
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.folder.read(path, limit)
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.folder.create(path, bytes)
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        self.folder.remove(path)
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.folder.remove_dir(dir)
    }

    fn place(&self) -> String {
        self.folder.place()
    }
}

/// A listing that shows no backups for a round forgets none of their order,
/// so the next round never takes the day's new backup for the oldest
/// (found by review: today's backup removed).
#[test]
fn a_listing_that_shows_nothing_loses_no_backup() {
    let sim = Sim::new(20, Faults::NONE);
    for days in -6..0 {
        sim.put(&name(days), b"recent\n");
    }
    let device = sim.device();
    let folder = Blind { folder: &device, blind: Cell::new(false) };
    let (lib, mut seen) = (library(), Seen::default());
    sim.step();
    back_up(&folder, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    folder.blind.set(true);
    assert!(back_up(&folder, &lib, NOON + DAY, true, &mut seen).unwrap().wrote);
    sim.step();
    folder.blind.set(false);
    let done = back_up(&folder, &lib, NOON + DAY + 3_600_000, true, &mut seen).unwrap();
    sim.step();
    assert!(device.has(&name(1)), "the day's backup was removed");
    assert_eq!(done.removed, 0, "{done:?}");
}

/// A device back after weeks away sees the backups written meanwhile as
/// new: they are no sign of a clock set wrong (found by review).
#[test]
fn a_device_back_from_a_break_raises_no_clock_doubt() {
    let sim = Sim::new(21, Faults::NONE);
    month_of_backups(&sim);
    sim.step();
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    sync.sync(&mut lib).unwrap();
    for day in 1..45 {
        sim.put(&name(day), b"written while it was away\n");
    }
    sim.step();
    clock.advance(45 * DAY);
    let back = sync.sync(&mut lib).unwrap();
    assert_eq!(back.clock_doubt, None, "{back:?}");
}

/// The warning stops once the clock is put right, though its backups stay
/// in the folder for weeks (found by review: warned for 31 days).
#[test]
fn the_clock_warning_stops_once_the_clock_is_put_right() {
    let sim = Sim::new(22, Faults::NONE);
    month_of_backups(&sim);
    sim.step();
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    sync.sync(&mut lib).unwrap();
    sim.put(&name(60), b"from a clock two months fast\n");
    sim.step();
    assert!(sync.sync(&mut lib).unwrap().clock_doubt.is_some());
    sim.step();
    clock.advance(DAY);
    let later = sync.sync(&mut lib).unwrap();
    assert_eq!(later.clock_doubt, None, "{later:?}");
}

/// The order kept in the library stays bounded (the 70 remembered and
/// today's), however long the folder is used.
#[test]
fn the_backup_order_kept_stays_small() {
    let sim = Sim::new(23, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
    for _ in 0..100 {
        sync.sync(&mut lib).unwrap();
        sim.step();
        clock.advance(DAY);
    }
    let kept = lib.sync_counts().unwrap().into_keys().filter(|k| k.contains("\nseen ")).count();
    assert!(kept <= 71, "{kept} dates' order kept");
}

/// A recent date gone from the folder (removed by another device) is still
/// remembered, but never takes the place of a backup that is there.
#[test]
fn a_backup_gone_from_the_folder_never_costs_another() {
    let sim = Sim::new(24, Faults::NONE);
    for days in -6..0 {
        sim.put(&name(days), b"recent\n");
    }
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    sim.step();
    back_up(&device, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    for days in [-2, -1] {
        device.remove(&name(days)).unwrap();
    }
    for days in [1, 2] {
        sim.put(&name(days), b"from clocks a little fast\n");
    }
    sim.step();
    let done = back_up(&device, &lib, NOON + 3_600_000, true, &mut seen).unwrap();
    assert_eq!(done.removed, 0, "7 dates there, 7 kept");
}

/// A device alone whose clock ran weeks fast, put right, still backs up
/// every day: its own early dates count as early once its clock goes back
/// (found by review: 20 days in a row with none).
#[test]
fn a_lone_fast_clock_put_right_never_stops_the_history() {
    for fast in [5, 20] {
        let sim = Sim::new(25, Faults::NONE);
        let device = sim.device();
        let (lib, mut seen) = (library(), Seen::default());
        for day in 0..30 {
            back_up(&device, &lib, NOON + (day + fast) * DAY, true, &mut seen).unwrap();
            sim.step();
        }
        for day in 30..55 {
            let wrote = back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap().wrote;
            sim.step();
            assert!(wrote, "{fast} days fast, day {day}: no backup");
        }
    }
}

/// Partial backups go on past dates a fast clock took early, so a folder
/// that never catches up still gets one every other day (found by review:
/// 20 days with none).
#[test]
fn partial_backups_go_on_past_early_dates() {
    for (fast, kind) in [(5, " partial"), (20, " partial"), (5, "")] {
        let sim = Sim::new(26, Faults::NONE);
        let device = sim.device();
        let (lib, mut seen) = (library(), Seen::default());
        let mut none_since = 1;
        for day in 0..55 {
            if day < 30 {
                sim.put(
                    &name(day + fast).replace(".jsonl", &format!("{kind}.jsonl")),
                    b"from a clock fast\n",
                );
                sim.step();
            }
            let wrote = back_up(&device, &lib, NOON + day * DAY, false, &mut seen).unwrap().wrote;
            sim.step();
            assert!(!wrote || none_since > 0, "{fast} days fast ({kind}), day {day}: two days running");
            none_since = if wrote { 0 } else { none_since + 1 };
            assert!(none_since < 2, "{fast} days fast ({kind}), day {day}: none for {none_since} days");
        }
    }
}

/// A date seen a little early (a clock a few minutes fast at midnight) is
/// no early backup: no fresh one is written beside it.
#[test]
fn a_clock_minutes_fast_at_midnight_needs_no_fresh_backup() {
    let sim = Sim::new(27, Faults::NONE);
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    let midnight = NOON + DAY / 2;
    back_up(&device, &lib, midnight - 120_000, true, &mut seen).unwrap();
    sim.put(&name(1), b"from a clock two minutes fast\n");
    sim.step();
    back_up(&device, &lib, midnight - 60_000, true, &mut seen).unwrap();
    sim.step();
    assert!(!back_up(&device, &lib, NOON + DAY, true, &mut seen).unwrap().wrote);
}

/// A date seen more than 2 days early gets a fresh backup when it comes.
#[test]
fn a_date_seen_days_early_gets_a_fresh_backup() {
    let sim = Sim::new(28, Faults::NONE);
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    sim.put(&name(3), b"from a clock three days fast\n");
    sim.step();
    back_up(&device, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    assert!(back_up(&device, &lib, NOON + 3 * DAY, true, &mut seen).unwrap().wrote);
    sim.step();
    assert!(device.has(&name(3).replace(".jsonl", " fresh.jsonl")));
}

/// The 7 backups to appear last are kept, and 4 older ones about a week
/// apart: about five weeks back in 11 backups (owner decisions 18, 21, 23).
#[test]
fn a_week_of_days_and_four_weekly_backups_are_kept() {
    let sim = Sim::new(29, Faults::NONE);
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    let last = 60;
    for day in 0..=last {
        back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    let ages: Vec<i64> = (0..=last).filter(|&day| device.has(&name(day))).map(|day| last - day).collect();
    assert_eq!(ages.len(), 11, "{ages:?}");
    let weeks: BTreeSet<i64> = ages.iter().filter(|&&age| age >= 7).map(|age| age / 7).collect();
    assert_eq!(weeks, (1..=4).collect(), "{ages:?}");
}

/// A device's first look at a folder keeps its weekly backups: dates it has
/// never seen are as old as their names say, unless dated ahead.
#[test]
fn a_new_device_keeps_the_weekly_backups() {
    let sim = Sim::new(30, Faults::NONE);
    for days in [-30, -23, -16, -9, -6, -5, -4, -3, -2, -1, 0] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let done = back_up(&device, &library(), NOON, true, &mut Seen::default()).unwrap();
    assert_eq!(done.removed, 0, "{done:?}");
}

/// A fresh backup another device wrote is its day's backup: a device behind
/// waits a day after it, as after any other.
#[test]
fn another_device_s_fresh_backup_counts_for_its_day() {
    for kind in [" fresh partial", " fresh"] {
        let sim = Sim::new(31, Faults::NONE);
        let device = sim.device();
        let (lib, mut seen) = (library(), Seen::default());
        sim.put(&name(3).replace(".jsonl", " partial.jsonl"), b"from a clock three days fast\n");
        sim.step();
        for day in 0..3 {
            back_up(&device, &lib, NOON + day * DAY, false, &mut seen).unwrap();
            sim.step();
        }
        sim.put(&name(3).replace(".jsonl", &format!("{kind}.jsonl")), b"from another device\n");
        sim.step();
        back_up(&device, &lib, NOON + 3 * DAY, false, &mut seen).unwrap();
        sim.step();
        assert!(!back_up(&device, &lib, NOON + 4 * DAY, false, &mut seen).unwrap().wrote, "{kind}");
    }
}

/// A date seen exactly 2 days early is within the margin: no fresh backup.
#[test]
fn a_date_seen_two_days_early_needs_no_fresh_backup() {
    let sim = Sim::new(32, Faults::NONE);
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    sim.put(&name(2), b"from a clock two days fast\n");
    sim.step();
    back_up(&device, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    assert!(!back_up(&device, &lib, NOON + 2 * DAY, true, &mut seen).unwrap().wrote);
}

/// A new backup dated 2 days ahead is within the margin; 3 days ahead
/// says a clock looks wrong.
#[test]
fn the_clock_warning_starts_past_two_days_ahead() {
    for (ahead, doubt) in [(2, false), (3, true)] {
        let sim = Sim::new(33, Faults::NONE);
        let device = sim.device();
        let mut seen = Seen::default();
        back_up(&device, &library(), NOON, true, &mut seen).unwrap();
        sim.step();
        sim.put(&name(ahead), b"from a clock fast\n");
        sim.step();
        let done = back_up(&device, &library(), NOON + 60_000, true, &mut seen).unwrap();
        assert_eq!(done.clock_doubt.is_some(), doubt, "{ahead} days ahead: {done:?}");
    }
}

/// A weekly backup missing from one listing keeps its place when it comes
/// back, so it costs no daily one (found by review: the oldest weekly one
/// had been forgotten and came back as the newest).
#[test]
fn a_weekly_backup_missing_from_one_listing_costs_nothing() {
    let sim = Sim::new(34, Faults::NONE);
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    for day in 0..=60 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    let held = |device: &SimFolder| -> Vec<i64> { (0..=60).filter(|&day| device.has(&name(day))).collect() };
    let before = held(&device);
    let oldest = before[0];
    let bytes = device.read(&name(oldest), u64::MAX).unwrap();
    device.remove(&name(oldest)).unwrap();
    sim.step();
    back_up(&device, &lib, NOON + 60 * DAY + 60_000, true, &mut seen).unwrap();
    sim.step();
    sim.put(&name(oldest), &bytes);
    sim.step();
    let done = back_up(&device, &lib, NOON + 60 * DAY + 120_000, true, &mut seen).unwrap();
    assert_eq!((held(&device), done.removed), (before, 0));
}

/// Ages (from day `last`) of the backups held for the days in `range`.
fn held_ages(device: &SimFolder, range: std::ops::RangeInclusive<i64>, last: i64) -> Vec<i64> {
    range.filter(|&day| device.has(&name(day))).map(|day| last - day).collect()
}

/// The weeks of age (from day `last`, a backup a day) the backups held
/// for the days in `range` fall in, after the first.
fn weeks_held(device: &SimFolder, range: std::ops::RangeInclusive<i64>, last: i64) -> BTreeSet<i64> {
    held_ages(device, range, last).into_iter().filter(|&age| age >= 7).map(|age| age / 7).collect()
}

/// A clock set back for one round and then put right loses no weekly
/// backup: ages count backups, not days (owner decision 23; found by
/// review: a year back lost all four).
#[test]
fn a_clock_set_back_once_keeps_the_weekly_backups() {
    for back in [365, 10, 3] {
        let sim = Sim::new(35, Faults::NONE);
        let device = sim.device();
        let (lib, mut seen) = (library(), Seen::default());
        for day in 0..=60 {
            back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
            sim.step();
        }
        back_up(&device, &lib, NOON + 60 * DAY + 3_600_000 - back * DAY, true, &mut seen).unwrap();
        sim.step();
        back_up(&device, &lib, NOON + 61 * DAY, true, &mut seen).unwrap();
        sim.step();
        assert_eq!(weeks_held(&device, 0..=61, 61), (1..=4).collect(), "{back} days back");
    }
}

/// A device that starts at 1 January 1970 for a round (a flat clock
/// battery), restarted every day, keeps the weekly backups.
#[test]
fn a_flat_clock_battery_keeps_the_weekly_backups() {
    let sim = Sim::new(36, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    for day in 0..=61 {
        if day == 60 {
            let mut sync = FolderTransport::new(sim.device(), Box::new(ManualClock::new(3_600_000)));
            sync.sync(&mut lib).unwrap();
            sim.step();
        }
        let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
        sync.sync(&mut lib).unwrap();
        sim.step();
        clock.advance(DAY);
    }
    assert_eq!(weeks_held(&sim.device(), 0..=61, 61), (1..=4).collect());
}

/// A new device whose clock is a month fast keeps the weekly backups on
/// its first look; its own new backup costs the oldest daily one.
#[test]
fn a_new_device_with_a_fast_clock_keeps_the_weekly_backups() {
    let sim = Sim::new(37, Faults::NONE);
    for days in [-30, -23, -16, -9, -6, -5, -4, -3, -2, -1, 0] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    back_up(&device, &library(), NOON + 30 * DAY, true, &mut Seen::default()).unwrap();
    let held: Vec<i64> = (-30..=30).filter(|&day| device.has(&name(day))).collect();
    assert_eq!(held, [-30, -23, -16, -9, -5, -4, -3, -2, -1, 0, 30]);
}

/// Beside a device whose clock is wrong by days or years, the folder keeps
/// exactly 11 backups (found by review: 10 days off left the newest 7).
/// Measured: with two backups a day they reach 14 to 17 days back, and 28
/// to 34 with every clock right.
#[test]
fn a_wrong_clock_never_cuts_the_history() {
    for skew in [0, 3, 10, 30, 400, -10, -30, -400] {
        let sim = Sim::new(38, Faults::NONE);
        let (right, wrong) = (sim.device(), sim.device());
        let lib = library();
        let (mut seen_right, mut seen_wrong) = (Seen::default(), Seen::default());
        for day in 0..=80 {
            for round in 0..3 {
                let at = NOON + day * DAY + round * 3_600_000;
                back_up(&right, &lib, at, true, &mut seen_right).unwrap();
                sim.step();
                back_up(&wrong, &lib, at + skew * DAY, true, &mut seen_wrong).unwrap();
                sim.step();
            }
            let held = sim.paths().iter().filter(|p| p.starts_with("backups/")).count();
            assert!(day < 40 || held == 11, "{skew} days off, day {day}: {held} backups");
        }
    }
}

/// A device whose day's backup was written early, behind at first and then
/// caught up, writes a full backup of the day's work.
#[test]
fn a_partial_beside_an_early_backup_still_gets_a_full_one() {
    let sim = Sim::new(39, Faults::NONE);
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    sim.put(&name(5), b"from a clock five days fast\n");
    sim.step();
    for day in 0..5 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    device.remove(&name(4)).unwrap();
    sim.step();
    assert!(back_up(&device, &lib, NOON + 5 * DAY, false, &mut seen).unwrap().wrote);
    sim.step();
    assert!(back_up(&device, &lib, NOON + 5 * DAY + 60_000, true, &mut seen).unwrap().wrote);
}

/// A device restarted every day keeps the weekly backups: the order is
/// kept with its library.
#[test]
fn weekly_backups_outlast_daily_restarts() {
    let sim = Sim::new(40, Faults::NONE);
    let clock = ManualClock::new(NOON);
    let mut lib = library();
    for _ in 0..=60 {
        let mut sync = FolderTransport::new(sim.device(), Box::new(clock.clone()));
        sync.sync(&mut lib).unwrap();
        sim.step();
        clock.advance(DAY);
    }
    assert_eq!(weeks_held(&sim.device(), 0..=60, 60), (1..=4).collect());
}

/// A first look at a folder holding a backup dated far ahead keeps the
/// weekly backups: only dates up to today are spaced by their names.
#[test]
fn a_first_look_past_a_date_far_ahead_keeps_the_weekly_backups() {
    let sim = Sim::new(41, Faults::NONE);
    for days in [-30, -23, -16, -9, -6, -5, -4, -3, -2, -1, 0, 400] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    back_up(&device, &library(), NOON, true, &mut Seen::default()).unwrap();
    for days in [-30, -23, -16, -9] {
        assert!(device.has(&name(days)), "{days}");
    }
}

/// At a first look, a long break between backups counts as a week at
/// most: days nobody synced age nothing away.
#[test]
fn a_first_look_past_a_long_break_keeps_the_backup_before_it() {
    let sim = Sim::new(42, Faults::NONE);
    for days in [-100, -9, -6, -5, -4, -3, -2, -1, 0] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let done = back_up(&device, &library(), NOON, true, &mut Seen::default()).unwrap();
    assert_eq!(done.removed, 0, "{done:?}");
}
