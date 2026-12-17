// SPDX-License-Identifier: AGPL-3.0-or-later
//! The long random run: devices change their libraries and sync through a
//! folder that misbehaves, with clocks up to a day apart; they restart
//! (writing under a new id), are copied to new devices, and are retired for
//! good once they have published, so the others must get their events from
//! the folder alone. Compaction runs at low thresholds, so merges and twins
//! are common. Once the folder calms down and every device has synced until
//! nothing changes, every device holds the same library and every event any
//! device made, a new device gets them all from the folder alone, every
//! backup restores, and the folder holds nothing outside the sync format's
//! layout. Images and text files added on any device reach every device,
//! and a new one.

mod sim;

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use kata_core::clock::{ManualClock, WallClock};
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, EntityRef};
use kata_core::ids::{CardId, DeckId, EventId, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::folder::Folder;
use kata_sync::format;
use kata_sync::transport::Thresholds;
use kata_sync::{FolderTransport, SyncError, Transport};
use proptest::prelude::*;
use sim::{Faults, Sim, SimFolder};

const FRONTS: [&str; 4] = ["a", "b", "{{c1::x}}", "{{c1::x}} {{c2::y}}"];
const KINDS: [CardKind; 3] = [CardKind::Basic, CardKind::Reversed, CardKind::Cloze];
const GRADES: [Grade; 4] = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];
/// How many different images the run adds: a PNG with 0 to 3 bytes after its
/// end, or one of as many text files (a field too long for a card).
const IMAGES: usize = 4;
/// The most devices at once, counting copies.
const MAX_DEVICES: usize = 6;
const DAY_MS: i64 = 86_400_000;
/// Low, so the run compacts and merges often.
const THRESHOLDS: Thresholds = Thresholds { segments: 12, small_archives: 3 };

#[derive(Clone, Debug)]
enum Step {
    Add {
        device: usize,
        kind: usize,
        front: usize,
    },
    Edit {
        device: usize,
        card: usize,
        front: usize,
    },
    Delete {
        device: usize,
        card: usize,
    },
    Review {
        device: usize,
        prompt: usize,
        grade: usize,
    },
    /// Make a deck, so there are decks to put inside others.
    NewDeck {
        device: usize,
    },
    /// Put a deck inside another, or at the top when `parent` is `None`.
    Nest {
        device: usize,
        deck: usize,
        parent: Option<usize>,
    },
    Archive {
        device: usize,
        deck: usize,
        on: bool,
    },
    /// Add an image, as a card's picture would be, or (for `which` past the
    /// images) a text file, as an imported field too long for a card is.
    Image {
        device: usize,
        which: usize,
    },
    Sync {
        device: usize,
    },
    /// Move the folder (and every clock) on a minute.
    Tick,
    /// Close the app and open it again: the library writes under a new id,
    /// and the transport remembers nothing.
    Restart {
        device: usize,
    },
    /// Copy one device's library to a new device.
    Copy {
        from: usize,
    },
    /// Sync a device until it has published all it holds, then retire it
    /// for good.
    Retire {
        device: usize,
    },
}

fn step() -> impl Strategy<Value = Step> {
    let d = || 0..MAX_DEVICES;
    let i = || 0..64usize;
    prop_oneof![
        3 => (d(), 0..KINDS.len(), 0..FRONTS.len()).prop_map(|(device, kind, front)| Step::Add { device, kind, front }),
        2 => (d(), i(), 0..FRONTS.len()).prop_map(|(device, card, front)| Step::Edit { device, card, front }),
        1 => (d(), i()).prop_map(|(device, card)| Step::Delete { device, card }),
        3 => (d(), i(), 0..GRADES.len()).prop_map(|(device, prompt, grade)| Step::Review { device, prompt, grade }),
        1 => (d(), 0..2 * IMAGES).prop_map(|(device, which)| Step::Image { device, which }),
        1 => d().prop_map(|device| Step::NewDeck { device }),
        2 => (d(), i(), prop::option::of(i())).prop_map(|(device, deck, parent)| Step::Nest { device, deck, parent }),
        1 => (d(), i(), any::<bool>()).prop_map(|(device, deck, on)| Step::Archive { device, deck, on }),
        6 => d().prop_map(|device| Step::Sync { device }),
        4 => Just(Step::Tick),
        1 => d().prop_map(|device| Step::Restart { device }),
        1 => d().prop_map(|from| Step::Copy { from }),
        1 => d().prop_map(|device| Step::Retire { device }),
    ]
}

