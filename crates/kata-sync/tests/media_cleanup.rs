// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images no card uses (decision 72) through the folder: each device notes
//! once a day the names its cards use, and an image the person removed
//! leaves the folder only once no device has used it for 30 days.

mod sim;

use std::collections::HashMap;

use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_sync::backup::day_of;
use kata_sync::transport::media_use::{MediaUse, removable};
use kata_sync::{FolderTransport, SyncReport, Transport};
use sim::{Faults, START_MS, Sim, SimFolder};

const DAY_MS: i64 = 24 * 3_600_000;

/// A made-up GIF of `n` bytes after its header.
fn gif(n: usize) -> Vec<u8> {
    let mut bytes = b"GIF89a".to_vec();
    bytes.extend(std::iter::repeat_n(7, n));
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

    /// A card whose front shows `stored` (`media/<name>`).
    fn card_showing(&mut self, stored: &str) -> kata_core::ids::CardId {
        let deck = self.lib.create_deck("Pictures", None).unwrap();
        let card = NewCard {
            kind: CardKind::Basic,
            front: format!("![]({stored})"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        };
        self.lib.add_card(deck, card).unwrap()
    }

    /// Lists what no card uses, then removes all of it here.
    fn remove_unused(&mut self) {
        let names: Vec<String> = self.lib.unused_media().unwrap().into_iter().map(|u| u.name).collect();
        self.lib.remove_media(&names).unwrap();
    }

    fn holds(&self, stored: &str) -> bool {
        self.lib.media_path(name(stored)).is_some()
    }
}

fn name(stored: &str) -> &str {
    stored.trim_start_matches("media/")
}

/// Rounds on every device, `n` times, a step apart.
fn rounds(sim: &Sim, devices: &mut [&mut Device], n: usize) {
    for _ in 0..n {
        for d in devices.iter_mut() {
            d.round();
        }
        sim.step();
    }
}

/// An image on a card of A's, synced to B, then taken off the card.
fn image_dropped(sim: &Sim, a: &mut Device, b: &mut Device) -> String {
    let stored = a.lib.add_media(&gif(40)).unwrap();
    let card = a.card_showing(&stored);
    rounds(sim, &mut [a, b], 10);
    assert!(b.holds(&stored), "the image reached B");
    a.lib.edit_card(card, vec![kata_core::event::CardField::Front("No picture".into())]).unwrap();
    rounds(sim, &mut [a, b], 10);
    a.lib.unused_media().unwrap();
    stored
}

fn use_files(sim: &Sim) -> Vec<String> {
    sim.paths().into_iter().filter(|p| p.starts_with("media-use/")).collect()
}

#[test]
fn one_media_use_file_per_install_per_day() {
    let sim = Sim::new(1, Faults::NONE);
    let mut a = Device::new(&sim);
    rounds(&sim, &mut [&mut a], 3);
    let today = use_files(&sim);
    assert_eq!(today.len(), 1, "{today:?}");
    sim.clock().advance(DAY_MS);
    rounds(&sim, &mut [&mut a], 3);
    let tomorrow = use_files(&sim);
    assert_eq!(tomorrow.len(), 1, "yesterday's is removed: {tomorrow:?}");
    assert_ne!(today, tomorrow);
}

#[test]
fn an_image_no_device_used_for_30_days_leaves_the_folder() {
    let sim = Sim::new(2, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let stored = image_dropped(&sim, &mut a, &mut b);
    a.remove_unused();
    rounds(&sim, &mut [&mut a, &mut b], 5);
    assert!(sim.paths().contains(&stored), "still under 30 days");
    // Both keep syncing every few days, each noting what its cards use.
    for _ in 0..4 {
        sim.clock().advance(8 * DAY_MS);
        rounds(&sim, &mut [&mut a, &mut b], 3);
    }
    assert!(!sim.paths().contains(&stored), "{:?}", sim.paths());
}

#[test]
fn nothing_leaves_the_folder_without_remove_pressed() {
    let sim = Sim::new(3, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let stored = image_dropped(&sim, &mut a, &mut b);
    for _ in 0..3 {
        sim.clock().advance(20 * DAY_MS);
        rounds(&sim, &mut [&mut a, &mut b], 3);
    }
    assert!(sim.paths().contains(&stored));
    assert!(a.holds(&stored) && b.holds(&stored));
}

#[test]
fn a_removed_image_never_comes_back() {
    let sim = Sim::new(4, Faults::NONE);
    let (mut a, mut b) = (Device::new(&sim), Device::new(&sim));
    let stored = image_dropped(&sim, &mut a, &mut b);
    a.remove_unused();
    rounds(&sim, &mut [&mut a, &mut b], 5);
    assert!(sim.paths().contains(&stored) && !a.holds(&stored), "removed here, not fetched again");
    // Both keep syncing every few days, each noting what its cards use.
    for _ in 0..4 {
        sim.clock().advance(8 * DAY_MS);
        rounds(&sim, &mut [&mut a, &mut b], 3);
    }
    assert!(b.holds(&stored), "B never removed its own copy");
    assert!(!sim.paths().contains(&stored), "and doesn't give it back to the folder");
}

#[test]
fn an_image_used_on_another_device_not_yet_synced_is_never_removed() {
    let today = day_of(START_MS + 60 * DAY_MS);
    let b = MediaUse { day: day_of(START_MS + 58 * DAY_MS), names: vec!["x.png".into()] };
    let marked = HashMap::from([("x.png".to_owned(), day_of(START_MS))]);
    assert_eq!(removable(&[b], today, &marked), Vec::<String>::new());
}

#[test]
fn a_device_gone_for_30_days_doesnt_hold_images() {
    let today = day_of(START_MS + 60 * DAY_MS);
    let gone = MediaUse { day: day_of(START_MS + 29 * DAY_MS), names: vec!["x.png".into()] };
    let marked = HashMap::from([("x.png".to_owned(), day_of(START_MS))]);
    assert_eq!(removable(&[gone], today, &marked), ["x.png"]);
}

#[test]
fn an_image_unused_under_30_days_stays() {
    let today = day_of(START_MS + 60 * DAY_MS);
    let marked = HashMap::from([("x.png".to_owned(), day_of(START_MS + 31 * DAY_MS))]);
    assert_eq!(removable(&[], today, &marked), Vec::<String>::new());
}
