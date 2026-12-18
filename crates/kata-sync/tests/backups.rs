// SPDX-License-Identifier: AGPL-3.0-or-later
//! Daily backups in the sync folder.

mod sim;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};

use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::backup::{Kept, Seen, back_up, backup_path, day_of, reader};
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

/// A folder whose `backups/` listing shows only the names in `shown`,
/// while it is set: a listing that misses some files for a while.
struct Shown<'a> {
    folder: &'a SimFolder,
    shown: RefCell<Option<Vec<String>>>,
}

impl<'a> Shown<'a> {
    fn new(folder: &'a SimFolder) -> Self {
        Self { folder, shown: RefCell::new(None) }
    }

    /// Show only the backups of `days`, or every one for `None`.
    fn show(&self, days: Option<&[i64]>) {
        *self.shown.borrow_mut() =
            days.map(|days| days.iter().map(|&day| name(day)[8..].to_string()).collect());
    }
}

impl Folder for Shown<'_> {
    fn round_begins(&self) {
        self.folder.round_begins();
    }
    fn round_ends(&self) {
        self.folder.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        let all = self.folder.list(dir)?;
        let shown = self.shown.borrow();
        Ok(all
            .into_iter()
            .filter(|l| dir != "backups" || shown.as_ref().is_none_or(|s| s.contains(&l.name)))
            .collect())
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
    let folder = Shown::new(&device);
    let (lib, mut seen) = (library(), Seen::default());
    sim.step();
    back_up(&folder, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    folder.show(Some(&[]));
    assert!(back_up(&folder, &lib, NOON + DAY, true, &mut seen).unwrap().wrote);
    sim.step();
    folder.show(None);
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

/// The order kept in the library stays bounded (the 11 kept and today's),
/// however long the folder is used.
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
    let kept = lib
        .sync_counts()
        .unwrap()
        .into_keys()
        .filter(|k| k.contains("\nseen ") || k.contains("\nseen-fresh "))
        .count();
    assert!(kept <= 12, "{kept} dates' order kept");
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

/// At a first look, a backup dated far ahead counts as a week at most
/// newer than the one before it, like any gap: it costs the oldest weekly
/// backup, and keeps the other three (no clock decides it).
#[test]
fn a_first_look_past_a_date_far_ahead_keeps_the_weekly_backups() {
    let sim = Sim::new(41, Faults::NONE);
    for days in [-30, -23, -16, -9, -6, -5, -4, -3, -2, -1, 0, 400] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let done = back_up(&device, &library(), NOON, true, &mut Seen::default()).unwrap();
    assert_eq!(done.removed, 1, "{done:?}");
    assert_eq!(held_ages(&device, -40..=0, 0), [23, 16, 9, 6, 5, 4, 3, 2, 1, 0]);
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

/// The backups of a month at the usual spacing: the 7 newest and 4 weekly.
const SPACED: [i64; 11] = [-30, -23, -16, -9, -6, -5, -4, -3, -2, -1, 0];

/// A first look by a device whose clock is far behind keeps the weekly
/// backups: their dates are spaced by their names, whatever its clock
/// says (found by review: every date was ahead, so none were spaced).
#[test]
fn a_first_look_with_a_slow_clock_keeps_the_weekly_backups() {
    for at in [NOON - 40 * DAY, NOON - 400 * DAY, 3_600_000] {
        let sim = Sim::new(43, Faults::NONE);
        for days in SPACED {
            sim.put(&name(days), b"kept\n");
        }
        sim.step();
        let device = sim.device();
        // Its own new backup (dated in the past) costs a daily one at most.
        let done = back_up(&device, &library(), at, true, &mut Seen::default()).unwrap();
        assert!(done.removed <= 1, "at {at}: {done:?}");
        for days in [-30, -23, -16, -9] {
            assert!(device.has(&name(days)), "at {at}: {days}");
        }
    }
}

/// A first listing that shows only some backups costs none: when most of
/// a listing is new, all of it is spaced by date again (found by review:
/// the newest three went, and a writer churned with the new device).
#[test]
fn an_incomplete_first_listing_keeps_every_backup() {
    let sim = Sim::new(44, Faults::NONE);
    for days in SPACED {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let folder = Shown::new(&device);
    let (lib, mut seen) = (library(), Seen::default());
    for shown in [Some(&[-2, -1, 0][..]), Some(&[][..]), None, None] {
        folder.show(shown);
        let done = back_up(&folder, &lib, NOON + 3_600_000, true, &mut seen).unwrap();
        sim.step();
        assert_eq!(done.removed, 0, "showing {shown:?}: {done:?}");
    }
}

/// A first listing that shows nothing, so the device writes today's
/// backup first, still keeps the weekly backups once the rest appear
/// (found by review: all four went).
#[test]
fn a_first_listing_of_nothing_keeps_the_weekly_backups() {
    let sim = Sim::new(45, Faults::NONE);
    for days in [-31, -24, -17, -10, -7, -6, -5, -4, -3, -2, -1] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let folder = Shown::new(&device);
    let (lib, mut seen) = (library(), Seen::default());
    folder.show(Some(&[]));
    assert!(back_up(&folder, &lib, NOON, true, &mut seen).unwrap().wrote);
    sim.step();
    folder.show(None);
    back_up(&folder, &lib, NOON + 3_600_000, true, &mut seen).unwrap();
    assert_eq!(held_ages(&device, -40..=0, 0), [31, 24, 17, 10, 6, 5, 4, 3, 2, 1, 0]);
}

/// A device back after months spaces what it finds by date, as at a first
/// look, so it keeps the weekly backups (found by review: three went).
#[test]
fn a_device_back_after_months_keeps_the_weekly_backups() {
    let sim = Sim::new(46, Faults::NONE);
    let (stays, returns) = (sim.device(), sim.device());
    let lib = library();
    let (mut seen_stays, mut seen_returns) = (Seen::default(), Seen::default());
    for day in 0..=110 {
        back_up(&stays, &lib, NOON + day * DAY, true, &mut seen_stays).unwrap();
        sim.step();
        if day <= 20 || day >= 100 {
            let done =
                back_up(&returns, &lib, NOON + day * DAY + 3_600_000, true, &mut seen_returns).unwrap();
            sim.step();
            assert!(day < 100 || done.removed == 0, "day {day}: {done:?}");
        }
    }
    assert_eq!(weeks_held(&stays, 0..=110, 110), BTreeSet::from([1, 2, 3, 4]));
}

/// A device that never saw a date's own backup written early, beside one
/// that wrote it a month early, writes no own backup for that date the
/// other removes as old: a fresh one there stands for the date (found by
/// review: a full export and removal every round).
#[test]
fn a_new_device_writes_no_backup_another_takes_for_old() {
    let sim = Sim::new(47, Faults::NONE);
    let (right, fast) = (sim.device(), sim.device());
    let lib = library();
    let (mut seen_right, mut seen_fast) = (Seen::default(), Seen::default());
    let round = |folder: &SimFolder, at: i64, seen: &mut Seen| {
        let wrote = back_up(folder, &lib, at, true, seen).unwrap().wrote;
        sim.step();
        u32::from(wrote)
    };
    for day in 0..60 {
        round(&right, NOON + day * DAY, &mut seen_right);
        round(&fast, NOON + (day + 30) * DAY, &mut seen_fast);
    }
    let new = sim.device();
    let mut seen_new = Seen::default();
    let mut later = 0;
    for day in 60..130 {
        for hour in 0..4 {
            let at = NOON + day * DAY + hour * 3_600_000;
            let wrote = round(&right, at, &mut seen_right)
                + round(&fast, at + 30 * DAY, &mut seen_fast)
                + round(&new, at + 60_000, &mut seen_new);
            if hour > 0 && day >= 100 {
                later += wrote;
            }
        }
    }
    assert_eq!(later, 0, "backups written after each day's first round");
}

/// A backup removed as old and later written again under the same name
/// counts as new: a device forgets one gone from the listing that it
/// would not have kept (found by a sweep: a clock 3 days fast rewrote a
/// date one 30 days fast had taken early, every round).
#[test]
fn a_backup_written_again_after_it_aged_out_counts_as_new() {
    let sim = Sim::new(48, Faults::NONE);
    let lib = library();
    let skews = [0, 3, 30];
    let folders: Vec<SimFolder> = skews.iter().map(|_| sim.device()).collect();
    let mut seen: Vec<Seen> = skews.iter().map(|_| Seen::default()).collect();
    let mut later = 0;
    for day in 0..120 {
        for hour in 0..3 {
            for (i, skew) in skews.iter().enumerate() {
                let away = (i == 1 && (20..85).contains(&day)) || (i == 2 && day < 60);
                if !away {
                    let at = NOON + (day + skew) * DAY + hour * 4 * 3_600_000;
                    let wrote = back_up(&folders[i], &lib, at, true, &mut seen[i]).unwrap().wrote;
                    sim.step();
                    later += u32::from(wrote && hour > 0 && day >= 86);
                }
            }
        }
    }
    assert!(later <= 2, "{later} backups written after each day's first round");
}

/// One damaged order in the library is ignored, so it can't pin every
/// later backup to the same place (found by review: the history was cut
/// to the 7 newest for good).
#[test]
fn a_damaged_order_never_cuts_the_history() {
    let sim = Sim::new(49, Faults::NONE);
    let device = sim.device();
    let lib = library();
    let mut seen = Seen::default();
    seen.restore(Kept::Order, &(NOON - 400 * DAY).div_euclid(DAY).to_string(), u32::MAX);
    for day in 0..40 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    assert_eq!(weeks_held(&device, 0..=39, 39), BTreeSet::from([1, 2, 3, 4]));
}

/// Only Kata's own fresh names are fresh copies: one with other text after
/// ` fresh` is no backup at all, but someone's own file (found by review:
/// the boundary was untested).
#[test]
fn only_a_fresh_name_is_a_fresh_copy() {
    let sim = Sim::new(50, Faults::NONE);
    let today = name(0);
    let named = |text: &str| today.replace(".jsonl.gz", &format!("{text}.jsonl.gz"));
    let fresh = named(" fresh");
    // The own backup was seen early, so today's fresh one is due.
    sim.put(&today, b"early\n");
    sim.step();
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    back_up(&device, &lib, NOON - 10 * DAY, true, &mut seen).unwrap();
    for text in [" freshly", " fresh-PC"] {
        sim.put(&named(text), b"a copy\n");
    }
    sim.step();
    assert!(
        back_up(&device, &lib, NOON, true, &mut seen).unwrap().wrote,
        "a near name taken for the fresh one"
    );
    sim.step();
    assert!(device.has(&fresh));
    sim.put(&named(" fresh 2"), b"a copy\n");
    sim.step();
    assert!(!back_up(&device, &lib, NOON + 3_600_000, true, &mut seen).unwrap().wrote);
    for text in [" freshly", " fresh-PC"] {
        assert!(device.has(&named(text)), "someone's own file was removed");
    }
}

/// A provider's copy of a fresh backup counts as fresh: alone, it stands
/// for the date's fresh backup, not its own (found by review: the test
/// above passed however the copy was read, the fresh one being there).
#[test]
fn a_fresh_backup_s_copy_counts_as_fresh() {
    let sim = Sim::new(52, Faults::NONE);
    let copy = name(0).replace(".jsonl.gz", " fresh 2.jsonl.gz");
    sim.put(&copy, b"a copy\n");
    sim.step();
    let device = sim.device();
    back_up(&device, &library(), NOON, true, &mut Seen::default()).unwrap();
    sim.step();
    // Read as the date's own, it would have had the own name written.
    assert!(!device.has(&name(0)), "the copy was read as the date's own backup");
    // A copy never stands for the day: the fresh backup is written under
    // its own name too, and the copy ages out with its date.
    assert!(device.has(&name(0).replace(".jsonl.gz", " fresh.jsonl.gz")), "no fresh backup of its own");
}

/// A fresh backup of today stands for the day: a device that never saw
/// the date's own early writes nothing more (one export spared).
#[test]
fn a_fresh_backup_of_today_stands_for_the_day() {
    let sim = Sim::new(51, Faults::NONE);
    let fresh = name(0).replace(".jsonl.gz", " fresh.jsonl.gz");
    sim.put(&fresh, b"today\n");
    sim.step();
    let device = sim.device();
    let done = back_up(&device, &library(), NOON, true, &mut Seen::default()).unwrap();
    assert!(!done.wrote, "{done:?}");
    assert!(!device.has(&name(0)));
}

/// The newest backups missing from one listing leave every other one's
/// age as it was, so no weekly pick changes.
#[test]
fn the_newest_missing_from_a_listing_change_no_weekly_pick() {
    let sim = Sim::new(52, Faults::NONE);
    let device = sim.device();
    let folder = Shown::new(&device);
    let (lib, mut seen) = (library(), Seen::default());
    for day in 0..40 {
        back_up(&folder, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    let held: Vec<i64> = (0..40).filter(|&day| device.has(&name(day))).collect();
    let older: Vec<i64> = held.iter().copied().filter(|&day| day < 37).collect();
    folder.show(Some(&older));
    let done = back_up(&folder, &lib, NOON + 39 * DAY + 3_600_000, true, &mut seen).unwrap();
    assert_eq!(done.removed, 0, "{done:?}");
}

/// Backups a listing hid while they aged out, or that a provider put back
/// after they were removed, count as new when they come back, so a date
/// written again by a device whose clock differs never churns. The cost,
/// measured for one to a dozen at once, in the last week's dailies kept:
/// each of up to four costs one (the newest three days stay), five to
/// eleven leave as few as two (one, for six) on the day they come back,
/// and a dozen or more cost none, being most of the listing (as for a
/// first look). Once they have aged through
/// (five weeks) the folder is as before.
#[test]
fn backups_back_after_aging_out_cost_a_bounded_few() {
    // The last week's dailies kept at least, by how many come back (the
    // first: none put back, one hidden as it aged out).
    const PUT_BACK_DAILIES: [usize; 13] = [6, 6, 5, 4, 3, 2, 1, 2, 2, 2, 2, 2, 7];
    let cases = (1..=12).map(|k| (vec![], k)).chain([(vec![53i64], 0)]);
    for (hidden, put_back) in cases {
        let sim = Sim::new(53, Faults::NONE);
        let device = sim.device();
        let folder = Shown::new(&device);
        let (lib, mut seen) = (library(), Seen::default());
        let mut back = Vec::new();
        for day in 0..110 {
            if day == 60 {
                back = (0..day).rev().filter(|&d| !device.has(&name(d))).take(put_back).collect();
                for &old in &back {
                    sim.put(&name(old), b"put back\n");
                }
                sim.step();
            }
            let others: Vec<i64> = (0..=day).filter(|d| !hidden.contains(d)).collect();
            folder.show((day == 60).then_some(&others[..]));
            for hour in 0..2 {
                back_up(&folder, &lib, NOON + day * DAY + hour * 3_600_000, true, &mut seen).unwrap();
                sim.step();
            }
            let ages = held_ages(&device, 0..=day, day);
            let case = format!("hiding {hidden:?}, putting back {back:?}, day {day}: {ages:?}");
            let dailies = ages.iter().filter(|&&age| age < 7).count();
            assert!(day < 7 || dailies >= PUT_BACK_DAILIES[put_back], "{case}");
            assert!(day < 40 || ages.len() >= 9, "{case}");
            assert!(day < 2 || put_back > 4 || ages.ends_with(&[2, 1, 0]), "{case}");
            if day >= 96 {
                assert!(ages.len() == 11 && ages.ends_with(&[6, 5, 4, 3, 2, 1, 0]), "{case}");
                assert_eq!(weeks_held(&device, 0..=day, day).len(), 4, "{case}");
            }
        }
    }
}

/// A backup remembered while missing from a listing that places the rest
/// afresh keeps its place, so it can rank oldest for a while (found by
/// review). Placing it by date too would misplace backups beside clocks
/// that differ (see the test below on slow clocks). The cost, measured:
/// the oldest backup goes on day 0 rather than day 4, the missing one at 4
/// days old rather than 7, 10 are held on those two days, and the folder
/// is back to 11 reaching 31 days within a week.
#[test]
fn a_backup_missing_while_others_are_placed_afresh_goes_early() {
    let listings: [&[Option<&[i64]>]; 2] = [
        &[Some(&[-2, -1, 0]), Some(&[-31, -24, -17, -10, -6, -5, -4, -3, -2, -1]), None],
        &[Some(&[]), Some(&[-31, -24, -17, -10, -6, -5, -4, -3, -2, -1]), None],
    ];
    for shown in listings {
        let sim = Sim::new(57, Faults::NONE);
        let device = sim.device();
        for day in [-31, -24, -17, -10, -6, -5, -4, -3, -2, -1] {
            sim.put(&name(day), b"spaced\n");
        }
        sim.step();
        let folder = Shown::new(&device);
        let (lib, mut seen) = (library(), Seen::default());
        let (before, mut writes) = (sim.paths(), 0);
        for (round, listing) in shown.iter().enumerate() {
            folder.show(*listing);
            let done =
                back_up(&folder, &lib, NOON + i64::try_from(round).unwrap() * 3_600_000, true, &mut seen)
                    .unwrap();
            sim.step();
            writes += u32::from(done.wrote);
        }
        let gone: Vec<String> = before.difference(&sim.paths()).cloned().collect();
        assert_eq!((gone, writes), (vec![name(-31)], 1), "showing {shown:?}");
        folder.show(None);
        for day in 1..8 {
            back_up(&folder, &lib, NOON + day * DAY, true, &mut seen).unwrap();
            sim.step();
            let ages = held_ages(&device, -40..=day, day);
            assert!(ages.len() >= 10, "showing {shown:?}, day {day}: {ages:?}");
            assert_eq!(device.has(&name(0)), day < 4, "showing {shown:?}, day {day}: {ages:?}");
            if day == 7 {
                assert_eq!(ages, [31, 24, 17, 10, 6, 5, 4, 3, 2, 1, 0], "showing {shown:?}");
            }
        }
    }
}

/// A damaged date in a restored order neither panics nor overflows.
#[test]
fn a_damaged_date_restores_harmlessly() {
    let sim = Sim::new(58, Faults::NONE);
    let device = sim.device();
    let lib = library();
    let mut seen = Seen::default();
    for key in [i64::MIN, i64::MAX] {
        seen.restore(Kept::Order, &key.to_string(), 1000);
        seen.restore(Kept::On, &key.to_string(), 5);
    }
    for day in [-30, -20, -10, -1] {
        sim.put(&name(day), b"old\n");
    }
    sim.step();
    assert_eq!(seen.saved().count(), 0, "a damaged date was kept");
    back_up(&device, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    assert!(device.has(&name(0)) && device.has(&name(-1)));
}

/// An order near the top of the range counts as damaged, so later backups
/// never run out of orders above it and the history goes on.
#[test]
fn an_order_near_the_top_is_ignored() {
    let sim = Sim::new(59, Faults::NONE);
    let device = sim.device();
    let lib = library();
    let mut seen = Seen::default();
    for day in 0..60 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    let damaged = (NOON + 58 * DAY).div_euclid(DAY).to_string();
    let mut restored = Seen::default();
    for (kept, key, value) in seen.saved() {
        let value = if key == damaged && kept == Kept::Order { u32::MAX - 1 } else { value };
        restored.restore(kept, &key, value);
    }
    for day in 60..100 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut restored).unwrap();
        sim.step();
    }
    assert_eq!(held_ages(&device, 0..=99, 99).len(), 11);
    assert_eq!(weeks_held(&device, 0..=99, 99), BTreeSet::from([1, 2, 3, 4]));
}

/// A listing that shows one old backup and two new ones places the new
/// ones after the newest known, so hidden recent ones keep their place
/// (found by review: a weekly backup was placed above them).
#[test]
fn new_backups_beside_one_old_one_keep_the_recent_ones_newer() {
    let sim = Sim::new(54, Faults::NONE);
    let device = sim.device();
    let folder = Shown::new(&device);
    let (lib, mut seen) = (library(), Seen::default());
    for day in 0..60 {
        back_up(&folder, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    sim.put(&name(60), b"another device\n");
    sim.put(&name(61), b"another device\n");
    sim.step();
    folder.show(Some(&[28, 60, 61]));
    back_up(&folder, &lib, NOON + 61 * DAY, true, &mut seen).unwrap();
    sim.step();
    folder.show(None);
    for day in 61..90 {
        back_up(&folder, &lib, NOON + day * DAY + 3_600_000, true, &mut seen).unwrap();
        sim.step();
        assert_eq!(held_ages(&device, 0..=day, day).len(), 11, "day {day}");
    }
}

/// A damaged order beside a saved first-seen day is still ignored: the
/// backup counts as new, never as the oldest (found by review: a backup two
/// days old was removed).
#[test]
fn a_damaged_order_beside_its_day_is_ignored() {
    let sim = Sim::new(55, Faults::NONE);
    let device = sim.device();
    let lib = library();
    let mut seen = Seen::default();
    for day in 0..60 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut seen).unwrap();
        sim.step();
    }
    let damaged = (NOON + 58 * DAY).div_euclid(DAY).to_string();
    let mut restored = Seen::default();
    for (kept, key, value) in seen.saved() {
        let value = if key == damaged && kept == Kept::Order { u32::MAX } else { value };
        restored.restore(kept, &key, value);
    }
    back_up(&device, &lib, NOON + 60 * DAY, true, &mut restored).unwrap();
    sim.step();
    assert!(device.has(&name(58)), "a backup two days old was removed");
    for day in 61..100 {
        back_up(&device, &lib, NOON + day * DAY, true, &mut restored).unwrap();
        sim.step();
    }
    assert_eq!(weeks_held(&device, 0..=99, 99), BTreeSet::from([1, 2, 3, 4]));
}

/// A device back after ten days, its older backups still listed, ages
/// them by the days it missed (a week at most), so it keeps what the
/// device that stayed keeps.
#[test]
fn a_device_back_after_days_keeps_what_the_other_keeps() {
    let sim = Sim::new(56, Faults::NONE);
    let (stays, returns) = (sim.device(), sim.device());
    let lib = library();
    let (mut seen_stays, mut seen_returns) = (Seen::default(), Seen::default());
    for day in 0..80 {
        back_up(&stays, &lib, NOON + day * DAY, true, &mut seen_stays).unwrap();
        sim.step();
        let held = sim.paths();
        if !(40..52).contains(&day) {
            let done =
                back_up(&returns, &lib, NOON + day * DAY + 3_600_000, true, &mut seen_returns).unwrap();
            sim.step();
            assert!(day < 30 || (done.removed == 0 && sim.paths() == held), "day {day}: {done:?}");
        }
    }
}

/// A device back after missing a day, beside two whose clocks are a month
/// out either way, sees several old-dated backups at once and takes none
/// for put back: one backup a device that day, nothing written again
/// (found by review: today's backup of the slow one was removed and
/// written again every round).
#[test]
fn a_day_away_beside_wrong_clocks_writes_nothing_again() {
    let sim = Sim::new(62, Faults::NONE);
    let lib = library();
    let skews = [0i64, -30, 30];
    let folders: Vec<SimFolder> = skews.iter().map(|_| sim.device()).collect();
    let mut seen: Vec<Seen> = skews.iter().map(|_| Seen::default()).collect();
    let mut writes = 0;
    for day in 0..43 {
        for hour in 0..3 {
            for (i, skew) in skews.iter().enumerate() {
                if i == 2 && day == 41 {
                    continue;
                }
                let at =
                    NOON + (day + skew) * DAY + hour * 4 * 3_600_000 + i64::try_from(i).unwrap() * 60_000;
                let done = back_up(&folders[i], &lib, at, true, &mut seen[i]).unwrap();
                sim.step();
                if day == 42 {
                    writes += u32::from(done.wrote);
                }
            }
        }
    }
    assert_eq!(writes, 3, "one backup a device on day 42");
}

/// A device back after three days, beside one whose clock is 10 days slow,
/// removes none of the slow one's recent backups: the folder keeps 11
/// (found by review: 9 held, reaching 10 days, for two weeks).
#[test]
fn days_away_beside_a_slow_clock_keep_every_backup() {
    let sim = Sim::new(63, Faults::NONE);
    let lib = library();
    let (right, slow) = (sim.device(), sim.device());
    let (mut seen_right, mut seen_slow) = (Seen::default(), Seen::default());
    for day in 0..80 {
        back_up(&slow, &lib, NOON + (day - 10) * DAY, true, &mut seen_slow).unwrap();
        sim.step();
        if !(50..53).contains(&day) {
            back_up(&right, &lib, NOON + day * DAY + 3_600_000, true, &mut seen_right).unwrap();
            sim.step();
        }
        if day >= 45 {
            let held = sim.paths().into_iter().filter(|p| p.starts_with("backups/")).count();
            assert!(held >= 11, "day {day}: {held} held");
        }
    }
}

/// Three devices, clocks right, 10 and 30 days slow, the right one away for
/// a few days twice: every day the folder holds a backup written on each of
/// the last three. Placing remembered backups afresh by date beside these
/// clocks left one day short.
#[test]
fn days_away_beside_two_slow_clocks_keep_the_newest_three_days() {
    let sim = Sim::new(7, Faults::NONE);
    let lib = library();
    let skews = [0i64, -10, -30];
    let folders: Vec<SimFolder> = skews.iter().map(|_| sim.device()).collect();
    let mut seen: Vec<Seen> = skews.iter().map(|_| Seen::default()).collect();
    let mut born: BTreeMap<String, i64> = BTreeMap::new();
    for day in 0..130 {
        for hour in 0..3 {
            for (i, skew) in skews.iter().enumerate() {
                let away = i == 0 && ((50..53).contains(&day) || (80..85).contains(&day));
                if !away {
                    let at =
                        NOON + (day + skew) * DAY + hour * 4 * 3_600_000 + i64::try_from(i).unwrap() * 60_000;
                    back_up(&folders[i], &lib, at, true, &mut seen[i]).unwrap();
                }
                sim.step();
                for path in sim.paths() {
                    born.entry(path).or_insert(day);
                }
            }
        }
        let held: BTreeSet<String> = sim.paths().into_iter().filter(|p| p.starts_with("backups/")).collect();
        born.retain(|path, _| held.contains(path));
        let recent: BTreeSet<i64> = born.values().filter(|&&b| b > day - 3).copied().collect();
        assert!(day < 40 || recent.len() == 3, "day {day}: written on {recent:?}");
    }
}

/// A backup that doesn't read whole stands for its day only while it may
/// still be arriving: after 20 rounds a good one is written under a second
/// name, and the damaged one is left to age out with its date. One that
/// comes right meanwhile stands (decision 32).
#[test]
fn a_damaged_backup_never_stands_for_its_day() {
    for repaired in [false, true] {
        let sim = Sim::new(53, Faults::NONE);
        let writer = sim.device();
        back_up(&writer, &library(), NOON, true, &mut Seen::default()).unwrap();
        sim.step();
        let bytes = writer.read(&name(0), u64::MAX).unwrap();
        sim.damage(&name(0), &bytes[..bytes.len() / 2]);
        let device = sim.device();
        let (lib, mut seen) = (library(), Seen::default());
        let again = name(0).replace(".jsonl.gz", " again.jsonl.gz");
        for round in 0..25 {
            if repaired && round == 5 {
                sim.damage(&name(0), &bytes);
            }
            let done = back_up(&device, &lib, NOON + round * 60_000, true, &mut seen).unwrap();
            sim.step();
            if round < 19 {
                assert!(!done.wrote, "repaired {repaired}, round {round}: written before the wait was over");
            }
        }
        assert_eq!(device.has(&again), !repaired, "repaired {repaired}");
        assert!(device.has(&name(0)), "the damaged one was removed");
        if !repaired {
            assert!(restores(&sim, &again) > 0, "the second backup doesn't restore");
        }
    }
}

/// A first listing that shows most backups, then all, costs none: the
/// ones shown late are placed by their dates among those known (found by
/// review: ranked newest, they cost three daily backups; decision 31).
#[test]
fn a_first_listing_of_most_backups_keeps_every_backup() {
    let sim = Sim::new(47, Faults::NONE);
    for days in SPACED {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let folder = Shown::new(&device);
    let (lib, mut seen) = (library(), Seen::default());
    for shown in [Some(&[-5, -4, -3, -2, -1, 0][..]), None, None] {
        folder.show(shown);
        let done = back_up(&folder, &lib, NOON + 3_600_000, true, &mut seen).unwrap();
        sim.step();
        assert_eq!(done.removed, 0, "showing {shown:?}: {done:?}");
    }
    for days in SPACED {
        assert!(device.has(&name(days)), "{days}");
    }
}

/// Two devices that saw the backups appear in different orders, pruning
/// from listings taken before either's removals arrive, keep the same
/// ones: each places those it sees late by their dates, so both settle on
/// one order (found by review: five were left of thirteen; decision 31).
#[test]
fn two_rounds_pruning_from_one_listing_leave_most_backups() {
    let sim = Sim::new(48, Faults::NONE);
    let (mine, theirs) = ([-12, -10, -8, -6, -4, -2, 0], [-11, -9, -7, -5, -3, -1, 0]);
    for days in mine.iter().chain(&theirs[..6]) {
        sim.put(&name(*days), b"kept\n");
    }
    sim.step();
    let (a, b) = (sim.device(), sim.device());
    let (a_folder, b_folder) = (Shown::new(&a), Shown::new(&b));
    let lib = library();
    let (mut a_seen, mut b_seen) = (Seen::default(), Seen::default());
    // Each first sees its own six and today's.
    a_folder.show(Some(&mine));
    b_folder.show(Some(&theirs));
    back_up(&a_folder, &lib, NOON, true, &mut a_seen).unwrap();
    back_up(&b_folder, &lib, NOON, true, &mut b_seen).unwrap();
    sim.step();
    // Then both list all thirteen and prune before the other's removals
    // arrive.
    a_folder.show(None);
    b_folder.show(None);
    back_up(&a_folder, &lib, NOON + 3_600_000, true, &mut a_seen).unwrap();
    back_up(&b_folder, &lib, NOON + 3_600_000, true, &mut b_seen).unwrap();
    for _ in 0..5 {
        sim.step();
    }
    // What either keeps alone: the 7 newest and the oldest a week back.
    let left: Vec<i64> = (-12..=0).filter(|&days| sim.device().has(&name(days))).collect();
    assert_eq!(left, [-12, -6, -5, -4, -3, -2, -1, 0]);
}

/// A backup this device removes and another writes again before this
/// device lists the folder once more counts as new, not as the one it
/// removed, so it isn't removed again every round (found while placing
/// late backups by date: fresh copies went and came back each round).
#[test]
fn a_backup_written_again_before_the_next_listing_counts_as_new() {
    let sim = Sim::new(50, Faults::NONE);
    for days in -20..=0 {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    back_up(&device, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    assert!(!device.has(&name(-8)), "the test needs -8 removed");
    // Written again by another device before this one's next round.
    sim.put(&name(-8), b"kept\n");
    sim.step();
    back_up(&device, &lib, NOON + 3_600_000, true, &mut seen).unwrap();
    sim.step();
    assert!(device.has(&name(-8)), "removed again");
}

/// The time of the first look is kept across a restart, so backups that
/// turn up hours later (from devices whose clocks run slow) are new, not
/// placed by their dates, however soon after a restart they appear.
#[test]
fn the_first_look_ends_across_a_restart() {
    let sim = Sim::new(51, Faults::NONE);
    for days in -6..=0 {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    let device = sim.device();
    let lib = library();
    let mut seen = Seen::default();
    back_up(&device, &lib, NOON, true, &mut seen).unwrap();
    sim.step();
    let mut restarted = Seen::default();
    for (kept, key, value) in seen.saved() {
        restarted.restore(kept, &key, value);
    }
    back_up(&device, &lib, NOON + 7 * 3_600_000, true, &mut restarted).unwrap();
    sim.step();
    for days in [-10, -9] {
        sim.put(&name(days), b"kept\n");
    }
    sim.step();
    back_up(&device, &lib, NOON + 8 * 3_600_000, true, &mut restarted).unwrap();
    sim.step();
    // New, so ranked newest; by their dates, -9 would go.
    for days in [-10, -9] {
        assert!(device.has(&name(days)), "{days}");
    }
}

/// A backup iCloud is still fetching is waited on as long as any file
/// being fetched, not taken for damaged after 20 rounds and written again
/// under a second name.
#[test]
fn a_backup_being_fetched_is_waited_on_longer() {
    let sim = Sim::new(54, Faults::NONE);
    let writer = sim.device();
    back_up(&writer, &library(), NOON, true, &mut Seen::default()).unwrap();
    sim.stick(&name(0));
    sim.downloading(&name(0), true);
    sim.step();
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    let again = name(0).replace(".jsonl.gz", " again.jsonl.gz");
    for round in 0..40 {
        back_up(&device, &lib, NOON + round * 60_000, true, &mut seen).unwrap();
        sim.step();
    }
    assert!(!device.has(&again), "written again while still being fetched");
}

/// A backup that took longer to fetch than an ordinary wait is read once
/// it arrives, not taken for damaged unread because the rounds spent
/// fetching it ran past the ordinary count.
#[test]
fn a_backup_fetched_slowly_is_read_once_it_arrives() {
    let sim = Sim::new(55, Faults::NONE);
    let writer = sim.device();
    back_up(&writer, &library(), NOON, true, &mut Seen::default()).unwrap();
    sim.stick(&name(0));
    sim.downloading(&name(0), true);
    sim.step();
    let device = sim.device();
    let (lib, mut seen) = (library(), Seen::default());
    let again = name(0).replace(".jsonl.gz", " again.jsonl.gz");
    for round in 0..40 {
        if round == 30 {
            sim.downloading(&name(0), false);
            sim.unstick(&name(0));
        }
        back_up(&device, &lib, NOON + round * 60_000, true, &mut seen).unwrap();
        sim.step();
    }
    assert!(!device.has(&again), "a whole backup written again");
}

#[test]
fn backups_are_listed_by_day_and_kind_newest_first() {
    use kata_sync::backup::{BackupKind, list_backups};
    use kata_sync::folder::LocalFolder;
    let dir = tempfile::tempdir().unwrap();
    let backups = dir.path().join("backups");
    std::fs::create_dir_all(&backups).unwrap();
    for (name, len) in [
        ("2026-12-05.jsonl.gz", 10),
        ("2026-12-06 partial.jsonl.gz", 20),
        ("2026-12-07 fresh.jsonl.gz", 30),
        ("2026-12-07.jsonl.gz", 40),
        ("2026-12-08 again.jsonl.gz", 50),
        ("2026-12-08 2.jsonl.gz", 60),
        ("notes.txt", 5),
    ] {
        std::fs::write(backups.join(name), vec![0u8; len]).unwrap();
    }
    let listed = list_backups(&LocalFolder::new(dir.path().to_path_buf())).unwrap();
    let shown: Vec<(String, BackupKind, u64, &str)> =
        listed.iter().map(|b| (b.day.to_string(), b.kind, b.len, b.name.as_str())).collect();
    assert_eq!(
        shown,
        [
            ("2026-12-08".into(), BackupKind::Own, 60, "2026-12-08 2.jsonl.gz"),
            ("2026-12-08".into(), BackupKind::Own, 50, "2026-12-08 again.jsonl.gz"),
            ("2026-12-07".into(), BackupKind::Own, 40, "2026-12-07.jsonl.gz"),
            ("2026-12-07".into(), BackupKind::Fresh, 30, "2026-12-07 fresh.jsonl.gz"),
            ("2026-12-06".into(), BackupKind::Partial, 20, "2026-12-06 partial.jsonl.gz"),
            ("2026-12-05".into(), BackupKind::Own, 10, "2026-12-05.jsonl.gz"),
        ]
    );
}