/// A device's own clock: the shared one, set some way off.
#[derive(Clone)]
struct Offset {
    shared: ManualClock,
    by: i64,
}

impl WallClock for Offset {
    fn now_ms(&self) -> i64 {
        self.shared.now_ms() + self.by
    }
}

struct Device {
    lib: Library,
    sync: FolderTransport<SimFolder>,
    clock: Offset,
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl Device {
    fn new(sim: &Sim, by: i64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.kata");
        Self::at(sim, dir, path, by)
    }

    fn at(sim: &Sim, dir: tempfile::TempDir, path: PathBuf, by: i64) -> Self {
        let clock = Offset { shared: sim.clock(), by };
        let lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        let sync = FolderTransport::new(sim.device(), Box::new(clock.clone())).with_thresholds(THRESHOLDS);
        Self { lib, sync, clock, _dir: dir, path }
    }

    fn restart(&mut self, sim: &Sim) {
        let placeholder = Library::open_in_memory(Box::new(self.clock.clone())).unwrap();
        drop(std::mem::replace(&mut self.lib, placeholder));
        self.lib = Library::open(&self.path, Box::new(self.clock.clone())).unwrap();
        self.sync =
            FolderTransport::new(sim.device(), Box::new(self.clock.clone())).with_thresholds(THRESHOLDS);
    }

    /// A new device holding a copy of this one's library, its clock the same.
    fn copy(&mut self, sim: &Sim) -> Self {
        let placeholder = Library::open_in_memory(Box::new(self.clock.clone())).unwrap();
        drop(std::mem::replace(&mut self.lib, placeholder));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.kata");
        std::fs::copy(&self.path, &path).unwrap();
        self.lib = Library::open(&self.path, Box::new(self.clock.clone())).unwrap();
        Self::at(sim, dir, path, self.clock.by)
    }

    fn decks(&self) -> Vec<DeckId> {
        self.lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.id).collect()
    }

    fn cards(&self) -> Vec<CardId> {
        let mut cards = Vec::new();
        for deck in self.decks() {
            cards.extend(self.lib.cards_page(deck, None, u32::MAX).unwrap().into_iter().map(|c| c.id));
        }
        cards
    }

    fn prompts(&self) -> Vec<PromptRef> {
        let mut prompts = Vec::new();
        for id in self.cards() {
            let detail = self.lib.card(id).unwrap().unwrap();
            prompts.extend(detail.prompts.into_iter().map(|(key, _)| PromptRef { card: id, key }));
        }
        prompts
    }

    fn held(&self) -> HashSet<EventId> {
        self.lib.events_since(&VersionVector::default()).unwrap().into_iter().map(|e| e.id).collect()
    }

    fn media(&self) -> BTreeSet<String> {
        self.lib.media_names().unwrap().into_iter().collect()
    }

    /// The events this session has made.
    fn made(&self) -> Vec<EventId> {
        self.lib
            .events_between(self.lib.device(), 1, u64::MAX, usize::MAX)
            .unwrap()
            .into_iter()
            .map(|e| e.id)
            .collect()
    }
}

/// Image `which`: the smallest PNG, with `which` bytes after its end.
fn image(which: usize) -> Vec<u8> {
    let mut bytes = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
        0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
        0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
        0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    bytes.resize(bytes.len() + which, 0);
    bytes
}

