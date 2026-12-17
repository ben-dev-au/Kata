// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images travelling through the folder's `media/`, checked against their
//! names, through a folder that misbehaves as providers do.

mod sim;

use std::path::Path;

use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_sync::{FolderTransport, SyncReport, Transport};
use sim::{Faults, Sim, SimFolder, conflict_name};

/// The smallest valid PNG, and a second image: the same with one more byte
/// at the end, which decoders ignore.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
    0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn other_png() -> Vec<u8> {
    let mut bytes = PNG.to_vec();
    bytes.push(0);
    bytes
}

struct Device {
    lib: Library,
    sync: FolderTransport<SimFolder>,
    _dir: tempfile::TempDir,
}

impl Device {
    fn new(sim: &Sim) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("library.kata"), Box::new(sim.clock())).unwrap();
        Self { lib, sync: FolderTransport::new(sim.device(), Box::new(sim.clock())), _dir: dir }
    }

    fn round(&mut self) -> SyncReport {
        self.sync.sync(&mut self.lib).unwrap()
    }

    /// A card showing `stored` (`media/<name>`): only a file some card
    /// uses travels.
    fn show(&mut self, stored: &str) {
        let deck = self.lib.create_deck("Pictures", None).unwrap();
        let card = NewCard {
            kind: CardKind::Basic,
            front: format!("![]({stored})"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        };
        self.lib.add_card(deck, card).unwrap();
    }

    fn holds(&self, name: &str, bytes: &[u8]) -> bool {
        self.lib.media_path(name).is_some_and(|p| std::fs::read(p).unwrap() == bytes)
    }
}

/// The file name of a stored path, `media/<name>`.
fn file(stored: &str) -> &str {
    Path::new(stored).file_name().unwrap().to_str().unwrap()
}

/// Sync both devices and move time on, at most `rounds` times, until `done`.
fn until(sim: &Sim, a: &mut Device, b: &mut Device, rounds: usize, done: impl Fn(&Device, &Device) -> bool) {
    for _ in 0..rounds {
        a.round();
        b.round();
        if done(a, b) {
            return;
        }
        sim.step();
    }
    panic!("not done after {rounds} rounds");
}

#[test]
fn an_image_on_one_device_reaches_the_other() {
    let sim = Sim::new(1, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let one = a.lib.add_media(PNG).unwrap();
    a.show(&one);
    let two = b.lib.add_media(&other_png()).unwrap();
    b.show(&two);
    until(&sim, &mut a, &mut b, 20, |a, b| a.holds(file(&two), &other_png()) && b.holds(file(&one), PNG));
    assert!(sim.paths().contains(&one) && sim.paths().contains(&two), "{:?}", sim.paths());
    // Nothing more to send or take: the next rounds write nothing.
    let before = sim.paths();
    for _ in 0..3 {
        sim.step();
        a.round();
        b.round();
    }
    assert_eq!(sim.paths(), before);
}

#[test]
fn text_files_sync_like_images() {
    let sim = Sim::new(1, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let text = "a long made-up field, é 字\n".repeat(20_000);
    let kept = a.lib.add_text(&text).unwrap();
    a.show(&kept);
    let image = b.lib.add_media(PNG).unwrap();
    b.show(&image);
    until(&sim, &mut a, &mut b, 20, |a, b| {
        b.holds(file(&kept), text.as_bytes()) && a.holds(file(&image), PNG)
    });
    assert!(sim.paths().contains(&kept), "{:?}", sim.paths());
}

#[test]
fn a_text_file_that_doesnt_match_its_name_is_not_taken() {
    let sim = Sim::new(2, Faults::NONE);
    let mut a = Device::new(&sim);
    let kept = a.lib.add_text("the right words").unwrap();
    a.show(&kept);
    a.round();
    sim.damage(&kept, b"other words");
    let mut b = Device::new(&sim);
    for _ in 0..3 {
        b.round();
        sim.step();
    }
    assert_eq!(b.lib.media_names().unwrap(), Vec::<String>::new(), "never taken");
}

#[test]
fn a_damaged_copy_is_skipped_and_kept() {
    let sim = Sim::new(2, Faults::NONE);
    let mut a = Device::new(&sim);
    let stored = a.lib.add_media(PNG).unwrap();
    a.show(&stored);
    a.round();
    // The folder's copy loses its end; the device that wrote it keeps its own.
    sim.damage(&stored, &PNG[..20]);
    let mut b = Device::new(&sim);
    let mut skipped = false;
    for _ in 0..10 {
        sim.step();
        a.round();
        skipped |= b.round().skipped > 0;
    }
    assert!(skipped, "the damaged copy is reported");
    assert_eq!(b.lib.media_names().unwrap(), Vec::<String>::new(), "never taken");
    assert!(sim.paths().contains(&stored), "never deleted: left for the person");
    assert!(a.holds(file(&stored), PNG));
}

#[test]
fn a_half_written_file_is_not_taken() {
    let faults = Faults { half_written: 1.0, ..Faults::NONE };
    let sim = Sim::new(3, faults);
    let mut a = Device::new(&sim);
    // The folder is set up first, so only the image arrives half-written.
    a.round();
    let mut b = Device::new(&sim);
    sim.step();
    b.round();
    let stored = a.lib.add_media(PNG).unwrap();
    a.show(&stored);
    a.round();
    sim.step();
    // Seen half-written for this step: waited on, not taken.
    let report = b.round();
    assert_eq!(b.lib.media_names().unwrap(), Vec::<String>::new());
    assert!(report.waiting > 0, "{report:?}");
    sim.step();
    b.round();
    assert!(b.holds(file(&stored), PNG));
}

#[test]
fn media_follows_the_providers_rules() {
    let faults = Faults { placeholder: 1.0, ..Faults::NONE };
    let sim = Sim::new(4, faults);
    let mut a = Device::new(&sim);
    let stored = a.lib.add_media(PNG).unwrap();
    a.show(&stored);
    // A provider's conflict copy and a stranger's file sit beside it.
    sim.put(&conflict_name(&stored), PNG);
    sim.put("media/notes.txt", b"not an image");
    let mut b = Device::new(&sim);
    // Placeholders: asked for, waited on, then taken.
    until(&sim, &mut a, &mut b, 20, |_, b| b.holds(file(&stored), PNG));
    for _ in 0..3 {
        sim.step();
        a.round();
        b.round();
    }
    assert_eq!(b.lib.media_names().unwrap(), vec![file(&stored).to_owned()], "only exact names are taken");
    let paths = sim.paths();
    assert!(paths.contains(&conflict_name(&stored)) && paths.contains("media/notes.txt"), "neither removed");
}

#[test]
fn a_folder_whose_format_is_unread_gets_no_images() {
    let sim = Sim::new(5, Faults::NONE);
    sim.put("format.json", b"not yet whole");
    let mut a = Device::new(&sim);
    let stored = a.lib.add_media(PNG).unwrap();
    a.show(&stored);
    // Still reading: an image waiting in the folder could be taken, but
    // nothing is written until the format is known.
    let _ = a.sync.sync(&mut a.lib);
    sim.step();
    assert!(!sim.paths().contains(&stored), "{:?}", sim.paths());
}
