// SPDX-License-Identifier: AGPL-3.0-or-later
//! Compaction: many small files become a few archives, and no event is ever
//! lost, whoever compacts, however often, and wherever a compaction stops.

mod sim;

use std::cell::Cell;
use std::io::{self, ErrorKind};

use kata_core::clock::ManualClock;
use kata_core::event::{CardField, Event};
use kata_core::ids::CardId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::folder::{Folder, Listed};
use kata_sync::format::{self, Range};
use kata_sync::transport::{COMPACT_SEGMENTS, MERGE_ARCHIVES};
use kata_sync::{FolderTransport, SyncReport, Transport};
use sim::{Faults, START_MS, Sim, SimFolder};

const T0: i64 = 1_764_800_000_000;
const DAY_MS: i64 = 86_400_000;

struct Device {
    lib: Library,
    sync: FolderTransport<SimFolder>,
}

impl Device {
    fn new(sim: &Sim) -> Self {
        Self {
            lib: Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap(),
            sync: FolderTransport::new(sim.device(), Box::new(sim.clock())),
        }
    }

    fn round(&mut self) -> SyncReport {
        self.sync.sync(&mut self.lib).unwrap()
    }

    fn events(&self) -> Vec<Event> {
        self.lib.events_since(&VersionVector::default()).unwrap()
    }

    fn card(&mut self) -> CardId {
        let deck = self.lib.create_deck("Deck", None).unwrap();
        let card = NewCard {
            kind: CardKind::Basic,
            front: "Question".into(),
            back: "Answer".into(),
            extra: String::new(),
            tags: vec![],
        };
        self.lib.add_card(deck, card).unwrap()
    }

    /// Publish `n` segments of one edit each. A round compacts what its
    /// survey saw, before it publishes, so up to `COMPACT_SEGMENTS + 1`
    /// stand uncompacted after.
    fn segments(&mut self, sim: &Sim, n: usize) {
        let card = self.card();
        for i in 0..n {
            self.lib.edit_card(card, vec![CardField::Back(format!("Edit {i}"))]).unwrap();
            self.round();
            sim.step();
        }
    }
}

fn count(sim: &Sim, prefix: &str, suffix: &str) -> usize {
    sim.paths().iter().filter(|p| p.starts_with(prefix) && p.ends_with(suffix)).count()
}

fn segments(sim: &Sim) -> usize {
    count(sim, "log/", ".jsonl")
}

fn covers(sim: &Sim) -> usize {
    count(sim, "archive/", ".cover.json")
}

/// Sync until a round changes nothing on any device and none is asking:
/// a request still standing may yet be answered by a device that waits
/// its turn.
fn settle(sim: &Sim, devices: &mut [&mut Device]) {
    for _ in 0..300 {
        let quiet = sim.quiet();
        let mut busy = false;
        for d in devices.iter_mut() {
            let r = d.round();
            busy |= r.applied > 0 || r.published > 0 || r.waiting > 0 || r.compacted > 0 || r.asking > 0;
        }
        if !busy && quiet {
            return;
        }
        sim.step();
    }
    panic!("never settled");
}

/// A day on, a round each: the files the devices' standing pairs replace
/// go.
fn a_day_later(sim: &Sim, devices: &mut [&mut Device]) {
    sim.clock().advance(DAY_MS);
    for d in devices.iter_mut() {
        d.round();
    }
    sim.step();
}

/// Whether a new device, syncing alone, gets every event `from` holds from
/// the folder.
fn folder_holds_all(sim: &Sim, from: &Device) {
    let mut fresh = Device::new(sim);
    settle(sim, &mut [&mut fresh]);
    holds_all(&fresh, from);
}

/// Every event `from` holds, `to` holds too.
fn holds_all(to: &Device, from: &Device) {
    let held: std::collections::HashSet<_> = to.events().into_iter().map(|e| e.id).collect();
    let missing = from.events().into_iter().filter(|e| !held.contains(&e.id)).count();
    assert_eq!(missing, 0, "{missing} events missing");
}