fn new_card(kind: usize, front: usize) -> NewCard {
    NewCard {
        kind: KINDS[kind],
        front: FRONTS[front].into(),
        back: "A".into(),
        extra: String::new(),
        tags: vec![],
    }
}

/// Run a round on `d`, and say whether it did anything that more rounds
/// may build on.
fn busy_round(d: &mut Device) -> bool {
    match d.sync.sync(&mut d.lib) {
        Ok(r) => r.applied > 0 || r.published > 0 || r.waiting > 0 || r.compacted > 0,
        // Rounds in quick succession can see `format.json` half-written
        // often enough to report it damaged; it reads whole a step later.
        Err(SyncError::Damaged { file, .. }) if file == "format.json" => true,
        Err(e) => panic!("sync failed: {e}"),
    }
}

/// Adds image `which` (or, past the images, a text file) on a new card, as
/// only a file some card uses travels; in its extra field, which no step
/// rewrites. Returns the file's name.
fn add_image(d: &mut Device, which: usize) -> String {
    let stored = if which < IMAGES {
        d.lib.add_media(&image(which)).unwrap()
    } else {
        d.lib.add_text(&format!("made-up long field {which}\n").repeat(1_000)).unwrap()
    };
    let deck = match d.decks().first() {
        Some(&deck) => deck,
        None => d.lib.create_deck("Pictures", None).unwrap(),
    };
    let card = NewCard {
        kind: CardKind::Basic,
        front: "Picture".into(),
        back: "A".into(),
        extra: format!("![]({stored})"),
        tags: vec![],
    };
    d.lib.add_card(deck, card).unwrap();
    stored.trim_start_matches("media/").to_owned()
}

/// Whether `path` is one of the sync format's files, or a provider's
/// conflict copy of one.
fn in_layout(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["format.json"] => true,
        ["log", writer, file] => format::parse_segment_name(writer, file).is_some(),
        ["archive", file] => format::parse_archive_name(file).is_some(),
        ["wanted", requester, file] => {
            format::parse_writer(requester).is_some() && format::parse_wanted_name(file).is_some()
        }
        ["media", file] => kata_core::store::media::is_media_name(file),
        ["media-use" | "media-remove", file] => {
            std::path::Path::new(file).extension().is_some_and(|e| e == "json")
        }
        ["backups", file] => {
            let day = file.strip_suffix(".jsonl.gz").map(|f| f.strip_suffix(" partial").unwrap_or(f));
            let day = day.map(|f| f.strip_suffix(" fresh").unwrap_or(f));
            day.is_some_and(|day| day.len() == 10 && day.as_bytes()[4] == b'-')
        }
        _ => false,
    }
}

/// Whether `path` is a provider's conflict copy of a file in the layout,
/// whether or not the original is still there.
fn is_conflict_copy(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let Some((stem, ext)) = name.split_once('.') else { return false };
    let Some(original) = stem.strip_suffix(" 2") else { return false };
    in_layout(&format!("{dir}/{original}.{ext}"))
        || (dir.is_empty() && in_layout(&format!("{original}.{ext}")))
}

