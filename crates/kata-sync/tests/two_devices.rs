// SPDX-License-Identifier: AGPL-3.0-or-later
//! Devices keeping in step through a shared folder that misbehaves.

mod sim;

use kata_core::clock::ManualClock;
use kata_core::event::{CardField, Event};
use kata_core::ids::{DeviceId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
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
            sync: FolderTransport::new(sim.device()),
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
    let first = b.round();
    assert!(first.skipped > 0 && first.applied == 0, "{first:?}");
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
    sim.put(&format::segment_path(&part), &format::encode_segment(&part, &events[1..3]));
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
    let mut moved = Device { lib: a.lib, sync: FolderTransport::new(new.device()) };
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
    let junk: Vec<(String, Vec<u8>)> = vec![
        (format::segment_path(&range), format::encode_segment(&range, &forged)),
        ("log/not-a-writer/1-1.jsonl".into(), b"x".to_vec()),
        (format!("log/{writer}/1-1.jsonl"), b"{\"kata_sync\":1}\n".to_vec()),
        (format!("log/{writer}/2-2.jsonl"), vec![b'x'; 65 * 1024 * 1024]),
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