#[test]
fn many_segments_become_one_archive() {
    let sim = Sim::new(1, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, COMPACT_SEGMENTS + 1);
    assert_eq!((segments(&sim), covers(&sim)), (COMPACT_SEGMENTS + 1, 0));
    let report = a.round();
    sim.step();
    // The pair stands a day before the segments go.
    assert_eq!(report.compacted, 0);
    assert_eq!((segments(&sim), covers(&sim)), (COMPACT_SEGMENTS + 1, 1));
    sim.clock().advance(DAY_MS);
    let report = a.round();
    sim.step();
    assert_eq!(report.compacted as usize, COMPACT_SEGMENTS + 1);
    assert_eq!((segments(&sim), covers(&sim)), (0, 1));
    let mut b = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut b]);
    holds_all(&b, &a);
}

#[test]
fn a_device_behind_catches_up_from_an_archive() {
    let sim = Sim::new(2, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    b.round();
    a.segments(&sim, COMPACT_SEGMENTS + 1);
    a.round();
    sim.step();
    a_day_later(&sim, &mut [&mut a]);
    assert_eq!(segments(&sim), 0);
    settle(&sim, &mut [&mut a, &mut b]);
    holds_all(&b, &a);
    assert_eq!(a.lib.snapshot().unwrap(), b.lib.snapshot().unwrap());
}

/// Put `parts` small archives holding all of `a`'s events in the folder,
/// in place of its segments.
fn as_archives(sim: &Sim, a: &Device, parts: u64) {
    let events = a.events();
    let writer = events[0].id.device;
    let n = events.len() as u64;
    let size = n.div_ceil(parts);
    for start in (0..n).step_by(usize::try_from(size).unwrap()) {
        let range = Range { writer, first: start + 1, last: (start + size).min(n) };
        let part: Vec<Event> =
            events[usize::try_from(start).unwrap()..usize::try_from(range.last).unwrap()].to_vec();
        let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], &part);
        sim.put(&format::archive_path(cover.id), &archive);
        sim.put(&format::cover_path(cover.id), &format::encode_cover(&cover));
    }
    for path in sim.paths().into_iter().filter(|p| p.starts_with("log/")) {
        a.sync.folder().remove(&path).unwrap();
    }
    sim.step();
}

#[test]
fn archives_merge_when_many() {
    let sim = Sim::new(3, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, 40);
    as_archives(&sim, &a, MERGE_ARCHIVES as u64 + 2);
    assert_eq!(segments(&sim), 0);
    assert!(covers(&sim) > MERGE_ARCHIVES);
    let mut b = Device::new(&sim);
    settle(&sim, &mut [&mut b]);
    a_day_later(&sim, &mut [&mut b]);
    assert_eq!((segments(&sim), covers(&sim)), (0, 1));
    let mut c = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut b, &mut c]);
    holds_all(&c, &a);
}

/// A folder that stops changing after `left` more writes and removals, as
/// when the app is closed in the middle of a round.
struct Stopping {
    inner: SimFolder,
    left: Cell<usize>,
}

impl Stopping {
    fn spend(&self) -> io::Result<()> {
        match self.left.get() {
            0 => Err(io::Error::new(ErrorKind::Interrupted, "stopped")),
            n => {
                self.left.set(n - 1);
                Ok(())
            }
        }
    }
}

impl Folder for Stopping {
    fn round_begins(&self) {
        self.inner.round_begins();
    }
    fn round_ends(&self) {
        self.inner.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.inner.list(dir)
    }
    fn request(&self, path: &str) -> io::Result<()> {
        self.inner.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.inner.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.spend()?;
        self.inner.create(path, bytes)
    }
    fn remove(&self, path: &str) -> io::Result<()> {
        self.spend()?;
        self.inner.remove(path)
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.spend()?;
        self.inner.remove_dir(dir)
    }

    fn place(&self) -> String {
        self.inner.place()
    }
}

/// Run one round on `d` that stops after `left` changes to the folder.
fn stopped_round(sim: &Sim, d: &mut Device, left: usize) {
    let folder = Stopping { inner: d.sync.folder().clone(), left: Cell::new(left) };
    let mut sync = FolderTransport::new(folder, Box::new(sim.clock()));
    let _ = sync.sync(&mut d.lib);
}

/// The changes a compaction of the folder makes, and some places to stop
/// among them: at each of the first few, in the middle, and near the end.
fn stops(changes: usize) -> Vec<usize> {
    let mut at = vec![0, 1, 2, 3, changes / 2, changes - 1, changes];
    at.dedup();
    at
}

