// SPDX-License-Identifier: AGPL-3.0-or-later
//! Devices keeping in step through a shared folder that misbehaves.

mod sim;

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;

use kata_core::clock::{ManualClock, WallClock};
use kata_core::event::{CardField, Event};
use kata_core::ids::{DeviceId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::folder::Folder;
use kata_sync::format::{self, Range};
use kata_sync::transport::{DOWNLOAD_PATIENCE, DOWNLOADING_PATIENCE};
use kata_sync::{FolderTransport, SyncError, SyncReport, Transport};
use sim::{Faults, START_MS, Sim, SimFolder, conflict_name};

const T0: i64 = 1_764_800_000_000;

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

    /// Quit and start again: a new transport, remembering nothing.
    fn restart(&mut self, sim: &Sim) {
        self.sync = FolderTransport::new(sim.device(), Box::new(sim.clock()));
    }

    fn count(&self) -> usize {
        self.lib.events_since(&VersionVector::default()).unwrap().len()
    }

    fn add(&mut self, n: usize) -> Vec<kata_core::ids::CardId> {
        let deck = self.lib.create_deck("Deck", None).unwrap();
        let cards = (0..n)
            .map(|i| NewCard {
                kind: CardKind::Basic,
                front: format!("Question {i}"),
                back: "Answer".into(),
                extra: String::new(),
                tags: vec![],
            })
            .collect();
        self.lib.add_cards(deck, cards).unwrap()
    }
}

/// Whether a round did anything or waits on anything. Skipped files don't
/// count: junk stays junk, and is skipped every round.
fn busy(r: &SyncReport) -> bool {
    r.applied > 0 || r.published > 0 || r.waiting > 0
}

/// Sync every device and move time on until a whole round changes nothing
/// and asks for nothing: a request still standing may yet be answered by a
/// device that waits its turn (found by review).
fn settle(sim: &Sim, devices: &mut [&mut Device]) {
    settle_until(sim, devices, true);
}

/// As [`settle`], for a test that leaves a request no device can answer.
fn settle_leaving_requests(sim: &Sim, devices: &mut [&mut Device]) {
    settle_until(sim, devices, false);
}

fn settle_until(sim: &Sim, devices: &mut [&mut Device], answered: bool) {
    for _ in 0..200 {
        // Quiet before the round: everything sent has arrived, so a round
        // that then does nothing means the devices are in step.
        let quiet = sim.quiet();
        let mut any = false;
        for d in devices.iter_mut() {
            let r = d.round();
            any |= busy(&r) || (answered && r.asking > 0);
        }
        if !any && quiet {
            return;
        }
        sim.step();
    }
    panic!("the devices never settled");
}

fn same(a: &Device, b: &Device) {
    assert!(a.lib.snapshot().unwrap() == b.lib.snapshot().unwrap(), "the libraries differ");
}