/// Run `steps` through a rough folder, check every device ends the same,
/// and return the paths the folder ended with.
fn run(seed: u64, offsets: &[i64], steps: &[Step]) -> BTreeSet<String> {
    // Every id from the seed too, so a saved case replays exactly.
    kata_core::ids::seed_ids(seed);
    let sim = Sim::new(seed, Faults::ROUGH);
    let mut devices: Vec<Device> = offsets.iter().map(|&by| Device::new(&sim, by)).collect();
    let deck = devices[0].lib.create_deck("Shared", None).unwrap();
    devices[0].lib.add_cards(deck, (0..3).map(|i| new_card(i, i)).collect()).unwrap();
    let mut made: HashSet<EventId> = HashSet::new();
    let mut images: BTreeSet<String> = BTreeSet::new();
    for step in steps {
        let n = devices.len();
        match *step {
            Step::Add { device, kind, front } => {
                let d = &mut devices[device % n];
                if let Some(&deck) = d.decks().first() {
                    d.lib.add_card(deck, new_card(kind, front)).unwrap();
                }
            }
            Step::Edit { device, card, front } => {
                let d = &mut devices[device % n];
                let cards = d.cards();
                if !cards.is_empty() {
                    d.lib
                        .edit_card(cards[card % cards.len()], vec![CardField::Front(FRONTS[front].into())])
                        .unwrap();
                }
            }
            Step::NewDeck { device } => {
                let d = &mut devices[device % n];
                d.lib.create_deck("Topic", None).unwrap();
            }
            Step::Nest { device, deck, parent } => {
                let d = &mut devices[device % n];
                let decks = d.decks();
                if !decks.is_empty() {
                    let parent = parent.map(|p| decks[p % decks.len()]);
                    d.lib.set_deck(decks[deck % decks.len()], vec![DeckField::Parent(parent)]).unwrap();
                }
            }
            Step::Archive { device, deck, on } => {
                let d = &mut devices[device % n];
                let decks = d.decks();
                if !decks.is_empty() {
                    d.lib.set_deck(decks[deck % decks.len()], vec![DeckField::Archived(on)]).unwrap();
                }
            }
            Step::Delete { device, card } => {
                let d = &mut devices[device % n];
                let cards = d.cards();
                // Keep a few, so later steps have cards to work on.
                if cards.len() > 3 {
                    d.lib.delete(EntityRef::Card(cards[card % cards.len()])).unwrap();
                }
            }
            Step::Review { device, prompt, grade } => {
                let d = &mut devices[device % n];
                let prompts = d.prompts();
                if !prompts.is_empty() {
                    d.lib
                        .review(prompts[prompt % prompts.len()], GRADES[grade], StudyMode::Flip, 1_000)
                        .unwrap();
                }
            }
            Step::Image { device, which } => {
                images.insert(add_image(&mut devices[device % n], which));
            }
            Step::Sync { device } => {
                busy_round(&mut devices[device % n]);
            }
            Step::Tick => sim.step(),
            Step::Restart { device } => {
                made.extend(devices[device % n].made());
                devices[device % n].restart(&sim);
            }
            Step::Copy { from } => {
                if n < MAX_DEVICES {
                    made.extend(devices[from % n].made());
                    let copy = devices[from % n].copy(&sim);
                    devices.push(copy);
                }
            }
            Step::Retire { device } => {
                // Its events now live only in the folder and in devices
                // that took them in. One that doesn't settle stays.
                if n > 2 && settle_alone(&sim, &mut devices[device % n]) {
                    made.extend(devices.remove(device % n).made());
                }
            }
        }
    }
    for d in &devices {
        made.extend(d.made());
    }
    check_layout(&sim);

    settle_and_check(&sim, &mut devices, &made, &images);
    sim.paths()
}

/// Every path in the folder is Kata's, or a provider's copy of one.
fn check_layout(sim: &Sim) {
    let paths = sim.paths();
    let stray: Vec<_> = paths.iter().filter(|p| !in_layout(p) && !is_conflict_copy(p)).collect();
    assert!(stray.is_empty(), "outside the layout: {stray:?}");
}