#[test]
fn a_compaction_interrupted_at_any_step_loses_nothing() {
    // An archive, its cover, and a removal for each segment.
    for left in stops(COMPACT_SEGMENTS + 3) {
        let sim = Sim::new(4, Faults::NONE);
        let mut a = Device::new(&sim);
        a.segments(&sim, COMPACT_SEGMENTS + 1);
        stopped_round(&sim, &mut a, left);
        sim.step();
        folder_holds_all(&sim, &a);
        let mut b = Device::new(&sim);
        settle(&sim, &mut [&mut a, &mut b]);
        holds_all(&b, &a);
        a_day_later(&sim, &mut [&mut a, &mut b]);
        assert!(segments(&sim) <= COMPACT_SEGMENTS, "stopped after {left}: {} segments", segments(&sim));
        folder_holds_all(&sim, &a);
    }
}

#[test]
fn two_devices_compacting_at_once_lose_nothing() {
    let changes = COMPACT_SEGMENTS + 3;
    for first in stops(changes) {
        for second in stops(changes) {
            let sim = Sim::new(5, Faults::NONE);
            let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
            // Both come to hold every event of 257 segments without either
            // compacting yet.
            a.segments(&sim, COMPACT_SEGMENTS);
            b.card();
            b.round();
            sim.step();
            stopped_round(&sim, &mut a, 0);
            assert_eq!(a.events().len(), b.events().len());
            assert_eq!((segments(&sim), covers(&sim)), (COMPACT_SEGMENTS + 1, 0));
            // Each compacts part way, then both finish in the same step,
            // seeing each other's changes only later.
            stopped_round(&sim, &mut a, first);
            stopped_round(&sim, &mut b, second);
            sim.step();
            folder_holds_all(&sim, &a);
            folder_holds_all(&sim, &b);
            a.round();
            b.round();
            let mut c = Device::new(&sim);
            settle(&sim, &mut [&mut a, &mut b, &mut c]);
            holds_all(&c, &a);
            holds_all(&c, &b);
        }
    }
}

#[test]
fn rough_folders_compacting_lose_nothing() {
    for seed in 0..10 {
        let sim = Sim::new(100 + seed, Faults::ROUGH);
        let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
        let card = a.card();
        for i in 0..COMPACT_SEGMENTS + 40 {
            let d = if i % 3 == 0 { &mut b } else { &mut a };
            if d.lib.card(card).unwrap().is_some() {
                d.lib.edit_card(card, vec![CardField::Back(format!("Edit {i}"))]).unwrap();
            }
            a.round();
            b.round();
            sim.step();
        }
        sim.calm();
        let mut c = Device::new(&sim);
        settle(&sim, &mut [&mut a, &mut b, &mut c]);
        holds_all(&c, &a);
        holds_all(&c, &b);
        a_day_later(&sim, &mut [&mut a, &mut b, &mut c]);
        assert!(segments(&sim) <= COMPACT_SEGMENTS, "seed {seed}: {} segments", segments(&sim));
        folder_holds_all(&sim, &a);
    }
}

/// Requests far older than their asker would wait are removed as the folder
/// is compacted, once this device has watched them a day (a clock may be
/// wrong): their asker has gone (a new id at every open). Recent ones stay.
#[test]
fn compaction_removes_requests_long_gone() {
    let sim = Sim::new(6, Faults::NONE);
    let mut a = Device::new(&sim);
    let writer = a.lib.device();
    let gone = format!("wanted/{}/{writer}-1-1-0-{}.json", uuid::Uuid::new_v4(), START_MS - 60 * DAY_MS);
    let recent = format!("wanted/{}/{writer}-1-1-0-{}.json", uuid::Uuid::new_v4(), START_MS - DAY_MS);
    sim.put(&gone, b"{}");
    sim.put(&recent, b"{}");
    a.segments(&sim, COMPACT_SEGMENTS + 1);
    a.round();
    sim.step();
    assert!(sim.paths().contains(&gone), "removed before this device watched it a day");
    every_half_hour(&sim, &mut a, 50);
    assert!(!sim.paths().contains(&gone), "a request long gone stays");
    assert!(sim.paths().contains(&recent), "a recent request was removed");
}

