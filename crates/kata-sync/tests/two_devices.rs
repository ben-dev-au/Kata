// SPDX-License-Identifier: AGPL-3.0-or-later
//! Devices keeping in step through a shared folder that misbehaves.

mod sim;

use std::io::ErrorKind;

use kata_core::clock::ManualClock;
use kata_core::event::{CardField, Event};
use kata_core::ids::{DeviceId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::folder::Folder;
use kata_sync::format::{self, Range};
use kata_sync::{FolderTransport, SyncError, SyncReport, Transport};
use sim::{Faults, Sim, SimFolder, conflict_name};

const T0: i64 = 1_764_800_000_000;

struct Device {
    lib: Library,
    sync: FolderTransport<SimFolder>,
}

impl Device {
    fn new(sim: &Sim) -> Self {
        Self {
            lib: Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap(),
            sync: FolderTransport::new(sim.device(), Box::new(ManualClock::new(T0))),
        }
    }

    fn round(&mut self) -> SyncReport {
        self.sync.sync(&mut self.lib).unwrap()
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

/// Sync every device and move time on until a whole round changes nothing.
fn settle(sim: &Sim, devices: &mut [&mut Device]) {
    for _ in 0..200 {
        // Quiet before the round: everything sent has arrived, so a round
        // that then does nothing means the devices are in step.
        let quiet = sim.quiet();
        let mut any = false;
        for d in devices.iter_mut() {
            any |= busy(&d.round());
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
    let mut moved =
        Device { lib: a.lib, sync: FolderTransport::new(new.device(), Box::new(ManualClock::new(T0))) };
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
    settle(&sim, &mut [&mut a, &mut b]);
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
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    b.add(1);
    settle(&sim, &mut [&mut a, &mut b]);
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
    assert!(matches!(last, Some(Err(SyncError::Damaged(ref path))) if path == "format.json"), "{last:?}");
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

/// Junk under a writer's own folder, claiming events the writer hasn't
/// made yet, never keeps them from other devices.
#[test]
fn junk_claiming_a_writer_s_events_never_hides_them() {
    let sim = Sim::new(12, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    sim.put(&format!("log/{}/1-1000-32000.jsonl", a.lib.device()), &vec![b'x'; 32_000]);
    a.add(5);
    settle(&sim, &mut [&mut a, &mut b]);
    same(&a, &b);
    a.add(1);
    settle(&sim, &mut [&mut a, &mut b]);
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
    assert!(matches!(&outcome, Some(SyncError::Damaged(p)) if p == "format.json"), "{outcome:?}");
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
    for _ in 0..3 {
        let _ = b.sync.sync(&mut b.lib);
    }
    for _ in 0..6 {
        sim.step();
        let _ = b.sync.sync(&mut b.lib);
    }
    same(&a, &b);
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