/// Calm the folder, settle every device, and check they all hold the same
/// library and every event made, as does the folder alone and each backup.
fn settle_and_check(sim: &Sim, devices: &mut [Device], made: &HashSet<EventId>, images: &BTreeSet<String>) {
    sim.calm();
    let mut settled = false;
    for _ in 0..1000 {
        let quiet = sim.quiet();
        let mut any = false;
        for d in devices.iter_mut() {
            any |= busy_round(d);
        }
        if !any && quiet {
            settled = true;
            break;
        }
        sim.step();
    }
    assert!(settled, "still busy after 1000 calm rounds");
    check_layout(sim);
    let first = devices[0].lib.snapshot().unwrap();
    for (i, d) in devices.iter().enumerate() {
        assert_eq!(d.lib.snapshot().unwrap(), first, "device {i} differs");
        let held = d.held();
        let missing = made.iter().filter(|id| !held.contains(id)).count();
        assert_eq!(missing, 0, "device {i} lacks {missing} events");
        assert_eq!(&d.media(), images, "device {i}'s images");
    }
    // The folder alone holds every event: a new device gets them all.
    let mut fresh = Device::new(sim, 0);
    assert!(settle_alone(sim, &mut fresh), "a new device never settled");
    let held = fresh.held();
    let missing = made.iter().filter(|id| !held.contains(id)).count();
    assert_eq!(missing, 0, "the folder lacks {missing} events");
    assert_eq!(&fresh.media(), images, "the folder's images");
    backups_restore(sim, &devices[0].held());
}

/// Sync `d` alone until it has nothing left to do and the folder is quiet;
/// say whether it got there.
fn settle_alone(sim: &Sim, d: &mut Device) -> bool {
    for _ in 0..300 {
        let busy = busy_round(d);
        let quiet = sim.quiet();
        sim.step();
        if !busy && quiet {
            return true;
        }
    }
    false
}

/// Every backup in the folder imports as a library, holding only events
/// the devices hold.
fn backups_restore(sim: &Sim, held: &HashSet<EventId>) {
    let folder = sim.device();
    for path in sim.paths().into_iter().filter(|p| p.starts_with("backups/")) {
        let mut bytes = folder.read(&path, u64::MAX);
        for _ in 0..20 {
            if bytes.is_ok() {
                break;
            }
            let _ = folder.request(&path);
            sim.step();
            bytes = folder.read(&path, u64::MAX);
        }
        let bytes = bytes.unwrap_or_else(|e| panic!("{path} never read: {e}"));
        let dir = tempfile::tempdir().unwrap();
        let restored = Library::import_export(
            &dir.path().join("restored.kata"),
            Box::new(ManualClock::new(0)),
            &mut kata_sync::backup::reader(&bytes[..]),
        )
        .unwrap_or_else(|e| panic!("{path} doesn't restore: {e}"));
        let stray = restored.events_since(&VersionVector::default()).unwrap();
        assert!(stray.iter().all(|e| held.contains(&e.id)), "{path} holds events no device holds");
    }
}

/// `PROPTEST_CASES` if set; otherwise 64, or 8 in a debug build, where a
/// case takes some seconds.
fn cases() -> u32 {
    if std::env::var_os("PROPTEST_CASES").is_some() {
        ProptestConfig::default().cases
    } else if cfg!(debug_assertions) {
        8
    } else {
        64
    }
}

/// A case replays exactly, so a saved one still shows the failure it was
/// saved for: the same files, the same bytes in them, and so the same
/// faults drawn (found by review: random writer ids reordered them).
#[test]
fn a_case_replays_the_same_folder() {
    let steps: Vec<Step> = (0..80)
        .map(|i| match i % 5 {
            0 => Step::Add { device: i, kind: i % KINDS.len(), front: i % FRONTS.len() },
            1 | 3 => Step::Sync { device: i },
            2 => Step::Tick,
            _ => Step::Restart { device: i },
        })
        .collect();
    let offsets = [0, 60_000, -60_000];
    let first = run(7, &offsets, &steps);
    assert_eq!(run(7, &offsets, &steps), first);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

    #[test]
    fn devices_converge_through_a_rough_folder(
        seed in any::<u64>(),
        offsets in prop::collection::vec(-DAY_MS..DAY_MS, 2..=4),
        steps in prop::collection::vec(step(), 200..2000),
    ) {
        run(seed, &offsets, &steps);
    }
}