/// The writer's events as one range, and the id a compaction of them all
/// gets.
fn whole(a: &Device) -> (Range, uuid::Uuid) {
    let events = a.events();
    let range = Range { writer: events[0].id.device, first: 1, last: events.len() as u64 };
    (range, format::compaction_id(&[range]))
}

/// An archive under the compaction's name that won't read back (another
/// device's, damaged) stops the compaction before it removes anything.
#[test]
fn an_archive_that_won_t_read_back_removes_nothing() {
    let sim = Sim::new(7, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, COMPACT_SEGMENTS + 1);
    let (_, id) = whole(&a);
    sim.put(&format::archive_path(id), b"damaged");
    sim.put(&format::cover_path(id), b"damaged");
    sim.step();
    a.round();
    sim.step();
    assert_eq!(segments(&sim), COMPACT_SEGMENTS + 1);
    folder_holds_all(&sim, &a);
    // The next round compacts under a second name, leaving the damaged
    // pair as it is.
    a.round();
    sim.step();
    a_day_later(&sim, &mut [&mut a]);
    assert_eq!(segments(&sim), 0);
    assert!(sim.paths().contains(&format::archive_path(id)));
    folder_holds_all(&sim, &a);
}

/// A pair under the compaction's name that isn't what this device would
/// write removes nothing, however well it reads: one whose cover names
/// another archive, or one holding an event no library can take (a clock
/// from another writer). A new device can't use either (found by review:
/// both were read back as standing, and the files they replace removed).
#[test]
fn a_pair_that_isn_t_this_compaction_removes_nothing() {
    for case in ["another archive's cover", "an event no library takes"] {
        let sim = Sim::new(8, Faults::NONE);
        let mut a = Device::new(&sim);
        a.segments(&sim, COMPACT_SEGMENTS + 1);
        let (range, id) = whole(&a);
        let mut events = a.events();
        let (archive, cover) = if case == "another archive's cover" {
            format::encode_archive(uuid::Uuid::from_u128(8), vec![range], &events)
        } else {
            events[0].hlc.device = kata_core::ids::DeviceId::random();
            format::encode_archive(id, vec![range], &events)
        };
        sim.put(&format::archive_path(id), &archive);
        sim.put(&format::cover_path(id), &format::encode_cover(&cover));
        sim.step();
        a.round();
        sim.step();
        assert_eq!(segments(&sim), COMPACT_SEGMENTS + 1, "{case}: sources removed");
        folder_holds_all(&sim, &a);
    }
}

/// Merging archives into one already in the folder under the same name
/// keeps that one.
#[test]
fn merging_into_an_archive_already_there_keeps_it() {
    let sim = Sim::new(8, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, 40);
    as_archives(&sim, &a, MERGE_ARCHIVES as u64 + 2);
    let (range, id) = whole(&a);
    let (archive, cover) = format::encode_archive(id, vec![range], &a.events());
    sim.put(&format::archive_path(id), &archive);
    sim.put(&format::cover_path(id), &format::encode_cover(&cover));
    sim.step();
    a.round();
    sim.step();
    a_day_later(&sim, &mut [&mut a]);
    assert_eq!(covers(&sim), 1);
    folder_holds_all(&sim, &a);
}

/// Answers to requests still standing aren't merged, so they aren't
/// written again and merged again for as long as their askers are gone
/// (found by review: hundreds of archives written and removed every 100
/// rounds).
#[test]
fn answers_to_standing_requests_are_not_merged() {
    let sim = Sim::new(9, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, 20);
    let me = a.lib.device();
    for i in 1..=12u64 {
        sim.put(&format!("wanted/{}/{me}-{i}-{i}-0-{START_MS}.json", uuid::Uuid::new_v4()), b"{}");
    }
    sim.step();
    for _ in 0..20 {
        a.round();
        sim.step();
    }
    let before = sim.paths();
    for _ in 0..50 {
        a.round();
        sim.step();
    }
    assert_eq!(sim.paths(), before, "the folder churned");
}

/// Another device's compaction of the same events, not yet downloaded here,
/// is asked for and used once it arrives; one that never downloads is given
/// up for an archive under a second name, so this device still compacts
/// (found by review: it tried every round for good).
#[test]
fn a_compaction_not_downloaded_is_asked_for_or_written_again() {
    for never in [false, true] {
        compaction_not_downloaded(never);
    }
}