#[test]
fn edits_and_reviews_reach_the_other_device() {
    let sim = Sim::new(1, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let ids = a.add(3);
    a.lib.edit_card(ids[0], vec![CardField::Back("Changed".into())]).unwrap();
    a.lib
        .review(PromptRef { card: ids[1], key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 900)
        .unwrap();
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    // And back the other way.
    b.lib.edit_card(ids[2], vec![CardField::Front("From B".into())]).unwrap();
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
}

#[test]
fn a_file_not_downloaded_is_requested_then_applied() {
    let sim = Sim::new(2, Faults { placeholder: 1.0, ..Faults::NONE });
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    assert!(a.round().published > 0);
    sim.step();
    let first = b.round();
    assert!(first.waiting > 0 && first.applied == 0, "{first:?}");
    for _ in 0..4 {
        sim.step();
    }
    assert!(b.round().applied > 0);
    same(&a, &b);
}

#[test]
fn a_half_written_file_is_skipped_then_applied() {
    let sim = Sim::new(3, Faults { half_written: 1.0, ..Faults::NONE });
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    a.round();
    sim.step();
    // Waited on: it may yet come whole.
    let first = b.round();
    assert!(first.waiting > 0 && first.applied == 0, "{first:?}");
    sim.step();
    assert!(b.round().applied > 0);
    same(&a, &b);
}

#[test]
fn duplicates_and_conflict_copies_change_nothing() {
    let sim = Sim::new(4, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(4);
    a.round();
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    // Copies under conflict names, one holding junk, and a valid second
    // segment repeating some of the same events.
    for path in sim.paths() {
        if path.starts_with("log/") {
            sim.put(&conflict_name(&path), b"junk");
        }
    }
    let part = Range { writer: a.lib.device(), first: 2, last: 3 };
    let bytes = format::encode_segment(&part, &events[1..3]);
    sim.put(&format::segment_path(&part, bytes.len() as u64), &bytes);
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    assert_eq!(b.lib.events_since(&VersionVector::default()).unwrap(), events);
}

#[test]
fn a_new_empty_folder_receives_everything() {
    let old = Sim::new(5, Faults::NONE);
    let (mut a, mut b) = (Device::new(&old), Device::new(&old));
    a.add(2);
    b.add(3);
    settle(&old, &mut [&mut a, &mut b]);
    // The user picks a new folder; one device moves to it first.
    let new = Sim::new(6, Faults::NONE);
    let mut moved = Device { lib: a.lib, sync: FolderTransport::new(new.device(), Box::new(new.clock())) };
    let mut c = Device::new(&new);
    settle(&new, &mut [&mut moved, &mut c]);
    same(&moved, &b);
    same(&moved, &c);
}

#[test]
fn a_newer_format_stops_sync_and_changes_nothing() {
    let sim = Sim::new(7, Faults::NONE);
    sim.put("format.json", b"{\"format\":2}");
    let mut a = Device::new(&sim);
    a.add(2);
    assert!(matches!(a.sync.sync(&mut a.lib), Err(SyncError::NewerFormat(2))));
    sim.step();
    assert_eq!(sim.paths().into_iter().collect::<Vec<_>>(), ["format.json"]);
}

/// Junk in the folder is never applied, never deleted, and never stops sync.
#[test]
fn junk_files_are_ignored() {
    let sim = Sim::new(8, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    // A valid file whose event the core refuses: its clock names another device.
    let mut forged: Vec<Event> = a.lib.events_since(&VersionVector::default()).unwrap()[..1].to_vec();
    let stranger = DeviceId::from_uuid(uuid::Uuid::new_v4());
    forged[0].id.device = stranger;
    let range = Range { writer: stranger, first: forged[0].id.seq, last: forged[0].id.seq };
    let writer = uuid::Uuid::new_v4();
    let forged_bytes = format::encode_segment(&range, &forged);
    let huge = 65 * 1024 * 1024;
    let junk: Vec<(String, Vec<u8>)> = vec![
        (format::segment_path(&range, forged_bytes.len() as u64), forged_bytes),
        ("log/not-a-writer/1-1-1.jsonl".into(), b"x".to_vec()),
        (format!("log/{writer}/1-1-16.jsonl"), b"{\"kata_sync\":1}\n".to_vec()),
        (format!("log/{writer}/2-2-{huge}.jsonl"), vec![b'x'; huge]),
        (format!("archive/{writer}.jsonl"), b"no cover\n".to_vec()),
        (format!("archive/{}.cover.json", uuid::Uuid::new_v4()), b"{}\n".to_vec()),
        ("notes.txt".into(), b"hello".to_vec()),
    ];
    for (path, bytes) in &junk {
        sim.put(path, bytes);
    }
    settle_leaving_requests(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    let paths = sim.paths();
    for (path, _) in &junk {
        assert!(paths.contains(path), "{path} was deleted");
    }
    assert!(b.lib.events_since(&VersionVector::default()).unwrap().iter().all(|e| e.id.device != stranger));
}

/// A file under one of Kata's names that stays damaged (emptied, or cut
/// short) never stops its events reaching other devices: a device that
/// holds them publishes them again.
#[test]
fn a_damaged_file_is_published_again() {
    for keep in [0, 40] {
        let sim = Sim::new(9, Faults::NONE);
        let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
        a.add(3);
        a.round();
        let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
        let bytes = a.sync.folder().read(&path, u64::MAX).unwrap();
        sim.damage(&path, &bytes[..keep]);
        // b gets the damaged file, not the one a wrote (found by review:
        // the write on its way reached b whole, so nothing was repaired).
        for _ in 0..5 {
            sim.step();
        }
        assert_eq!(b.sync.folder().read(&path, u64::MAX).ok().as_deref(), Some(&bytes[..keep]));
        settle(&sim, &mut [&mut a, &mut b]);
        same(&a, &b);
    }
}

/// An entry that can't be listed or read, or that only looks like Kata's,
/// never stops a round: it is skipped, and everything else syncs both ways.
#[test]
fn one_bad_entry_never_stops_a_round() {
    let sim = Sim::new(10, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(1);
    let unreadable = format!("log/{}/1-1-500.jsonl", uuid::Uuid::new_v4());
    sim.put(&unreadable, &[b'x'; 500]);
    sim.fail(&unreadable, ErrorKind::PermissionDenied);
    let not_a_folder = format!("log/{}", uuid::Uuid::new_v4());
    sim.put(&format!("{not_a_folder}/1-1-500.jsonl"), &[b'x'; 500]);
    sim.fail(&not_a_folder, ErrorKind::NotADirectory);
    // More events than any file could hold, under a writer the library knows.
    sim.put(&format!("log/{}/1-{}-0.jsonl", a.lib.device(), i64::MAX), b"");
    // A file from a newer Kata, in a folder of this format.
    let newer = uuid::Uuid::new_v4();
    let header =
        format!("{{\"kind\":\"segment\",\"kata_sync\":2,\"writer\":\"{newer}\",\"first\":1,\"last\":1}}\n");
    let padded = format!("{header}{}\n", "x".repeat(100));
    sim.put(&format!("log/{newer}/1-1-{}.jsonl", padded.len()), padded.as_bytes());
    settle_leaving_requests(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    b.add(1);
    settle_leaving_requests(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
}

/// A `format.json` that stays unreadable is reported, so the app can say
/// why nothing is published, instead of skipping it quietly for ever.
#[test]
fn a_damaged_format_file_is_reported() {
    let sim = Sim::new(11, Faults::NONE);
    sim.put("format.json", b"{\"format\":1");
    let mut a = Device::new(&sim);
    sim.step();
    let mut last = None;
    for _ in 0..5 {
        last = Some(a.sync.sync(&mut a.lib));
    }
    assert!(
        matches!(last, Some(Err(SyncError::Damaged { ref file, .. })) if file == "format.json"),
        "{last:?}"
    );
}

/// A round that finds `format.json` unreadable, perhaps still arriving,
/// publishes nothing and says it is waiting, so a caller never takes it for
/// done while the device's own events are unpublished (found by the random
/// run: a device retired after such a round, its edit never published).
#[test]
fn a_format_file_still_arriving_counts_as_waiting() {
    let sim = Sim::new(61, Faults::NONE);
    sim.put("format.json", b"{\"format\":1");
    let mut a = Device::new(&sim);
    a.add(1);
    sim.step();
    let report = a.sync.sync(&mut a.lib).unwrap();
    assert_eq!(report.published, 0, "{report:?}");
    assert!(report.waiting > 0, "{report:?}");
}

/// A `format.json` listed as there but never readable is waited on for
/// as long as one that never downloads, then reported, while the round
/// still takes files in (found by review: waiting for ever, publishing
/// nothing, with no error).
#[test]
fn a_format_that_never_reads_is_reported() {
    let sim = Sim::new(71, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(2);
    a.round();
    sim.step();
    let mut b = Device::new(&sim);
    b.add(1);
    sim.step();
    sim.fail("format.json", ErrorKind::WouldBlock);
    for _ in 1..20 {
        let report = b.round();
        assert_eq!(report.published, 0, "{report:?}");
        sim.step();
    }
    let reported = b.sync.sync(&mut b.lib);
    assert!(
        matches!(&reported, Err(SyncError::NotDownloaded { file, report }) if file == "format.json" && report.skipped > 0 && report.waiting == 0),
        "{reported:?}"
    );
    assert_eq!(b.count(), a.count() + 2, "a's events weren't taken in");
}

/// A publish that fails for a moment (a write timing out) says the round
/// is waiting, so a caller never takes it for done with events
/// unpublished; the next round publishes them (found by review).
#[test]
fn a_write_failing_for_a_moment_counts_as_waiting() {
    let sim = Sim::new(64, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(1);
    a.sync.sync(&mut a.lib).unwrap();
    sim.step();
    a.add(1);
    let writer = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    let dir = writer.rsplit_once('/').unwrap().0.to_owned();
    sim.fail(&dir, ErrorKind::TimedOut);
    let report = a.sync.sync(&mut a.lib).unwrap();
    assert_eq!(report.published, 0, "{report:?}");
    assert!(report.waiting > 0, "{report:?}");
    sim.unfail(&dir);
    sim.step();
    assert!(a.sync.sync(&mut a.lib).unwrap().published > 0);
}

/// A backup whose write fails for a moment says the round is waiting, as
/// any other write does, and is made next round (found by review: it
/// counted as skipped).
#[test]
fn a_backup_failing_for_a_moment_counts_as_waiting() {
    let sim = Sim::new(65, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(1);
    let today = kata_sync::backup::backup_path(kata_sync::backup::day_of(sim.clock().now_ms()));
    sim.fail(&today, ErrorKind::TimedOut);
    let report = a.sync.sync(&mut a.lib).unwrap();
    assert_eq!((report.skipped, report.backed_up), (0, false), "{report:?}");
    assert!(report.waiting > 0, "{report:?}");
    sim.unfail(&today);
    sim.step();
    assert!(a.sync.sync(&mut a.lib).unwrap().backed_up);
}

/// While an archive's cover is still downloading, a device holds back from
/// publishing: it can't tell which events the archive holds, and publishing
/// them all again would undo compaction.
#[test]
fn a_cover_still_downloading_holds_back_publishing() {
    let sim = Sim::new(12, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b]);
    // Compact by hand: one archive for the segments, then the segments go.
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let range = Range { writer: a.lib.device(), first: 1, last: events.len() as u64 };
    let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], &events);
    sim.stick(&format::cover_path(cover.id));
    sim.put(&format::archive_path(cover.id), &archive);
    sim.put(&format::cover_path(cover.id), &format::encode_cover(&cover));
    for path in sim.paths().into_iter().filter(|p| p.starts_with("log/")) {
        a.sync.folder().remove(&path).unwrap();
    }
    sim.step();
    for _ in 0..2 {
        for d in [&mut a, &mut b] {
            let report = d.round();
            assert_eq!(report.published, 0, "{report:?}");
            assert!(report.waiting > 0, "{report:?}");
        }
        sim.step();
    }
}

/// A cover the provider lists as downloading holds back publishing past the
/// usual patience: its archive's events would otherwise be published again.
#[test]
fn a_cover_downloading_holds_back_publishing_past_patience() {
    let sim = Sim::new(13, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b]);
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let range = Range { writer: a.lib.device(), first: 1, last: events.len() as u64 };
    let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], &events);
    sim.stick(&format::cover_path(cover.id));
    sim.downloading(&format::cover_path(cover.id), true);
    sim.put(&format::archive_path(cover.id), &archive);
    sim.put(&format::cover_path(cover.id), &format::encode_cover(&cover));
    for path in log_files(&sim) {
        a.sync.folder().remove(&path).unwrap();
    }
    sim.step();
    for _ in 0..3 * DOWNLOAD_PATIENCE {
        for d in [&mut a, &mut b] {
            let report = d.round();
            assert_eq!(report.published, 0, "{report:?}");
        }
        sim.step();
    }
}

/// Folders that misbehave in every way at once still bring three devices
/// into step once they calm down.
#[test]
fn rough_folders_converge() {
    for seed in 0..20 {
        let sim = Sim::new(seed, Faults::ROUGH);
        let mut devices = [Device::new(&sim), Device::new(&sim), Device::new(&sim)];
        for turn in 0..6 {
            let d = &mut devices[turn % 3];
            let ids = d.add(2);
            d.lib.edit_card(ids[0], vec![CardField::Back(format!("Turn {turn}"))]).unwrap();
            for d in &mut devices {
                d.round();
            }
            sim.step();
        }
        sim.calm();
        let [x, y, z] = &mut devices;
        settle(&sim, &mut [x, y, z]);
        same(x, y);
        same(y, z);
    }
}

/// Damage `path` everywhere without changing its length.
fn spoil(sim: &Sim, device: &Device, path: &str) {
    let mut bytes = device.sync.folder().read(path, u64::MAX).unwrap();
    let at = bytes.len() - 2;
    bytes[at] = b'#';
    sim.damage(path, &bytes);
}

/// A file damaged without changing its length still reaches every device:
/// a device that can't use it asks, and one holding its events answers.
#[test]
fn a_file_damaged_at_its_length_is_published_again() {
    let sim = Sim::new(11, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b]);
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    let mut c = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut b, &mut c]);
    same(&a, &c);
}

/// A round that gives up on a file, but takes its events in from another
/// after it, read everything.
#[test]
fn a_file_given_up_on_is_no_loss_once_another_holds_its_events() {
    let sim = Sim::new(11, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    let whole = a.sync.folder().read(&path, u64::MAX).unwrap();
    a.sync.folder().remove(&path).unwrap();
    // Damaged, named for the same events, and listed before the whole file.
    let (events, len) = path.rsplit_once('-').unwrap();
    let junk = format!("{events}-1{len}");
    assert!(junk < path);
    sim.put(&junk, &vec![b'x'; format!("1{}", whole.len()).parse().unwrap()]);
    let mut b = Device::new(&sim);
    let mut given_up = b.round();
    for _ in 0..5 {
        sim.step();
        given_up = b.round();
    }
    assert!(given_up.unread, "{given_up:?}");
    sim.put(&path, &whole);
    let took = (0..10).find_map(|_| {
        sim.step();
        Some(b.round()).filter(|report| report.applied > 0)
    });
    let took = took.expect("the whole file reaches it");
    assert!(!took.unread, "{took:?}");
    same(&a, &b);
}

/// A letter swapped inside a card's text, the file's length unchanged, is
/// caught: a new device ends with the card as written (owner decision 17).
#[test]
fn a_letter_swapped_in_a_file_is_caught() {
    let sim = Sim::new(11, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    let mut bytes = a.sync.folder().read(&path, u64::MAX).unwrap();
    let at = bytes.windows(10).position(|w| w == b"Question 0").unwrap() + 9;
    bytes[at] = b'9';
    sim.damage(&path, &bytes);
    let mut c = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut c]);
    same(&a, &c);
}

/// Junk under a writer's own folder, claiming events the writer hasn't
/// made yet, never keeps them from other devices.
#[test]
fn junk_claiming_a_writer_s_events_never_hides_them() {
    let sim = Sim::new(12, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    sim.put(&format!("log/{}/1-1000-32000.jsonl", a.lib.device()), &vec![b'x'; 32_000]);
    a.add(5);
    settle_leaving_requests(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    a.add(1);
    settle_leaving_requests(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
}

/// A file that never downloads on one device still reaches it.
#[test]
fn a_file_that_never_downloads_is_published_again() {
    let sim = Sim::new(13, Faults { placeholder: 1.0, ..Faults::NONE });
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    a.round();
    for path in sim.paths() {
        if path.starts_with("log/") {
            sim.stick(&path);
        }
    }
    for _ in 0..60 {
        a.round();
        b.round();
        sim.step();
    }
    same(&a, &b);
}

/// The log files in the folder.
fn log_files(sim: &Sim) -> Vec<String> {
    sim.paths().into_iter().filter(|p| p.starts_with("log/")).collect()
}

/// Rounds of both devices, a step apart.
fn rounds(sim: &Sim, a: &mut Device, b: &mut Device, n: u32) {
    for _ in 0..n {
        a.round();
        b.round();
        sim.step();
    }
}

/// Two devices, the first with cards published in files that stay
/// placeholders on the second, listed as downloading.
fn downloading_slowly(seed: u64) -> (Sim, Device, Device, Vec<String>) {
    let sim = Sim::new(seed, Faults { placeholder: 1.0, ..Faults::NONE });
    let (mut a, b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    a.round();
    let logs = log_files(&sim);
    logs.first().expect("files published");
    for path in &logs {
        sim.stick(path);
        sim.downloading(path, true);
    }
    (sim, a, b, logs)
}

/// A file the provider lists as downloading spends none of its patience
/// however long it takes: its events are never asked for, and it is
/// applied once it arrives.
#[test]
fn a_file_downloading_spends_no_patience() {
    let (sim, mut a, mut b, logs) = downloading_slowly(90);
    rounds(&sim, &mut a, &mut b, 3 * DOWNLOAD_PATIENCE);
    // Asked for, they would have come another way by now.
    assert_eq!(b.count(), 0, "the events of a file downloading were asked for");
    for path in &logs {
        sim.unstick(path);
    }
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
}

/// Once a file stops downloading without arriving, its patience runs again,
/// and in the end its events are asked for and arrive another way.
#[test]
fn a_file_that_stops_downloading_is_asked_for_in_the_end() {
    let (sim, mut a, mut b, logs) = downloading_slowly(91);
    rounds(&sim, &mut a, &mut b, 2 * DOWNLOAD_PATIENCE);
    for path in &logs {
        sim.downloading(path, false);
    }
    rounds(&sim, &mut a, &mut b, DOWNLOAD_PATIENCE - 2);
    assert_eq!(b.count(), 0, "asked for before its patience ran out");
    rounds(&sim, &mut a, &mut b, 40);
    same(&a, &b);
}

/// A download a provider shows stuck in progress is given up in the end,
/// so its events still arrive another way.
#[test]
fn a_file_downloading_for_ever_is_asked_for_in_the_end() {
    // A fixed bound, not one taken from the patience itself, so a patience
    // grown too long (or none at all) fails here rather than hangs.
    const CAP: u32 = 20 * DOWNLOAD_PATIENCE;
    let (sim, mut a, mut b, _) = downloading_slowly(92);
    let mut waited = 0;
    while b.count() == 0 {
        assert!(waited < CAP, "never asked for");
        rounds(&sim, &mut a, &mut b, 1);
        waited += 1;
    }
    assert!(waited >= DOWNLOADING_PATIENCE - 2, "asked for after {waited} rounds");
    rounds(&sim, &mut a, &mut b, 40);
    same(&a, &b);
}

/// A file shown downloading for long spells, with a round between them
/// when it isn't, keeps its downloading count across those rounds: the
/// other count never runs out, so only that one ends the wait.
#[test]
fn a_file_downloading_in_long_spells_is_asked_for_in_the_end() {
    // Spells of 19 rounds downloading and 1 not, until the downloading
    // rounds pass their patience while the others stay short of theirs.
    const SPELL: u32 = 20;
    let spells = DOWNLOADING_PATIENCE.div_ceil(SPELL - 1) + 1;
    assert!(spells < DOWNLOAD_PATIENCE, "the other count would run out too");
    let (sim, mut a, mut b, logs) = downloading_slowly(95);
    for round in 0..spells * SPELL {
        for path in &logs {
            sim.downloading(path, round % SPELL != SPELL - 1);
        }
        rounds(&sim, &mut a, &mut b, 1);
    }
    for path in &logs {
        sim.downloading(path, true);
    }
    rounds(&sim, &mut a, &mut b, 40);
    same(&a, &b);
}

/// A file that flips in and out of downloading keeps both its counts, so
/// its patience still runs out and its events arrive another way.
#[test]
fn a_file_flipping_in_and_out_of_downloading_is_asked_for_in_the_end() {
    let (sim, mut a, mut b, logs) = downloading_slowly(94);
    for round in 0..3 * DOWNLOAD_PATIENCE + 40 {
        for path in &logs {
            sim.downloading(path, round % 2 == 0);
        }
        rounds(&sim, &mut a, &mut b, 1);
    }
    same(&a, &b);
}

/// `format.json` listed as downloading is waited on without end of
/// patience, never reported as not downloaded.
#[test]
fn a_format_file_downloading_is_waited_on() {
    let sim = Sim::new(93, Faults { placeholder: 1.0, ..Faults::NONE });
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(1);
    a.round();
    sim.stick("format.json");
    sim.downloading("format.json", true);
    // Let it reach the second device, as a placeholder, before it looks.
    sim.step();
    assert!(!b.sync.folder().list("").unwrap().iter().any(|l| l.name == "format.json" && l.ready));
    for _ in 0..3 * DOWNLOAD_PATIENCE {
        b.round();
        sim.step();
    }
    sim.unstick("format.json");
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
}

/// A file that never downloads still reaches a device whose sessions are
/// all shorter than its patience: the rounds waited are kept in the library.
#[test]
fn waits_add_up_across_short_sessions() {
    let sim = Sim::new(82, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    a.round();
    for path in sim.paths() {
        if path.starts_with("log/") {
            sim.stick(&path);
        }
    }
    for i in 0..60 {
        if i % 5 == 0 {
            b.restart(&sim);
        }
        a.round();
        b.round();
        sim.step();
    }
    same(&a, &b);
}

/// A writer folder whose name a file system that ignores case shows in
/// capitals still counts.
#[test]
fn a_writer_folder_named_in_capitals_still_counts() {
    let sim = Sim::new(14, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    a.round();
    for path in sim.paths() {
        let Some((dir, file)) = path.strip_prefix("log/").and_then(|rest| rest.split_once('/')) else {
            continue;
        };
        let bytes = a.sync.folder().read(&path, u64::MAX).unwrap();
        a.sync.folder().remove(&path).unwrap();
        sim.put(&format!("log/{}/{file}", dir.to_uppercase()), &bytes);
    }
    for _ in 0..5 {
        sim.step();
        b.round();
    }
    same(&a, &b);
}

/// A file where a folder belongs never stops a round.
#[test]
fn a_file_where_a_folder_belongs_never_stops_a_round() {
    let sim = Sim::new(15, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(1);
    sim.fail(&format!("log/{}", a.lib.device()), ErrorKind::NotADirectory);
    let report = a.sync.sync(&mut a.lib).unwrap();
    assert!(report.skipped > 0, "{report:?}");
}

/// A `format.json` the listing misses but the name is taken (a look-alike
/// on a file system that ignores case) is reported, not silently waited on.
#[test]
fn a_format_file_kata_can_t_see_is_reported() {
    let sim = Sim::new(16, Faults::NONE);
    sim.fail("format.json", ErrorKind::AlreadyExists);
    let mut a = Device::new(&sim);
    a.add(1);
    let outcome = (0..5).find_map(|_| a.sync.sync(&mut a.lib).err());
    assert!(
        matches!(&outcome, Some(SyncError::Damaged { file, .. }) if file == "format.json"),
        "{outcome:?}"
    );
}

/// A cover that arrives cut short is waited on like one not downloaded:
/// its archive may hold anything, so nothing is published meanwhile.
#[test]
fn a_cover_cut_short_holds_back_publishing() {
    let sim = Sim::new(17, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    settle(&sim, &mut [&mut a, &mut b]);
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let range = Range { writer: a.lib.device(), first: 1, last: events.len() as u64 };
    let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], &events);
    let cover_bytes = format::encode_cover(&cover);
    sim.put(&format::archive_path(cover.id), &archive);
    sim.put(&format::cover_path(cover.id), &cover_bytes[..cover_bytes.len() / 2]);
    for path in sim.paths() {
        if path.starts_with("log/") {
            a.sync.folder().remove(&path).unwrap();
        }
    }
    sim.step();
    let report = b.round();
    assert_eq!(report.published, 0, "{report:?}");
}

/// A transport given another library reads the folder again for it.
#[test]
fn a_transport_given_another_library_starts_afresh() {
    let sim = Sim::new(18, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    settle(&sim, &mut [&mut a, &mut b]);
    b.lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
}

/// A device that can't read `format.json` still takes in files that arrive
/// late, though it reports the damage.
#[test]
fn a_damaged_format_file_still_lets_a_device_catch_up() {
    let sim = Sim::new(19, Faults { placeholder: 1.0, ..Faults::NONE });
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(2);
    a.round();
    sim.step();
    sim.damage("format.json", b"{");
    let mut applied = 0;
    for step in 0..9 {
        if step >= 3 {
            sim.step();
        }
        // A round that finds format.json damaged still says what it took in.
        match b.sync.sync(&mut b.lib) {
            Ok(report) | Err(SyncError::Damaged { report, .. }) => applied += report.applied,
            Err(e) => panic!("{e}"),
        }
    }
    same(&a, &b);
    let written = a.lib.events_since(&VersionVector::default()).unwrap().len() as u64;
    assert_eq!(applied, written, "a damaged round's report is lost");
}

/// Only the writer answers a request at once; other devices holding the
/// events wait, so one damaged file costs one new archive.
#[test]
fn the_writer_answers_a_request_first() {
    let sim = Sim::new(20, Faults::NONE);
    let (mut a, mut b, mut c) = (Device::new(&sim), Device::new(&sim), Device::new(&sim));
    a.add(2);
    settle(&sim, &mut [&mut a, &mut b, &mut c]);
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    let mut d = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut b, &mut c, &mut d]);
    same(&a, &d);
    let covers = sim.paths().into_iter().filter(|p| p.ends_with(".cover.json")).count();
    assert_eq!(covers, 1);
}

/// An app studies through one handle and syncs through a second on the
/// same file, each with its own writer id. Told the study handle's id, the
/// sync handle answers requests for its events at once, as their writer
/// (found by review: it waited 20 minutes, as for another device's).
#[test]
fn a_second_handle_answers_for_the_study_handle_first() {
    let sim = Sim::new(21, Faults::NONE);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("lib.kata");
    // The study handle's transport never runs.
    let mut study = Device {
        lib: Library::open(&file, Box::new(ManualClock::new(T0))).unwrap(),
        sync: FolderTransport::new(sim.device(), Box::new(sim.clock())),
    };
    let mut a = Device {
        lib: Library::open(&file, Box::new(ManualClock::new(T0))).unwrap(),
        sync: FolderTransport::new(sim.device(), Box::new(sim.clock())).answering_for(study.lib.device()),
    };
    let (mut b, mut c) = (Device::new(&sim), Device::new(&sim));
    study.add(2);
    settle(&sim, &mut [&mut a, &mut b, &mut c]);
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    let mut d = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut b, &mut c, &mut d]);
    same(&a, &d);
    assert_eq!(covers(&sim), 1, "only the writer answered");
}

fn covers(sim: &Sim) -> usize {
    sim.paths().into_iter().filter(|p| p.ends_with(".cover.json")).count()
}

fn requests(sim: &Sim) -> Vec<String> {
    sim.paths().into_iter().filter(|p| p.starts_with("wanted/")).collect()
}

/// A request whose asker stops syncing costs each holder one answer, not
/// one every session (found by review: an archive a session).
#[test]
fn a_dead_request_costs_one_answer_at_most() {
    let sim = Sim::new(30, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b]);
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    let mut d = Device::new(&sim);
    for _ in 0..4 {
        d.round();
        sim.step();
    }
    assert_ne!(requests(&sim).len(), 0, "no request");
    drop(d);
    let mut counts = vec![];
    for _ in 0..5 {
        a.sync = FolderTransport::new(sim.device(), Box::new(sim.clock()));
        for _ in 0..3 {
            a.round();
            sim.step();
        }
        counts.push(covers(&sim));
    }
    assert_eq!(counts, [1; 5]);
}

/// A device waiting on its request never reports idle while it lacks
/// events (found by review: idle for rounds while another device answered).
#[test]
fn a_device_still_asking_never_looks_idle() {
    let sim = Sim::new(31, Faults::NONE);
    let (mut a, mut b, mut c) = (Device::new(&sim), Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b, &mut c]);
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    // The writer is away; other devices hold the events.
    let mut d = Device::new(&sim);
    for round in 0..40 {
        let quiet = sim.quiet();
        b.round();
        c.round();
        let report = d.round();
        let lacking = d.lib.version_vector().unwrap() != a.lib.version_vector().unwrap();
        assert!(
            !(quiet && lacking && !busy(&report) && report.asking == 0),
            "idle in round {round}: {report:?}"
        );
        sim.step();
    }
    same(&a, &d);
}

/// An answer the asker can't use either is asked for again (found by
/// review: the asker stayed without the events).
#[test]
fn an_unusable_answer_is_asked_for_again() {
    let sim = Sim::new(32, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b]);
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    let mut d = Device::new(&sim);
    let mut spoiled = false;
    for _ in 0..150 {
        a.round();
        d.round();
        sim.step();
        if !spoiled
            && let Some(answer) = sim
                .paths()
                .into_iter()
                .find(|p| p.starts_with("archive/") && !p.ends_with(".cover.json") && d.sync.folder().has(p))
        {
            spoil(&sim, &a, &answer);
            spoiled = true;
        }
    }
    assert!(spoiled);
    same(&a, &d);
}

/// A holder missing earlier events still answers with those it holds
/// (found by review: it never answered).
#[test]
fn a_holder_with_a_gap_answers_what_it_holds() {
    let sim = Sim::new(34, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(1);
    a.round();
    let first: Vec<_> = sim.paths().into_iter().filter(|p| p.starts_with("log/")).collect();
    for p in &first {
        sim.fail(p, ErrorKind::PermissionDenied);
    }
    a.add(1);
    a.round();
    let later: Vec<_> =
        sim.paths().into_iter().filter(|p| p.starts_with("log/") && !first.contains(p)).collect();
    for _ in 0..3 {
        sim.step();
        b.round();
    }
    let held = b.lib.events_since(&VersionVector::default()).unwrap().len();
    assert!(held > 0);
    // The writer is gone, and the later file is damaged.
    for p in &later {
        spoil(&sim, &b, p);
    }
    let mut d = Device::new(&sim);
    for _ in 0..60 {
        b.round();
        d.round();
        sim.step();
    }
    assert_eq!(d.lib.events_since(&VersionVector::default()).unwrap().len(), held);
}

/// An answer whose cover never downloads is asked for again (found by
/// review).
#[test]
fn an_answer_never_downloaded_is_asked_for_again() {
    let sim = Sim::new(35, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    for path in sim.paths() {
        if path.starts_with("log/") {
            sim.stick(&path);
        }
    }
    let mut d = Device::new(&sim);
    let mut stuck = false;
    for _ in 0..200 {
        a.round();
        if !stuck && let Some(cover) = sim.paths().into_iter().find(|p| p.ends_with(".cover.json")) {
            sim.stick(&cover);
            stuck = true;
        }
        d.round();
        sim.step();
    }
    assert!(stuck);
    same(&a, &d);
}

/// Other holders wait long enough for the writer's answer to reach the
/// asker, so a request costs one archive even when files arrive slowly
/// (found by review: up to 3).
#[test]
fn one_request_costs_one_answer_when_files_arrive_slowly() {
    for seed in 0..20 {
        let sim = Sim::new(500 + seed, Faults { max_delay: 5, ..Faults::NONE });
        let (mut a, mut b, mut c) = (Device::new(&sim), Device::new(&sim), Device::new(&sim));
        a.add(2);
        settle(&sim, &mut [&mut a, &mut b, &mut c]);
        let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
        spoil(&sim, &a, &path);
        let mut d = Device::new(&sim);
        settle(&sim, &mut [&mut a, &mut b, &mut c, &mut d]);
        same(&a, &d);
        assert_eq!(covers(&sim), 1, "seed {seed}");
    }
}

/// An answer that couldn't be written is written again (found by review:
/// it counted as answered).
#[test]
fn a_failed_answer_is_written_again() {
    let sim = Sim::new(36, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &path);
    let mut d = Device::new(&sim);
    let mut failed = false;
    // Well before the asker would ask again.
    for _ in 0..25 {
        let asked = !requests(&sim).is_empty();
        if asked && !failed {
            sim.fail("archive", ErrorKind::PermissionDenied);
        }
        a.round();
        if asked && !failed {
            sim.unfail("archive");
            failed = true;
        }
        d.round();
        sim.step();
    }
    assert!(failed);
    same(&a, &d);
}

/// A file listed but never found when read is asked for in time.
#[test]
fn a_file_listed_but_never_found_is_asked_for() {
    let sim = Sim::new(37, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let path = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    sim.fail(&path, ErrorKind::NotFound);
    let mut d = Device::new(&sim);
    for _ in 0..60 {
        a.round();
        d.round();
        sim.step();
    }
    same(&a, &d);
}

/// Many requests for different events are answered a few a round, so junk
/// requests can't make one round publish a device's history many times.
#[test]
fn many_requests_are_answered_a_few_a_round() {
    let sim = Sim::new(38, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(50);
    a.round();
    sim.step();
    let me = a.lib.device();
    for first in 1..=40 {
        sim.put(&format!("wanted/{}/{me}-{first}-100-0-{START_MS}.json", uuid::Uuid::new_v4()), b"x");
    }
    sim.step();
    a.round();
    assert!(covers(&sim) <= 4, "{} answers in one round", covers(&sim));
}

/// A holder whose sessions are short still answers in time: waits are
/// measured on the clock, not in rounds of one session (found by review:
/// it never answered).
#[test]
fn a_holder_with_short_sessions_still_answers() {
    let sim = Sim::new(40, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    a.add(3);
    settle(&sim, &mut [&mut a, &mut b]);
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    // The writer is gone.
    drop(a);
    let mut d = Device::new(&sim);
    for round in 0..200 {
        if round % 5 == 0 {
            b.restart(&sim);
        }
        b.round();
        d.round();
        sim.step();
    }
    assert_eq!(d.count(), b.count());
}

/// An asker whose sessions are short still asks again (found by review: it
/// never did).
#[test]
fn an_asker_with_short_sessions_asks_again() {
    let sim = Sim::new(41, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    let mut d = Device::new(&sim);
    let mut spoilt = false;
    for round in 0..400 {
        if round % 10 == 9 {
            d.restart(&sim);
        }
        a.round();
        d.round();
        sim.step();
        if !spoilt
            && let Some(answer) = sim
                .paths()
                .into_iter()
                .find(|p| p.starts_with("archive/") && !p.ends_with(".cover.json") && d.sync.folder().has(p))
        {
            spoil(&sim, &a, &answer);
            spoilt = true;
        }
    }
    assert!(spoilt);
    assert_eq!(d.count(), a.count());
}

/// A second asker whose copy of an earlier answer is damaged gets its own
/// answer soon (found by review: it waited for its next attempt).
#[test]
fn each_asker_gets_its_own_answer() {
    let sim = Sim::new(43, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    let mut first = Device::new(&sim);
    for _ in 0..10 {
        a.round();
        first.round();
        sim.step();
    }
    assert_eq!(first.count(), a.count());
    let answer =
        sim.paths().into_iter().find(|p| p.starts_with("archive/") && !p.ends_with(".cover.json")).unwrap();
    spoil(&sim, &a, &answer);
    let mut second = Device::new(&sim);
    for _ in 0..20 {
        a.round();
        second.round();
        sim.step();
    }
    assert_eq!(second.count(), a.count());
}

/// A holder with gaps writes no more archives in a round than the cap
/// (found by review: one for each run, 40 in a round).
#[test]
fn answers_with_many_runs_keep_to_the_cap() {
    let sim = Sim::new(44, Faults::NONE);
    let mut a = Device::new(&sim);
    for _ in 0..40 {
        a.add(1);
    }
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let mut b = Device::new(&sim);
    let odd: Vec<_> = events.iter().filter(|e| e.id.seq % 2 == 1).cloned().collect();
    b.lib.apply_remote(&odd).unwrap();
    let writer = a.lib.device();
    sim.put(&format!("wanted/{}/{writer}-1-{}-0-{START_MS}.json", uuid::Uuid::new_v4(), events.len()), b"x");
    sim.step();
    let mut total = 0;
    for _ in 0..40 {
        let before = covers(&sim);
        b.round();
        sim.step();
        let written = covers(&sim) - before;
        assert!(written <= 4, "{written} archives in one round");
        total += written;
    }
    assert_eq!(total, odd.len(), "every run answered in the end");
}

/// A holder missing the first events asked for sends the later ones it
/// holds once, not again at every attempt (found by review: eight copies).
#[test]
fn a_holder_with_a_gap_sends_its_later_events_once() {
    let sim = Sim::new(45, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(10);
    a.round();
    sim.step();
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let mut b = Device::new(&sim);
    let later: Vec<_> = events.iter().filter(|e| e.id.seq >= 4).cloned().collect();
    b.lib.apply_remote(&later).unwrap();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    drop(a);
    let mut d = Device::new(&sim);
    for _ in 0..400 {
        b.round();
        d.round();
        sim.step();
    }
    assert!(covers(&sim) <= 2, "{} archives", covers(&sim));
}

/// A request whose cause is gone (junk claiming events, since removed) is
/// removed too (found by review: it stood for good).
#[test]
fn a_request_whose_cause_is_gone_is_removed() {
    let sim = Sim::new(46, Faults::NONE);
    let mut d = Device::new(&sim);
    d.add(1);
    d.round();
    let junk = format!("log/{}/1000-2000-{}.jsonl", uuid::Uuid::new_v4(), 1001 * 40);
    sim.put(&junk, &vec![b'x'; 1001 * 40]);
    sim.step();
    for _ in 0..30 {
        d.round();
        sim.step();
    }
    assert_eq!(requests(&sim).len(), 1, "a request for the junk");
    d.sync.folder().remove(&junk).unwrap();
    let mut last = SyncReport::default();
    for _ in 0..30 {
        last = d.round();
        sim.step();
    }
    assert_eq!(last.asking, 0);
    assert_eq!(requests(&sim), Vec::<String>::new());
}

/// A needed file listed but not found counts as waiting (found by review:
/// the report looked idle), for as long as a download is waited on: it may
/// be on its way. Only then are its events asked for (found by review: the
/// test passed had it been judged unusable, asked for after 3 rounds).
#[test]
fn a_file_listed_but_not_found_counts_as_waiting() {
    let sim = Sim::new(47, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    sim.fail(&segment, ErrorKind::NotFound);
    let mut d = Device::new(&sim);
    for round in 0..25 {
        let report = d.round();
        assert!(
            busy(&report) || report.asking > 0 || report.skipped > 0,
            "idle in round {round}: {report:?}"
        );
        if round < 19 {
            assert!(report.waiting > 0 && report.skipped == 0, "round {round}: {report:?}");
            assert_eq!(requests(&sim), Vec::<String>::new(), "asked for in round {round}");
        }
        sim.step();
    }
    assert!(!requests(&sim).is_empty(), "never asked for");
}

/// An answer whose archive is lost, its cover left, is written again.
#[test]
fn an_answer_whose_archive_is_lost_is_written_again() {
    let sim = Sim::new(48, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    let mut d = Device::new(&sim);
    let mut lost = false;
    for _ in 0..30 {
        a.round();
        if !lost
            && let Some(answer) =
                sim.paths().into_iter().find(|p| p.starts_with("archive/") && !p.ends_with(".cover.json"))
        {
            a.sync.folder().remove(&answer).unwrap();
            lost = true;
        }
        d.round();
        sim.step();
    }
    assert!(lost);
    assert_eq!(d.count(), a.count());
}

/// An answer met twice in one round counts its events once (found by
/// review: counted at each).
#[test]
fn an_answer_met_twice_in_a_round_counts_once() {
    let sim = Sim::new(49, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(5);
    a.round();
    sim.step();
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    // b holds all but the first three, so its answer is the same at every attempt.
    let mut b = Device::new(&sim);
    let later: Vec<_> = events.iter().filter(|e| e.id.seq > 3).cloned().collect();
    b.lib.apply_remote(&later).unwrap();
    let (asker, writer, n) = (uuid::Uuid::new_v4(), a.lib.device(), events.len());
    let long_ago = START_MS - 3_600_000;
    for attempt in [0, 1] {
        sim.put(&format!("wanted/{asker}/{writer}-1-{n}-{attempt}-{long_ago}.json"), b"x");
    }
    sim.step();
    assert_eq!(b.round().published, later.len() as u64);
    assert_eq!(covers(&sim), 1);
}

/// Requests still standing count in a round that can't write (found by
/// review: none counted).
#[test]
fn requests_count_in_a_round_that_cannot_write() {
    let sim = Sim::new(50, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    let mut d = Device::new(&sim);
    for _ in 0..5 {
        d.round();
        sim.step();
    }
    assert_eq!(requests(&sim).len(), 1);
    sim.fail("format.json", ErrorKind::WouldBlock);
    assert_eq!(d.round().asking, 1);
}

/// An answer whose cover couldn't be written at first counts its events
/// once its cover is written.
#[test]
fn an_answer_finished_later_counts_its_events() {
    let sim = Sim::new(51, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    sim.step();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    let mut d = Device::new(&sim);
    let n = a.count() as u64;
    let range = Range { writer: a.lib.device(), first: 1, last: n };
    let cover = format::cover_path(format::answer_id(d.lib.device(), &range, None));
    sim.fail(&cover, ErrorKind::PermissionDenied);
    let mut published = 0;
    for round in 0..20 {
        if round == 10 {
            sim.unfail(&cover);
        }
        published += a.round().published;
        d.round();
        sim.step();
    }
    assert_eq!(published, n);
    assert_eq!(d.count(), a.count());
}

/// The writer writes three events, every device takes them in, the
/// writer's segment is spoilt and the writer goes away. Return the
/// segment's path and the events.
fn spoilt_and_gone(sim: &Sim, mut a: Device, holders: &mut [&mut Device]) -> (String, Vec<Event>) {
    a.add(2);
    let mut all: Vec<&mut Device> = vec![&mut a];
    all.extend(holders.iter_mut().map(|d| &mut **d));
    settle(sim, &mut all);
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(sim, &a, &segment);
    (segment, a.lib.events_since(&VersionVector::default()).unwrap())
}

/// A request stands while an archive that may hold its events has a cover
/// this device can't read (found by review: the request was removed for
/// good once only such an archive held the events, which never arrived).
#[test]
fn a_request_stands_while_an_unread_cover_may_hold_its_events() {
    let sim = Sim::new(60, Faults::NONE);
    let mut b = Device::new(&sim);
    let (segment, events) = spoilt_and_gone(&sim, Device::new(&sim), &mut [&mut b]);
    let mut r = Device::new(&sim);
    for _ in 0..5 {
        b.round();
        r.round();
        sim.step();
    }
    assert_eq!(requests(&sim).len(), 1, "no request");
    // The holder moves the events into an archive whose cover never
    // downloads to the asker, and removes the segment.
    let range = Range { writer: events[0].id.device, first: 1, last: events.len() as u64 };
    let (archive, cover) = format::encode_archive(uuid::Uuid::new_v4(), vec![range], &events);
    sim.stick(&format::cover_path(cover.id));
    b.sync.folder().create(&format::archive_path(cover.id), &archive).unwrap();
    b.sync.folder().create(&format::cover_path(cover.id), &format::encode_cover(&cover)).unwrap();
    b.sync.folder().remove(&segment).unwrap();
    for _ in 0..100 {
        b.round();
        r.round();
        sim.step();
    }
    assert_eq!(r.count(), b.count(), "the events never arrived");
}

/// A listing that fails now and then leaves requests standing (found by
/// review: each failure removed the request, so no holder's wait ended).
#[test]
fn a_listing_that_fails_now_and_then_leaves_requests_standing() {
    let sim = Sim::new(61, Faults::NONE);
    let mut b = Device::new(&sim);
    spoilt_and_gone(&sim, Device::new(&sim), &mut [&mut b]);
    let mut r = Device::new(&sim);
    for round in 0..100 {
        let flaky = round % 15 == 14;
        if flaky {
            sim.fail("log", ErrorKind::TimedOut);
        }
        r.round();
        sim.unfail("log");
        b.round();
        sim.step();
    }
    assert_eq!(r.count(), b.count(), "never answered");
}

/// A request asked again whose old file can't be removed is asked again
/// only when its wait is over (found by review: a new file every round).
#[test]
fn an_old_request_that_can_t_be_removed_is_not_asked_again() {
    let sim = Sim::new(62, Faults::NONE);
    spoilt_and_gone(&sim, Device::new(&sim), &mut []);
    let mut r = Device::new(&sim);
    sim.keep(&format!("wanted/{}", r.lib.device()));
    for _ in 0..100 {
        r.round();
        sim.step();
    }
    // Asked at once and again after 40 minutes; next after 120.
    assert_eq!(requests(&sim).len(), 2, "{:?}", requests(&sim));
}

/// An older attempt is removed even when its name sorts after a newer one
/// (found by review: attempt 9 lists after 10, and stayed for good).
#[test]
fn an_older_attempt_listed_after_a_newer_one_is_removed() {
    let sim = Sim::new(63, Faults::NONE);
    let (_, events) = spoilt_and_gone(&sim, Device::new(&sim), &mut []);
    let mut r = Device::new(&sim);
    let writer = events[0].id.device;
    let (old, new) = (
        format!("wanted/{}/{writer}-1-3-9-{START_MS}.json", r.lib.device()),
        format!("wanted/{}/{writer}-1-3-10-{START_MS}.json", r.lib.device()),
    );
    sim.put(&old, b"{}");
    sim.put(&new, b"{}");
    for _ in 0..3 {
        r.round();
        sim.step();
    }
    assert_eq!(requests(&sim), [new]);
}

/// Holders that answer a request alike write one answer between them.
#[test]
fn holders_that_answer_alike_write_one_answer() {
    let sim = Sim::new(64, Faults::NONE);
    let (mut b, mut c) = (Device::new(&sim), Device::new(&sim));
    spoilt_and_gone(&sim, Device::new(&sim), &mut [&mut b, &mut c]);
    let mut r = Device::new(&sim);
    for _ in 0..40 {
        b.round();
        c.round();
        r.round();
        sim.step();
    }
    assert_eq!(r.count(), b.count());
    assert_eq!(covers(&sim), 1);
}

/// A holder whose library is opened again, and so writes under a new id,
/// never answers a standing request again (an archive each time before).
#[test]
fn a_holder_opened_again_never_answers_again() {
    let sim = Sim::new(65, Faults::NONE);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let open = || Library::open(&path, Box::new(ManualClock::new(T0))).unwrap();
    let mut b = Device { lib: open(), sync: FolderTransport::new(sim.device(), Box::new(sim.clock())) };
    spoilt_and_gone(&sim, Device::new(&sim), &mut [&mut b]);
    let mut r = Device::new(&sim);
    for _ in 0..4 {
        r.round();
        sim.step();
    }
    assert_eq!(requests(&sim).len(), 1, "no request");
    // The asker goes away; its request stands.
    drop(r);
    let mut counts = vec![];
    for _ in 0..3 {
        let first = b.lib.device();
        drop(std::mem::replace(&mut b.lib, Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap()));
        b.lib = open();
        assert_ne!(b.lib.device(), first);
        b.sync = FolderTransport::new(sim.device(), Box::new(sim.clock()));
        for _ in 0..30 {
            b.round();
            sim.step();
        }
        counts.push(covers(&sim));
    }
    assert_eq!(counts, [1; 3]);
}

/// A holder starting again with many requests answered stays quick: it
/// loads a few answers' events a round, not all of them (found by review:
/// 5.9 seconds in a round).
#[test]
fn a_holder_starting_again_with_many_requests_answered_stays_quick() {
    let sim = Sim::new(66, Faults::NONE);
    let mut b = Device::new(&sim);
    b.add(if cfg!(debug_assertions) { 5_000 } else { 20_000 });
    let (me, n) = (b.lib.device(), b.count());
    settle(&sim, &mut [&mut b]);
    for _ in 0..100 {
        sim.put(&format!("wanted/{}/{me}-1-{n}-0-{START_MS}.json", uuid::Uuid::new_v4()), b"{}");
    }
    sim.step();
    for _ in 0..300 {
        let before = covers(&sim);
        b.round();
        sim.step();
        if covers(&sim) == before {
            break;
        }
    }
    b.restart(&sim);
    let start = std::time::Instant::now();
    b.round();
    assert!(start.elapsed() < std::time::Duration::from_secs(1), "took {:?}", start.elapsed());
}

/// A clock before 1970 still makes requests the device can read back
/// (found by review: an unreadable name, made again every round).
#[test]
fn a_clock_before_1970_still_makes_one_request() {
    struct Behind(ManualClock);
    impl kata_core::clock::WallClock for Behind {
        fn now_ms(&self) -> i64 {
            self.0.now_ms() - START_MS - 3_600_000
        }
    }
    let sim = Sim::new(67, Faults::NONE);
    spoilt_and_gone(&sim, Device::new(&sim), &mut []);
    let mut r = Device::new(&sim);
    r.sync = FolderTransport::new(sim.device(), Box::new(Behind(sim.clock())));
    for _ in 0..10 {
        r.round();
        sim.step();
    }
    assert_eq!(requests(&sim).len(), 1, "{:?}", requests(&sim));
}

/// A request for more events than an answer loads is answered a part at a
/// time, and its asker asks again for the rest.
#[test]
fn a_request_for_many_events_is_answered_a_part_at_a_time() {
    let sim = Sim::new(68, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(12_000);
    settle(&sim, &mut [&mut a]);
    let segments: Vec<_> = sim.paths().into_iter().filter(|p| p.starts_with("log/")).collect();
    assert_eq!(segments.len(), 1);
    spoil(&sim, &a, &segments[0]);
    let mut r = Device::new(&sim);
    for _ in 0..20 {
        a.round();
        r.round();
        sim.step();
    }
    assert_eq!(r.count(), a.count());
    assert_eq!(covers(&sim), 2, "one answer a part");
}

/// A holder lacking the first events asked for sends everything it holds
/// of a big request, a part at a time (found by review: it stopped after
/// the first part, and the asker could never ask past the gap).
#[test]
fn a_holder_with_a_gap_sends_all_it_holds_of_a_big_request() {
    for gap in [1..=3, 4..=6] {
        let sim = Sim::new(70, Faults::NONE);
        let mut a = Device::new(&sim);
        a.add(12_000);
        a.round();
        sim.step();
        let events = a.lib.events_since(&VersionVector::default()).unwrap();
        let mut b = Device::new(&sim);
        let held: Vec<Event> = events.iter().filter(|e| !gap.contains(&e.id.seq)).cloned().collect();
        for chunk in held.chunks(5_000) {
            b.lib.apply_remote(chunk).unwrap();
        }
        let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
        spoil(&sim, &a, &segment);
        drop(a);
        let mut r = Device::new(&sim);
        for _ in 0..200 {
            b.round();
            r.round();
            sim.step();
        }
        assert_eq!(r.count(), b.count(), "gap {gap:?}: the asker lacks events the holder holds");
    }
}

/// A new request is answered first, however many old requests stand that
/// a restarted holder must check again (found by review: it waited for
/// ever behind them).
#[test]
fn a_new_request_is_answered_before_old_ones() {
    let sim = Sim::new(71, Faults::NONE);
    let mut b = Device::new(&sim);
    b.add(12_000);
    let (me, n) = (b.lib.device(), b.count());
    settle(&sim, &mut [&mut b]);
    for i in 0..30u128 {
        sim.put(&format!("wanted/{}/{me}-2-{n}-0-{START_MS}.json", uuid::Uuid::from_u128(i + 1)), b"{}");
    }
    sim.step();
    for _ in 0..100 {
        b.round();
        sim.step();
    }
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &b, &segment);
    let mut r = Device::new(&sim);
    for round in 0..60 {
        if round % 20 == 0 {
            b.restart(&sim);
        }
        b.round();
        r.round();
        sim.step();
    }
    assert_eq!(r.count(), n, "the new asker was never answered");
}

/// A cover from a newer Kata never stops a request whose cause is gone
/// from being removed (found by review: it stood for good).
#[test]
fn a_newer_cover_never_keeps_a_request_standing() {
    let sim = Sim::new(72, Faults::NONE);
    let mut d = Device::new(&sim);
    d.add(1);
    d.round();
    let id = uuid::Uuid::new_v4();
    let range = Range { writer: DeviceId::random(), first: 1, last: 1 };
    let cover = format::Cover { id, ranges: vec![range], len: 100 };
    let text = String::from_utf8(format::encode_cover(&cover))
        .unwrap()
        .replace("\"kata_sync\":1", "\"kata_sync\":2");
    sim.put(&format::archive_path(id), &[b'x'; 100]);
    sim.put(&format::cover_path(id), text.as_bytes());
    let junk = format!("log/{}/1000-2000-{}.jsonl", DeviceId::random(), 1001 * 40);
    sim.put(&junk, &vec![b'x'; 1001 * 40]);
    sim.step();
    for _ in 0..30 {
        d.round();
        sim.step();
    }
    assert_eq!(requests(&sim).len(), 1, "no request for the junk");
    d.sync.folder().remove(&junk).unwrap();
    for _ in 0..10 {
        d.round();
        sim.step();
    }
    assert_eq!(requests(&sim), Vec::<String>::new());
}

/// A holder finding another archive under its answer's name, not the one
/// it would write, never gives it a cover (found by review: a cover with
/// the wrong length made the answer unusable for good).
#[test]
fn an_archive_already_under_an_answer_s_name_gets_no_cover_unless_it_matches() {
    let sim = Sim::new(73, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(2);
    settle(&sim, &mut [&mut a]);
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    let mut r = Device::new(&sim);
    let range = Range { writer: a.lib.device(), first: 1, last: a.count() as u64 };
    let id = format::answer_id(r.lib.device(), &range, None);
    sim.put(&format::archive_path(id), b"not this answer");
    sim.step();
    for _ in 0..10 {
        a.round();
        r.round();
        sim.step();
    }
    assert!(!sim.paths().contains(&format::cover_path(id)), "a cover for another archive");
}

/// Spoil every segment of 25,001 events from `a`, which `b` holds too,
/// and have a new device ask for them, answered by `a` (their writer) or by
/// `b`. Return the minutes the asker took, and check the answers cost one
/// archive for each part of 10,000 events a segment's request reaches into.
fn big_request(seed: u64, writer_answers: bool) -> usize {
    let sim = Sim::new(seed, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(25_000);
    let mut b = Device::new(&sim);
    settle(&sim, &mut [&mut a, &mut b]);
    let mut parts = 0;
    for segment in sim.paths().into_iter().filter(|p| p.starts_with("log/")) {
        let (dir, file) = segment.trim_start_matches("log/").split_once('/').unwrap();
        let (range, _) = format::parse_segment_name(dir, file).unwrap();
        parts += (range.last - 1) / 10_000 - (range.first - 1) / 10_000 + 1;
        spoil(&sim, &a, &segment);
    }
    let mut holder = if writer_answers { a } else { b };
    let mut r = Device::new(&sim);
    let mut rounds = 0;
    while r.count() < holder.count() {
        assert!(rounds < 60, "the asker holds {} of {} after {rounds} minutes", r.count(), holder.count());
        holder.round();
        r.round();
        sim.step();
        rounds += 1;
    }
    settle(&sim, &mut [&mut holder, &mut r]);
    assert_eq!(covers(&sim) as u64, parts);
    rounds
}

/// A request for many events from a holder that isn't their writer waits
/// for the writer once, not once a part (found by review).
#[test]
fn a_big_request_waits_for_the_writer_once() {
    let minutes = big_request(74, false);
    assert!(minutes < 35, "{minutes} minutes");
}

/// The writer answering a request for many events sends each part once,
/// though its asker asks again for the rest after each.
#[test]
fn a_big_request_from_the_writer_costs_one_answer_a_part() {
    big_request(75, true);
}

/// A writer holding 25,000 events, its segments settled, with a request
/// from a gone asker, asked a minute after `START_MS`, for every event, and
/// `under` put in the folder under that request's second part's answer
/// name (`stuck`: never downloading). Return the writer and the name.
fn stuck_part(sim: &Sim, under: &[u8], stuck: bool) -> (Device, uuid::Uuid) {
    let mut b = Device::new(sim);
    b.add(25_000);
    settle(sim, &mut [&mut b]);
    let (me, n) = (b.lib.device(), b.count() as u64);
    let asker = DeviceId::random();
    let part = Range { writer: me, first: 10_001, last: 20_000 };
    let id = format::answer_id(asker, &part, None);
    if stuck {
        sim.stick(&format::archive_path(id));
    }
    sim.put(&format::archive_path(id), under);
    sim.put(&format!("wanted/{asker}/{me}-1-{n}-0-{}.json", START_MS + 60_000), b"{}");
    sim.step();
    (b, id)
}

/// A part that can't be finished never holds up older requests (found by
/// review: one under an archive that wasn't its answer, or that never
/// downloaded, was taken up first every round and used the round's load).
#[test]
fn a_part_that_can_t_be_finished_never_holds_up_older_requests() {
    for (stuck, both) in [(false, false), (true, false), (false, true)] {
        let sim = Sim::new(76, Faults::NONE);
        let (mut b, id) = stuck_part(&sim, b"not this answer", stuck);
        if both {
            sim.put(&format::archive_path(format::second_id(id)), b"not this answer either");
        }
        let me = b.lib.device();
        let older = DeviceId::random();
        sim.put(&format!("wanted/{older}/{me}-1-5-0-{START_MS}.json"), b"{}");
        sim.step();
        let answer =
            format::cover_path(format::answer_id(older, &Range { writer: me, first: 1, last: 5 }, None));
        for _ in 0..10 {
            b.round();
            sim.step();
        }
        assert!(
            sim.paths().contains(&answer),
            "stuck {stuck}, both {both}: the older request wasn't answered"
        );
        for _ in 0..30 {
            b.round();
            sim.step();
        }
        let stuck_round = median_round(&mut b);
        // Against the same device's rounds once the requests are gone, so
        // the check holds on any machine.
        for path in sim.paths().into_iter().filter(|p| p.starts_with("wanted/")) {
            sim.device().remove(&path).unwrap();
        }
        sim.step();
        b.round();
        let quiet = median_round(&mut b);
        assert!(
            stuck_round < quiet * 4 + std::time::Duration::from_millis(2),
            "stuck {stuck}, both {both}: {stuck_round:?} a round, quiet {quiet:?}"
        );
    }
}

/// An answer's part under a name another archive already holds is sent
/// under a second name, so its asker gets every event (found by review: the
/// part's name never changes between attempts, so it waited for good).
#[test]
fn a_part_whose_name_is_taken_is_sent_under_another() {
    let sim = Sim::new(77, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(12_000);
    settle(&sim, &mut [&mut a]);
    let segments: Vec<String> = sim.paths().into_iter().filter(|p| p.starts_with("log/")).collect();
    assert_eq!(segments.len(), 1);
    spoil(&sim, &a, &segments[0]);
    let mut r = Device::new(&sim);
    let part = Range { writer: a.lib.device(), first: 10_001, last: a.count() as u64 };
    sim.put(&format::archive_path(format::answer_id(r.lib.device(), &part, None)), b"not this answer");
    sim.step();
    for _ in 0..30 {
        a.round();
        r.round();
        sim.step();
    }
    assert_eq!(r.count(), a.count());
}

/// A writer holding `n` events, settled, and the answer a gone asker's
/// request for all of them would get: its id, archive and cover. The
/// request is put in the folder, asked at `START_MS`.
fn a_request_for_all(sim: &Sim, n: usize) -> (Device, uuid::Uuid, Vec<u8>, Vec<u8>) {
    let mut b = Device::new(sim);
    b.add(n);
    settle(sim, &mut [&mut b]);
    let events = b.lib.events_since(&VersionVector::default()).unwrap();
    let range = Range { writer: b.lib.device(), first: 1, last: events.len() as u64 };
    let asker = DeviceId::random();
    let id = format::answer_id(asker, &range, None);
    let (archive, cover) = format::encode_archive(id, vec![range], &events);
    sim.put(&format!("wanted/{asker}/{}-1-{}-0-{START_MS}.json", range.writer, range.last), b"{}");
    (b, id, archive, format::encode_cover(&cover))
}

/// An answer's archive found cut short, still arriving, is waited on, not
/// written again under a second name (found by review: a duplicate of up
/// to 16 MB).
#[test]
fn an_answer_found_cut_short_is_waited_on() {
    let sim = Sim::new(78, Faults::NONE);
    let (mut b, id, archive, _) = a_request_for_all(&sim, 50);
    sim.put(&format::archive_path(id), &archive[..archive.len() / 2]);
    sim.step();
    b.round();
    sim.put(&format::archive_path(id), &archive);
    for _ in 0..5 {
        sim.step();
        b.round();
    }
    let paths = sim.paths();
    assert!(paths.contains(&format::cover_path(id)), "not answered");
    assert!(!paths.contains(&format::archive_path(format::second_id(id))), "written again");
}

/// An answer standing under its first name is the answer, though this
/// device found something else there before (found by review: a duplicate
/// under the second name).
#[test]
fn an_answer_standing_under_its_name_is_not_sent_again() {
    let sim = Sim::new(79, Faults::NONE);
    let (mut b, id, archive, cover) = a_request_for_all(&sim, 50);
    sim.put(&format::archive_path(id), b"not this answer");
    sim.step();
    b.round();
    // Another device sets it right, cover and all.
    sim.put(&format::archive_path(id), &archive);
    sim.put(&format::cover_path(id), &cover);
    for _ in 0..5 {
        sim.step();
        b.round();
    }
    assert!(!sim.paths().contains(&format::archive_path(format::second_id(id))), "sent again");
}

/// Answers waiting on downloads don't use up the round's writes (found by
/// review: four of them held back every other answer for 20 rounds).
#[test]
fn answers_waiting_on_downloads_hold_up_no_others() {
    let sim = Sim::new(80, Faults::NONE);
    let mut b = Device::new(&sim);
    b.add(50);
    settle(&sim, &mut [&mut b]);
    let me = b.lib.device();
    let range = Range { writer: me, first: 1, last: b.count() as u64 };
    let older = DeviceId::random();
    sim.put(&format!("wanted/{older}/{me}-1-{}-0-{START_MS}.json", range.last), b"{}");
    for i in 1..=4 {
        let asker = DeviceId::random();
        let name = format::archive_path(format::answer_id(asker, &range, None));
        sim.stick(&name);
        sim.put(&name, b"never downloads");
        sim.put(&format!("wanted/{asker}/{me}-1-{}-0-{}.json", range.last, START_MS + i), b"{}");
    }
    sim.step();
    b.round();
    sim.step();
    assert!(sim.paths().contains(&format::cover_path(format::answer_id(older, &range, None))));
}

/// A name freed when the archive under it is removed is used again (found by
/// review: judgements of archives gone were kept for the session).
#[test]
fn a_name_freed_is_used_again() {
    let sim = Sim::new(81, Faults::NONE);
    let (mut b, id, _, _) = a_request_for_all(&sim, 50);
    let junk = format::archive_path(id);
    sim.put(&junk, b"not this answer");
    sim.step();
    b.round();
    sim.device().remove(&junk).unwrap();
    for _ in 0..5 {
        sim.step();
        b.round();
    }
    let paths = sim.paths();
    assert!(paths.contains(&format::cover_path(id)), "not answered under its name");
    assert!(!paths.contains(&format::archive_path(format::second_id(id))), "sent under the second name");
}

/// The median time of five rounds on `d`.
fn median_round(d: &mut Device) -> std::time::Duration {
    let mut rounds: Vec<_> = (0..5)
        .map(|_| {
            let start = std::time::Instant::now();
            d.round();
            start.elapsed()
        })
        .collect();
    rounds.sort();
    rounds[2]
}

/// An archive under an answer's name that never downloads is given up on,
/// for the second name, by a device whose sessions are all shorter than its
/// patience.
#[test]
fn a_name_that_never_downloads_is_given_up_across_short_sessions() {
    let sim = Sim::new(83, Faults::NONE);
    let (mut b, id, _, _) = a_request_for_all(&sim, 50);
    let stuck = format::archive_path(id);
    sim.stick(&stuck);
    sim.put(&stuck, b"never downloads");
    for i in 0..60 {
        if i % 5 == 0 {
            b.restart(&sim);
        }
        sim.step();
        b.round();
    }
    assert!(sim.paths().contains(&format::cover_path(format::second_id(id))), "never answered");
}

/// Answers waiting on downloads are capped a round like answers written, so
/// a round's work stays bounded (found by review: 40 waits cost 800 ms a
/// round).
#[test]
fn answers_waiting_on_downloads_are_capped_a_round() {
    let sim = Sim::new(84, Faults::NONE);
    let mut b = Device::new(&sim);
    b.add(50);
    settle(&sim, &mut [&mut b]);
    let me = b.lib.device();
    let range = Range { writer: me, first: 1, last: b.count() as u64 };
    for i in 1..=40 {
        let asker = DeviceId::random();
        let name = format::archive_path(format::answer_id(asker, &range, None));
        sim.stick(&name);
        sim.put(&name, b"never downloads");
        sim.put(&format!("wanted/{asker}/{me}-1-{}-0-{}.json", range.last, START_MS + i), b"{}");
    }
    sim.step();
    let waiting = b.round().waiting;
    assert!(waiting <= 8, "{waiting} answers waited on in one round");
}

/// Requests whose answers wait on downloads go after the others next round,
/// so more of them than a round's cap never hold back an older request.
#[test]
fn requests_held_up_by_downloads_go_last() {
    let sim = Sim::new(85, Faults::NONE);
    let mut b = Device::new(&sim);
    b.add(50);
    settle(&sim, &mut [&mut b]);
    let me = b.lib.device();
    let range = Range { writer: me, first: 1, last: b.count() as u64 };
    let older = DeviceId::random();
    sim.put(&format!("wanted/{older}/{me}-1-{}-0-{START_MS}.json", range.last), b"{}");
    for i in 1..=20 {
        let asker = DeviceId::random();
        let name = format::archive_path(format::answer_id(asker, &range, None));
        sim.stick(&name);
        sim.put(&name, b"never downloads");
        sim.put(&format!("wanted/{asker}/{me}-1-{}-0-{}.json", range.last, START_MS + i), b"{}");
    }
    for _ in 0..3 {
        sim.step();
        b.round();
    }
    sim.step();
    assert!(sim.paths().contains(&format::cover_path(format::answer_id(older, &range, None))));
}

/// A damaged archive claiming the events of very many writers is asked for
/// a bounded number of requests a round, so one file can't make a round
/// write without end (found by review: 15,000 requests in one round from a
/// crafted cover); every range is still asked in time.
#[test]
fn requests_are_made_a_bounded_number_a_round() {
    let sim = Sim::new(61, Faults::NONE);
    // An archive that can't be read, claiming `n` events of fresh writers.
    let junk_claiming = |n: usize| -> Vec<Range> {
        let ranges: Vec<Range> =
            (0..n).map(|_| Range { writer: DeviceId::random(), first: 1, last: 1 }).collect();
        let id = uuid::Uuid::new_v4();
        let junk = vec![b'x'; 1_000_000];
        sim.put(&format::archive_path(id), &junk);
        let cover = format::Cover { id, ranges: ranges.clone(), len: junk.len() as u64 };
        sim.put(&format::cover_path(id), &format::encode_cover(&cover));
        ranges
    };
    junk_claiming(300);
    let mut d = Device::new(&sim);
    d.add(1);
    // The most requests written in one round, and those standing after.
    let rounds = |d: &mut Device, n: usize| {
        let mut most = 0;
        for _ in 0..n {
            let before: HashSet<String> = requests(&sim).into_iter().collect();
            d.round();
            sim.step();
            most = most.max(requests(&sim).into_iter().filter(|r| !before.contains(r)).count());
        }
        (most, requests(&sim).len())
    };
    let (most, standing) = rounds(&mut d, 60);
    assert!(most <= 64, "{most} requests in one round");
    assert_eq!(standing, 300, "not every range was asked");
    // Each request's attempt, by the events it asks for.
    let attempts = || -> HashMap<(DeviceId, u64), u32> {
        requests(&sim)
            .iter()
            .filter_map(|p| p.rsplit('/').next().and_then(format::parse_wanted_name))
            .map(|w| ((w.range.writer, w.range.first), w.attempt))
            .collect()
    };
    // After a gap every request falls due to be asked again at once (found
    // by review: all written again in one round).
    let before = attempts();
    assert_eq!(before.len(), 300, "a request's name couldn't be read");
    // New wants arrive as every request falls due: they share the 64, and
    // those asked again go first (found by review: never tested together).
    let fresh = junk_claiming(100);
    sim.clock().advance(3 * 60 * 60 * 1000);
    let mut most = 0;
    for _ in 0..12 {
        most = most.max(rounds(&mut d, 1).0);
        let now = attempts();
        let still_due = before.iter().any(|(range, was)| now.get(range).is_none_or(|n| n <= was));
        let new_asked = fresh.iter().any(|r| now.contains_key(&(r.writer, r.first)));
        assert!(!(still_due && new_asked), "a new want went before one due to be asked again");
    }
    assert!(most <= 64, "{most} requests asked again in one round");
    assert_eq!(requests(&sim).len(), 400, "a request was lost");
    // Every one, held back by the cap or not, is asked again in time.
    let after = attempts();
    let stuck = before.iter().filter(|(range, was)| after.get(range).is_none_or(|now| now <= was)).count();
    assert_eq!(stuck, 0, "requests never asked again after the gap");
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

/// A request whose answer found both its names taken is answered once
/// one of them leaves the folder, as the format says (found by review: it
/// was given up on until its asker asked again, which a gone asker never
/// does).
#[test]
fn a_request_stuck_on_both_names_is_answered_once_one_leaves() {
    let sim = Sim::new(91, Faults::NONE);
    let (mut b, id, _, _) = a_request_for_all(&sim, 50);
    let (first, second) = (format::archive_path(id), format::archive_path(format::second_id(id)));
    sim.put(&first, b"not this answer");
    sim.put(&second, b"nor this one");
    for _ in 0..5 {
        sim.step();
        b.round();
    }
    assert!(!sim.paths().contains(&format::cover_path(id)), "answered while both names were taken");
    sim.device().remove(&first).unwrap();
    for _ in 0..5 {
        sim.step();
        b.round();
    }
    assert!(sim.paths().contains(&format::cover_path(id)), "not answered once a name was free");
}

/// A request for a writer's first events never hides a longer one from
/// the same event: a holder of only the later events answers the longer
/// one (found by review: the shorter request, which no one could answer,
/// stood in for both, and the later events never arrived).
#[test]
fn a_shorter_request_never_hides_the_rest_of_a_range() {
    let sim = Sim::new(92, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(8);
    a.round();
    sim.step();
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let writer = a.lib.device();
    let n = events.len() as u64;
    // b holds only the later half.
    let mut b = Device::new(&sim);
    b.lib.apply_remote(&events[5..]).unwrap();
    // An archive claiming the first five, damaged, and a's own segment,
    // damaged too: no device holds the first five any more.
    let head = Range { writer, first: 1, last: 5 };
    let id = uuid::Uuid::from_u128(92);
    let (mut archive, cover) = format::encode_archive(id, vec![head], &events[..5]);
    let at = archive.len() - 2;
    archive[at] = b'#';
    sim.put(&format::archive_path(id), &archive);
    sim.put(&format::cover_path(id), &format::encode_cover(&cover));
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    spoil(&sim, &a, &segment);
    drop(a);
    let mut r = Device::new(&sim);
    for _ in 0..200 {
        b.round();
        r.round();
        sim.step();
    }
    let got: Vec<u64> =
        r.lib.events_between(writer, 1, n, usize::MAX).unwrap().iter().map(|e| e.id.seq).collect();
    assert_eq!(got, (6..=n).collect::<Vec<_>>(), "the later events never arrived");
}

/// A clock far ahead takes no request for gone the first time it sees
/// it: a request goes only once this device has also watched it stand a
/// day, so one device's clock can't remove every request as it's made.
/// A request dated far ahead goes the same way (found by review: one a
/// clock 31 days ahead removed at once; one dated ahead never went).
#[test]
fn requests_go_only_once_watched_a_day() {
    struct Ahead(ManualClock);
    impl WallClock for Ahead {
        fn now_ms(&self) -> i64 {
            self.0.now_ms() + 31 * 24 * 3_600_000
        }
    }
    let sim = Sim::new(93, Faults::NONE);
    let now = sim.clock().now_ms();
    let writer = DeviceId::random();
    let fresh = format!("wanted/{}/{writer}-1-10-0-{now}.json", DeviceId::random());
    let ahead = format!("wanted/{}/{writer}-1-10-0-{}.json", DeviceId::random(), now + 60 * 24 * 3_600_000);
    sim.put(&fresh, b"{}");
    sim.put(&ahead, b"{}");
    sim.step();
    let mut fast = Device::new(&sim);
    fast.sync = FolderTransport::new(sim.device(), Box::new(Ahead(sim.clock())));
    every_half_hour(&sim, &mut fast, 3);
    assert!(sim.paths().contains(&fresh), "a clock ahead removed a new request");
    let mut right = Device::new(&sim);
    every_half_hour(&sim, &mut right, 50);
    assert!(!sim.paths().contains(&ahead), "a request dated far ahead never went");
}

/// An answer's archive a device watched stand without its cover for a
/// day, whose cover this round writes, is kept: the survey that found it
/// alone was taken before the answer (found by review: removed, leaving a
/// cover without its archive).
#[test]
fn an_archive_answered_as_it_ages_out_is_kept() {
    let sim = Sim::new(94, Faults::NONE);
    let (mut b, id, _, _) = a_request_for_all(&sim, 50);
    let (archive, cover) = (format::archive_path(id), format::cover_path(id));
    sim.fail(&cover, ErrorKind::TimedOut);
    // The request arrives after the first round; the archive is written
    // in the second and watched from the third, so its day is up at the
    // 52nd, the round its cover is written in.
    every_half_hour(&sim, &mut b, 51);
    assert!(sim.paths().contains(&archive), "removed before its day was up");
    sim.unfail(&cover);
    b.round();
    sim.step();
    let paths = sim.paths();
    assert!(paths.contains(&cover), "not answered");
    assert!(paths.contains(&archive), "the answer's archive was removed");
}

/// A file given up on, its events asked for, counts as skipped, not as
/// waiting for ever: the report says what the round is doing now (found by
/// review: a file that never downloads still counted as downloading).
#[test]
fn a_file_given_up_on_counts_as_skipped() {
    let sim = Sim::new(95, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    sim.stick(&segment);
    sim.step();
    let mut b = Device::new(&sim);
    for round in 0..25 {
        let report = b.round();
        sim.step();
        if round < 19 {
            assert!(report.waiting > 0 && report.skipped == 0, "round {round}: {report:?}");
        } else if round > 20 {
            assert!(report.skipped > 0 && report.waiting == 0, "round {round}: {report:?}");
        }
    }
}

/// A file judged unusable is read again every 20 rounds, so one the
/// provider repairs under the same name and length is taken in this
/// session, with no other device left to answer (decision 33).
#[test]
fn a_repaired_file_is_taken_in_the_same_session() {
    let sim = Sim::new(96, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    let bytes = a.sync.folder().read(&segment, u64::MAX).unwrap();
    sim.damage(&segment, &vec![b'x'; bytes.len()]);
    sim.step();
    let mut b = Device::new(&sim);
    for _ in 0..5 {
        b.round();
        sim.step();
    }
    assert_eq!(b.count(), 0, "a damaged file was taken in");
    sim.damage(&segment, &bytes);
    for _ in 0..25 {
        b.round();
        sim.step();
    }
    assert_eq!(b.count(), a.count(), "the repaired file was never read again");
}

/// A cover judged damaged is read again every 20 rounds, so its archive
/// is taken in once the provider repairs it (decision 33).
#[test]
fn a_repaired_cover_is_read_in_the_same_session() {
    let sim = Sim::new(97, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    let events = a.lib.events_since(&VersionVector::default()).unwrap();
    let range = Range { writer: a.lib.device(), first: 1, last: events.len() as u64 };
    let id = uuid::Uuid::new_v4();
    let (archive, cover) = format::encode_archive(id, vec![range], &events);
    let cover = format::encode_cover(&cover);
    sim.put(&format::archive_path(id), &archive);
    sim.put(&format::cover_path(id), &vec![b'x'; cover.len()]);
    sim.step();
    let mut b = Device::new(&sim);
    for _ in 0..5 {
        b.round();
        sim.step();
    }
    assert_eq!(b.count(), 0, "an archive with a damaged cover was taken in");
    sim.damage(&format::cover_path(id), &cover);
    for _ in 0..25 {
        b.round();
        sim.step();
    }
    assert_eq!(b.count(), events.len(), "the repaired cover was never read again");
}

/// A conflict copy is removed only once its original checks whole: a good
/// copy beside a damaged original stays, so its events are never lost with
/// it when no device is left to answer (decision 34).
#[test]
fn a_copy_of_a_damaged_original_is_kept() {
    let sim = Sim::new(98, Faults::NONE);
    let mut a = Device::new(&sim);
    a.add(3);
    a.round();
    let segment = sim.paths().into_iter().find(|p| p.starts_with("log/")).unwrap();
    let bytes = a.sync.folder().read(&segment, u64::MAX).unwrap();
    let copy = conflict_name(&segment);
    sim.put(&copy, &bytes);
    sim.damage(&segment, &vec![b'x'; bytes.len()]);
    sim.step();
    let mut b = Device::new(&sim);
    for _ in 0..30 {
        b.round();
        sim.step();
    }
    assert!(sim.paths().contains(&copy), "the only good copy was removed");
    // Once the original is put right, the copy goes.
    sim.damage(&segment, &bytes);
    for _ in 0..25 {
        b.round();
        sim.step();
    }
    assert_eq!(b.count(), a.count());
    assert!(!sim.paths().contains(&copy), "a copy of a whole original was kept");
}