/// Another device's compaction of the same events, found cut short, is
/// waited on and used once whole, not written again.
#[test]
fn a_compaction_found_cut_short_is_waited_on() {
    let sim = Sim::new(14, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, COMPACT_SEGMENTS + 1);
    let (range, id) = whole(&a);
    let (archive, cover) = format::encode_archive(id, vec![range], &a.events());
    sim.put(&format::archive_path(id), &archive[..archive.len() / 2]);
    sim.put(&format::cover_path(id), &format::encode_cover(&cover));
    sim.step();
    a.round();
    // Waited on: nothing under the second name, nothing removed (found by
    // review: a second pair written too early could be tidied away later,
    // and the checks at the end still pass).
    sim.step();
    assert!(!sim.paths().contains(&format::cover_path(format::second_id(id))), "not waited on");
    assert_eq!(segments(&sim), COMPACT_SEGMENTS + 1);
    sim.put(&format::archive_path(id), &archive);
    for _ in 0..5 {
        sim.step();
        a.round();
    }
    a_day_later(&sim, &mut [&mut a]);
    assert_eq!((segments(&sim), covers(&sim)), (0, 1), "{:?}", sim.paths());
    folder_holds_all(&sim, &a);
}

fn compaction_not_downloaded(never: bool) {
    let sim = Sim::new(10, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    // Both come to hold every event of 257 segments without compacting.
    a.segments(&sim, COMPACT_SEGMENTS);
    b.card();
    b.round();
    sim.step();
    stopped_round(&sim, &mut a, 0);
    assert_eq!((segments(&sim), covers(&sim)), (COMPACT_SEGMENTS + 1, 0));
    // Write the archive and its cover, and stop before removing anything;
    // the archive never downloads elsewhere.
    stopped_round(&sim, &mut a, 2);
    let archive =
        sim.paths().into_iter().find(|p| p.starts_with("archive/") && !p.ends_with(".cover.json")).unwrap();
    sim.stick(&archive);
    sim.step();
    if !never {
        sim.unstick(&archive);
    }
    for _ in 0..60 {
        b.round();
        sim.step();
    }
    a_day_later(&sim, &mut [&mut b]);
    assert_eq!(segments(&sim), 0);
    // Asked for, the first archive is used rather than another written.
    assert_eq!(covers(&sim), if never { 2 } else { 1 });
    folder_holds_all(&sim, &a);
}

/// A request whose asker has long gone is removed whether or not the folder
/// needs compacting (found by review: only after a compaction), once
/// watched a day.
#[test]
fn requests_long_gone_are_removed_from_a_quiet_folder() {
    let sim = Sim::new(11, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, 2);
    let me = a.lib.device();
    let gone = format!("wanted/{}/{me}-1-1-0-{}.json", uuid::Uuid::new_v4(), START_MS - 60 * 86_400_000);
    sim.put(&gone, b"{}");
    sim.step();
    every_half_hour(&sim, &mut a, 50);
    assert!(!sim.paths().contains(&gone));
}

/// An archive left without its cover (a removal or a write that stopped
/// between the two) is removed once it has stood so a day (found by
/// review: kept for good).
#[test]
fn an_archive_left_without_its_cover_is_removed_after_a_day() {
    let sim = Sim::new(12, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, 2);
    let orphan = format::archive_path(uuid::Uuid::new_v4());
    sim.put(&orphan, b"left behind");
    every_half_hour(&sim, &mut a, 2);
    assert!(sim.paths().contains(&orphan), "removed within the hour");
    every_half_hour(&sim, &mut a, 50);
    assert!(!sim.paths().contains(&orphan));
}

/// Run a round on `d` every half hour, `n` times.
fn every_half_hour(sim: &Sim, d: &mut Device, n: usize) {
    for _ in 0..n {
        d.round();
        for _ in 0..30 {
            sim.step();
        }
    }
}

/// A cover left without its archive is kept: it claims nothing, and its
/// archive, the big half, may only be listed late (found by review:
/// removing it broke a pair whose archive was slow to download).
#[test]
fn a_cover_left_without_its_archive_is_kept() {
    let sim = Sim::new(13, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, 2);
    let lone = format::cover_path(uuid::Uuid::new_v4());
    sim.put(&lone, b"left behind");
    sim.step();
    every_half_hour(&sim, &mut a, 100);
    assert!(sim.paths().contains(&lone));
}

/// Make `n` edits without syncing, and return every event.
fn unsynced(d: &mut Device, n: usize) -> Vec<Event> {
    let card = d.card();
    for i in 0..n {
        d.lib.edit_card(card, vec![CardField::Back(format!("Edit {i}"))]).unwrap();
    }
    d.events()
}

/// Put archive `id` holding `events` as `ranges`, with its cover.
fn put_archive(sim: &Sim, id: uuid::Uuid, ranges: Vec<Range>, events: &[Event]) {
    let (archive, cover) = format::encode_archive(id, ranges, events);
    sim.put(&format::archive_path(id), &archive);
    sim.put(&format::cover_path(id), &format::encode_cover(&cover));
}

/// A device that slept past a day, syncing on waking before its provider
/// has caught up, never removes an archive whose cover is on its way
/// (found by review: every event lost until the writer ran again).
#[test]
fn a_device_waking_keeps_an_archive_whose_cover_is_on_its_way() {
    let sim = Sim::new(22, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let events = unsynced(&mut a, 20);
    let range = Range { writer: events[0].id.device, first: 1, last: events.len() as u64 };
    let id = uuid::Uuid::new_v4();
    let (archive, cover) = format::encode_archive(id, vec![range], &events);
    sim.put(&format::archive_path(id), &archive);
    sim.step();
    b.round();
    // B sleeps a day; A's cover is on its way when B wakes.
    sim.clock().advance(DAY_MS + 60_000);
    sim.put(&format::cover_path(id), &format::encode_cover(&cover));
    for _ in 0..30 {
        b.round();
        sim.step();
    }
    holds_all(&b, &a);
}

/// Two devices merging at once, one using the second name because the
/// first never downloaded for it, never remove each other's archive
/// (found by review: every copy of the events removed), and the folder
/// later keeps only the first.
#[test]
fn devices_merging_under_both_names_lose_nothing() {
    let sim = Sim::new(21, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let events = unsynced(&mut a, 20);
    let writer = events[0].id.device;
    let range = Range { writer, first: 1, last: events.len() as u64 };
    let x = format::compaction_id(&[range]);
    let y = format::second_id(x);
    sim.stick(&format::archive_path(x));
    put_archive(&sim, x, vec![range], &events);
    put_archive(&sim, y, vec![range], &events);
    // Enough that both merge, the second-named twin left out.
    for (i, event) in (1..).zip(&events[..MERGE_ARCHIVES]) {
        let one = Range { writer, first: i, last: i };
        put_archive(&sim, uuid::Uuid::new_v4(), vec![one], std::slice::from_ref(event));
    }
    sim.step();
    for _ in 0..30 {
        b.round();
        sim.step();
    }
    holds_all(&b, &a);
    // Both compact within one step.
    a.round();
    b.round();
    sim.step();
    sim.unstick(&format::archive_path(x));
    folder_holds_all(&sim, &a);
    settle(&sim, &mut [&mut a, &mut b]);
    let paths = sim.paths();
    assert!(paths.contains(&format::cover_path(x)) && !paths.contains(&format::cover_path(y)), "{paths:?}");
    folder_holds_all(&sim, &a);
}

/// Twins and a merge onto the same name read the first-named archive once a
/// round, so it is waited on its full patience (found by review: read twice
/// a round, so given up on after about 10).
#[test]
fn twins_wait_their_full_patience() {
    let first_merge = merge_under_both_names();
    assert!(first_merge >= 19, "gave up on the first name after {first_merge} rounds");
}

/// Two devices merge at once, one under the compaction's first name and one,
/// which never downloads that archive, under its second (found by review:
/// 22 events lost before twins were kept).
#[test]
fn devices_merging_under_both_names_at_once_lose_nothing() {
    merge_under_both_names();
}

/// A reads archive X whole; B never downloads it, so it merges under X's
/// second name, Y. Both merge before either sees the other's removals.
/// Return the round in which B first merged, and check no event left the
/// folder.
fn merge_under_both_names() -> usize {
    let sim = Sim::new(92, Faults::NONE);
    let mut a = Device::new(&sim);
    let events = unsynced(&mut a, 20);
    let writer = events[0].id.device;
    let range = Range { writer, first: 1, last: events.len() as u64 };
    let x = format::compaction_id(&[range]);
    put_archive(&sim, x, vec![range], &events);
    put_archive(&sim, format::second_id(x), vec![range], &events);
    for (i, event) in (1..).zip(&events) {
        let one = Range { writer, first: i, last: i };
        put_archive(&sim, uuid::Uuid::new_v4(), vec![one], std::slice::from_ref(event));
    }
    sim.step();
    sim.stick(&format::archive_path(x));
    let mut b = Device::new(&sim);
    // B alone, its changes not yet delivered anywhere.
    let mut first_merge = None;
    for round in 1..=40 {
        // A day a round, so a merge's files go in the round after it.
        sim.clock().advance(DAY_MS);
        if b.round().compacted > 0 && first_merge.is_none() {
            first_merge = Some(round);
        }
    }
    holds_all(&b, &a);
    a.round();
    sim.clock().advance(DAY_MS);
    a.round();
    sim.step();
    sim.unstick(&format::archive_path(x));
    folder_holds_all(&sim, &a);
    first_merge.expect("b never merged")
}

/// A second-named twin is dropped where its first reads back whole, even
/// when another pair, sorting first, has a first that never downloads here
/// (found by review: only the first pair was ever looked at).
#[test]
fn a_twin_is_dropped_past_a_first_that_never_downloads() {
    let sim = Sim::new(90, Faults::NONE);
    let mut a = Device::new(&sim);
    let events = unsynced(&mut a, 20);
    let writer = events[0].id.device;
    let halves =
        [Range { writer, first: 1, last: 10 }, Range { writer, first: 11, last: events.len() as u64 }];
    let mut pairs: Vec<_> = halves
        .iter()
        .zip([&events[..10], &events[10..]])
        .map(|(&r, e)| (format::compaction_id(&[r]), r, e))
        .collect();
    pairs.sort_by_key(|(x, _, _)| format::archive_path(*x));
    sim.stick(&format::archive_path(pairs[0].0));
    for &(x, r, e) in &pairs {
        put_archive(&sim, x, vec![r], e);
        put_archive(&sim, format::second_id(x), vec![r], e);
    }
    for _ in 0..40 {
        sim.step();
        a.round();
    }
    assert!(!sim.paths().contains(&format::cover_path(format::second_id(pairs[1].0))), "never dropped");
}

/// Another device's compaction whose cover is found cut short is waited on,
/// as its archive would be, not passed over at once (found by review).
#[test]
fn a_compaction_cover_found_cut_short_is_waited_on() {
    let sim = Sim::new(15, Faults::NONE);
    let mut a = Device::new(&sim);
    a.segments(&sim, COMPACT_SEGMENTS + 1);
    let (range, id) = whole(&a);
    let (archive, cover) = format::encode_archive(id, vec![range], &a.events());
    let cover = format::encode_cover(&cover);
    sim.put(&format::archive_path(id), &archive);
    sim.put(&format::cover_path(id), &cover[..cover.len() / 2]);
    sim.step();
    a.round();
    // Waited on: nothing under the second name, nothing removed (found by
    // review: a second pair written too early could be tidied away later,
    // and the checks at the end still pass).
    sim.step();
    assert!(!sim.paths().contains(&format::cover_path(format::second_id(id))), "not waited on");
    assert_eq!(segments(&sim), COMPACT_SEGMENTS + 1);
    sim.put(&format::cover_path(id), &cover);
    for _ in 0..5 {
        sim.step();
        a.round();
    }
    a_day_later(&sim, &mut [&mut a]);
    assert!(!sim.paths().contains(&format::cover_path(format::second_id(id))), "written again");
    assert_eq!((segments(&sim), covers(&sim)), (0, 1), "{:?}", sim.paths());
}

/// The second-named twin of an archive stays while the first-named one
/// can't be read back whole, so the folder alone still holds the events
/// (found by review: no test failed with the read-back switched off).
#[test]
fn a_twin_is_kept_while_the_first_name_is_damaged() {
    let sim = Sim::new(31, Faults::NONE);
    let (mut a, mut c) = (Device::new(&sim), Device::new(&sim));
    let events = unsynced(&mut a, 20);
    let range = Range { writer: events[0].id.device, first: 1, last: events.len() as u64 };
    let first = format::compaction_id(&[range]);
    put_archive(&sim, first, vec![range], &events);
    put_archive(&sim, format::second_id(first), vec![range], &events);
    sim.step();
    // The first-named archive damaged at its own length.
    let (mut bad, _) = format::encode_archive(first, vec![range], &events);
    let last = bad.len() - 1;
    bad[last] = b'#';
    sim.damage(&format::archive_path(first), &bad);
    for _ in 0..10 {
        c.round();
        sim.step();
    }
    holds_all(&c, &a);
    // Neither syncs again: the folder alone must serve the events.
    folder_holds_all(&sim, &a);
}

/// Two devices compacting at once from different views, one not yet
/// holding the newest segments, lose nothing wherever each stops.
#[test]
fn devices_compacting_at_once_from_different_views_lose_nothing() {
    let late = 20;
    for first in stops(COMPACT_SEGMENTS + 3) {
        for second in stops(COMPACT_SEGMENTS - late + 2) {
            let sim = Sim::new(8, Faults::NONE);
            let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
            b.card();
            b.round();
            sim.step();
            a.segments(&sim, COMPACT_SEGMENTS - late);
            b.round();
            sim.step();
            // A publishes its newest segments without the folder moving on,
            // and they never download to b.
            let before = sim.paths();
            let card = a.card();
            for i in 0..late {
                a.lib.edit_card(card, vec![CardField::Back(format!("Late {i}"))]).unwrap();
                a.round();
            }
            let newest: Vec<String> =
                sim.paths().into_iter().filter(|p| p.starts_with("log/") && !before.contains(p)).collect();
            for path in &newest {
                sim.stick(path);
            }
            sim.step();
            assert_eq!(segments(&sim), COMPACT_SEGMENTS + 1);
            stopped_round(&sim, &mut a, first);
            stopped_round(&sim, &mut b, second);
            assert!(b.events().len() < a.events().len(), "b saw everything");
            if first == COMPACT_SEGMENTS + 3 && second == COMPACT_SEGMENTS - late + 2 {
                assert_eq!(covers(&sim), 2, "two different compactions");
            }
            sim.step();
            for path in &newest {
                sim.unstick(path);
            }
            folder_holds_all(&sim, &a);
            let mut c = Device::new(&sim);
            settle(&sim, &mut [&mut a, &mut b, &mut c]);
            holds_all(&c, &a);
            holds_all(&b, &a);
        }
    }
}

/// The files a compaction replaces stay until its pair has stood a day,
/// read back whole every round, so a provider that loses or damages the
/// pair soon after costs nothing (decision 35). The day is kept across a
/// restart, and a pair damaged before it ends removes nothing.
#[test]
fn compacted_files_go_only_once_the_pair_has_stood_a_day() {
    for damaged in [false, true] {
        let sim = Sim::new(61, Faults::NONE);
        let mut a = Device::new(&sim);
        a.segments(&sim, COMPACT_SEGMENTS + 1);
        let (_, id) = whole(&a);
        a.round();
        sim.step();
        assert!(sim.paths().contains(&format::archive_path(id)), "no pair written");
        let before = segments(&sim);
        assert!(before > COMPACT_SEGMENTS, "removed in the round it was written");
        sim.clock().advance(DAY_MS - 10 * 60_000);
        a.round();
        sim.step();
        assert_eq!(segments(&sim), before, "damaged {damaged}: removed before a day");
        if damaged {
            // As long as the pair's cover says, so only reading it whole
            // shows it.
            let path = format::archive_path(id);
            let len = sim.device().read(&path, u64::MAX).unwrap().len();
            sim.damage(&path, &vec![b'x'; len]);
        }
        // A new session keeps the day.
        a.sync = FolderTransport::new(sim.device(), Box::new(sim.clock()));
        sim.clock().advance(20 * 60_000);
        a.round();
        sim.step();
        if damaged {
            assert!(segments(&sim) > COMPACT_SEGMENTS, "a damaged pair's files were removed");
        } else {
            assert!(segments(&sim) < 3, "kept after a day: {}", segments(&sim));
        }
        folder_holds_all(&sim, &a);
    }
}
