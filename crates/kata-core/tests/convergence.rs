// SPDX-License-Identifier: AGPL-3.0-or-later
//! Property tests: whatever devices do, and however their events are delivered
//! (in part, out of order, twice), every device ends with the same library.
//! Devices also restart, and have their file replaced by a copy of another
//! device's file (a migration or a restored backup).

mod common;

use common::{T0, card};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use std::collections::HashMap;
use std::path::PathBuf;

use kata_core::clock::{Hlc, MAX_DRIFT_MS, WallClock};
use kata_core::event::{CardField, CollectionField, DeckField, EntityRef, Event, Op, SourceMark};
use kata_core::ids::{CardId, CollectionId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::settings::Setting;
use kata_core::store::{ImportBatch, ImportCard, ImportCollection, ImportReview, Library};
use kata_core::version_vector::VersionVector;
use proptest::prelude::*;

const DEVICES: usize = 3;
const FRONTS: [&str; 6] = ["a", "b", "", "{{c1::x}}", "{{c2::y}}", "{{c1::x}} {{c2::y}}"];
const KINDS: [CardKind; 5] =
    [CardKind::Basic, CardKind::Reversed, CardKind::Cloze, CardKind::Typed, CardKind::MultipleChoice];
const GRADES: [Grade; 4] = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];
/// Assessment date lists, given unsorted and with a repeat: each is kept
/// sorted and once.
/// Settings and values to set them to: two for the same name, so devices
/// disagree, and one of each other kind.
const SETTINGS: [(Setting, &str); 5] = [
    (Setting::DailyMinutes, "15"),
    (Setting::DailyMinutes, "null"),
    (Setting::EasyDays, "[7, 6]"),
    (Setting::Holidays, r#"[{"from": "2027-01-10", "to": "2027-01-12"}]"#),
    (Setting::NewPerDay, "5"),
];
const DATES: [&[&str]; 4] =
    [&[], &["2027-01-10"], &["2027-02-01", "2027-01-10"], &["2027-01-10", "2027-01-10"]];

#[derive(Clone, Debug)]
enum Local {
    CreateDeck,
    /// Undoes a review this device holds, made here or elsewhere.
    Retract {
        review: usize,
    },
    AddCard {
        deck: usize,
        kind: usize,
        front: usize,
    },
    EditFront {
        card: usize,
        front: usize,
    },
    EditBack {
        card: usize,
        back: usize,
    },
    EditKind {
        card: usize,
        kind: usize,
    },
    Suspend {
        card: usize,
        on: bool,
    },
    MoveCard {
        card: usize,
        deck: usize,
    },
    DeleteCard {
        card: usize,
    },
    DeleteDeck {
        deck: usize,
    },
    Review {
        prompt: usize,
        grade: usize,
    },
    CreateCollection,
    /// Moves a deck into a collection, or out of any when `collection` is `None`.
    MoveDeck {
        deck: usize,
        collection: Option<usize>,
    },
    RenameDeck {
        deck: usize,
        name: usize,
    },
    DeleteCollection {
        collection: usize,
    },
    /// Sets a deck's assessment dates to one of `DATES`' lists.
    Assess {
        deck: usize,
        dates: usize,
    },
    MarkDeckNice {
        deck: usize,
        on: bool,
    },
    /// Puts a deck inside another, or at the top when `parent` is `None`.
    Nest {
        deck: usize,
        parent: Option<usize>,
    },
    ArchiveDeck {
        deck: usize,
        on: bool,
    },
    ArchiveCollection {
        collection: usize,
        on: bool,
    },
    MarkNice {
        card: usize,
        on: bool,
    },
    /// Sets one of `SETTINGS`.
    Set {
        setting: usize,
    },
    /// Imports one card from a file: source `g<source>` at `version`, with
    /// `answers` answers (some dated after now), matched to this device's
    /// card from that source if it has one.
    Import {
        source: usize,
        version: i64,
        answers: usize,
        take: bool,
    },
}

#[derive(Clone, Debug)]
enum Action {
    Local {
        device: usize,
        op: Local,
    },
    /// Sends the events picked by `take` (bit i keeps the i-th event, mod 64),
    /// rotated by `rotate`, and sends them again if `duplicate`.
    Deliver {
        from: usize,
        to: usize,
        take: u64,
        rotate: usize,
        duplicate: bool,
    },
    Skew {
        device: usize,
        ms: i64,
    },
    /// Closes and reopens the library, which then writes under a new id.
    Restart {
        device: usize,
    },
    /// Replaces `to`'s file with a copy of `from`'s. Anything `to` hadn't
    /// sent anywhere is gone, as when a user restores another copy.
    Copy {
        from: usize,
        to: usize,
    },
}

fn local() -> impl Strategy<Value = Local> {
    let i = || 0..16usize;
    // Card changes and reviews are weighted up: they are the busiest merge paths.
    prop_oneof![
        1 => Just(Local::CreateDeck),
        3 => (i(), 0..KINDS.len(), 0..FRONTS.len())
            .prop_map(|(deck, kind, front)| Local::AddCard { deck, kind, front }),
        3 => (i(), 0..FRONTS.len()).prop_map(|(card, front)| Local::EditFront { card, front }),
        1 => (i(), 0..3usize).prop_map(|(card, back)| Local::EditBack { card, back }),
        1 => (i(), 0..KINDS.len()).prop_map(|(card, kind)| Local::EditKind { card, kind }),
        1 => (i(), any::<bool>()).prop_map(|(card, on)| Local::Suspend { card, on }),
        1 => (i(), i()).prop_map(|(card, deck)| Local::MoveCard { card, deck }),
        1 => i().prop_map(|card| Local::DeleteCard { card }),
        1 => i().prop_map(|deck| Local::DeleteDeck { deck }),
        4 => (i(), 0..GRADES.len()).prop_map(|(prompt, grade)| Local::Review { prompt, grade }),
        2 => i().prop_map(|review| Local::Retract { review }),
        1 => Just(Local::CreateCollection),
        1 => (i(), prop::option::of(i())).prop_map(|(deck, collection)| Local::MoveDeck { deck, collection }),
        1 => (i(), 0..3usize).prop_map(|(deck, name)| Local::RenameDeck { deck, name }),
        1 => i().prop_map(|collection| Local::DeleteCollection { collection }),
        1 => (i(), 0..DATES.len()).prop_map(|(deck, dates)| Local::Assess { deck, dates }),
        1 => (i(), any::<bool>()).prop_map(|(deck, on)| Local::MarkDeckNice { deck, on }),
        2 => (i(), prop::option::of(i())).prop_map(|(deck, parent)| Local::Nest { deck, parent }),
        1 => (i(), any::<bool>()).prop_map(|(deck, on)| Local::ArchiveDeck { deck, on }),
        1 => (i(), any::<bool>()).prop_map(|(collection, on)| Local::ArchiveCollection { collection, on }),
        1 => (i(), any::<bool>()).prop_map(|(card, on)| Local::MarkNice { card, on }),
        2 => (0..SETTINGS.len()).prop_map(|setting| Local::Set { setting }),
        2 => (0..3usize, 1..4i64, 0..5usize, any::<bool>())
            .prop_map(|(source, version, answers, take)| Local::Import { source, version, answers, take }),
    ]
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        6 => (0..DEVICES, local()).prop_map(|(device, op)| Action::Local { device, op }),
        3 => (0..DEVICES, 0..DEVICES, any::<u64>(), 0..64usize, any::<bool>())
            .prop_map(|(from, to, take, rotate, duplicate)| Action::Deliver { from, to, take, rotate, duplicate }),
        1 => (0..DEVICES, -3_600_000..3_600_000i64).prop_map(|(device, ms)| Action::Skew { device, ms }),
        1 => (0..DEVICES).prop_map(|device| Action::Restart { device }),
        1 => (0..DEVICES, 0..DEVICES).prop_map(|(from, to)| Action::Copy { from, to }),
    ]
}

struct Device {
    lib: Library,
    clock: ManualClock,
    dir: tempfile::TempDir,
    path: PathBuf,
    files: usize,
    /// The furthest this device's clock may legitimately have reached: its
    /// wall clock plus the drift allowance, at the latest of the moments it
    /// made or received events.
    ceiling: i64,
}

impl Device {
    fn new(clock: ManualClock) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("0.kata");
        let lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        Device { lib, ceiling: clock.now_ms() + MAX_DRIFT_MS, clock, dir, path, files: 0 }
    }

    /// Closes the library, so its file is complete on disk, then runs `f`.
    fn closed<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let placeholder = Library::open_in_memory(Box::new(self.clock.clone())).unwrap();
        drop(std::mem::replace(&mut self.lib, placeholder));
        let result = f(self);
        self.lib = Library::open(&self.path, Box::new(self.clock.clone())).unwrap();
        result
    }

    fn raise_ceiling(&mut self) {
        self.ceiling = self.ceiling.max(self.clock.now_ms() + MAX_DRIFT_MS);
    }

    fn decks(&self) -> Vec<DeckId> {
        self.lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.id).collect()
    }

    fn collections(&self) -> Vec<CollectionId> {
        self.lib.collections().unwrap().into_iter().map(|c| c.id).collect()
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

    fn all_events(&self) -> Vec<Event> {
        self.lib.events_since(&VersionVector::default()).unwrap()
    }

    /// Puts decks inside decks and archives, as [`Device::act`] does the rest.
    fn organise(&mut self, op: &Local) {
        let pick = |n: usize, len: usize| (len > 0).then(|| n % len);
        match *op {
            Local::Nest { deck, parent } => {
                let decks = self.decks();
                let target = match parent {
                    None => Some(None),
                    Some(p) => pick(p, decks.len()).map(|j| Some(decks[j])),
                };
                if let (Some(i), Some(target)) = (pick(deck, decks.len()), target) {
                    self.lib.set_deck(decks[i], vec![DeckField::Parent(target)]).unwrap();
                }
            }
            Local::ArchiveDeck { deck, on } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    self.lib.set_deck(decks[i], vec![DeckField::Archived(on)]).unwrap();
                }
            }
            Local::ArchiveCollection { collection, on } => {
                let collections = self.collections();
                if let Some(i) = pick(collection, collections.len()) {
                    self.lib.set_collection(collections[i], vec![CollectionField::Archived(on)]).unwrap();
                }
            }
            _ => unreachable!("not an organising action"),
        }
    }

    /// Does one local action. An index picks among what this device can see
    /// now; with nothing to pick, the action is skipped.
    fn act(&mut self, op: &Local) {
        let pick = |n: usize, len: usize| (len > 0).then(|| n % len);
        self.clock.advance(1_000);
        match *op {
            Local::CreateDeck => {
                self.lib.create_deck("deck", None).unwrap();
            }
            Local::AddCard { deck, kind, front } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    self.lib.add_card(decks[i], card(KINDS[kind], FRONTS[front])).unwrap();
                }
            }
            Local::EditFront { card, front } => self.edit(card, CardField::Front(FRONTS[front].into())),
            Local::EditBack { card, back } => self.edit(card, CardField::Back(back.to_string())),
            Local::EditKind { card, kind } => self.edit(card, CardField::Kind(KINDS[kind])),
            Local::Suspend { card, on } => self.edit(card, CardField::Suspended(on)),
            Local::MoveCard { card, deck } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    self.edit(card, CardField::Deck(decks[i]));
                }
            }
            Local::DeleteCard { card } => {
                let cards = self.cards();
                if let Some(i) = pick(card, cards.len()) {
                    self.lib.delete(EntityRef::Card(cards[i])).unwrap();
                }
            }
            Local::DeleteDeck { deck } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    self.lib.delete(EntityRef::Deck(decks[i])).unwrap();
                }
            }
            Local::Review { prompt, grade } => {
                let prompts = self.prompts();
                if let Some(i) = pick(prompt, prompts.len()) {
                    self.lib.review(prompts[i], GRADES[grade], StudyMode::Flip, 1_000).unwrap();
                }
            }
            Local::Retract { review } => {
                let reviews: Vec<_> = self
                    .all_events()
                    .into_iter()
                    .filter(|e| matches!(e.op, Op::Review(_)))
                    .map(|e| e.id)
                    .collect();
                if let Some(i) = pick(review, reviews.len()) {
                    self.lib.retract(reviews[i]).unwrap();
                }
            }
            Local::CreateCollection => {
                self.lib.create_collection("collection").unwrap();
            }
            Local::MoveDeck { deck, collection } => {
                let (decks, collections) = (self.decks(), self.collections());
                let target = match collection {
                    None => Some(None),
                    Some(c) => pick(c, collections.len()).map(|j| Some(collections[j])),
                };
                if let (Some(i), Some(target)) = (pick(deck, decks.len()), target) {
                    self.lib.set_deck(decks[i], vec![DeckField::Collection(target)]).unwrap();
                }
            }
            Local::RenameDeck { deck, name } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    self.lib.set_deck(decks[i], vec![DeckField::Name(format!("deck {name}"))]).unwrap();
                }
            }
            Local::DeleteCollection { collection } => {
                let collections = self.collections();
                if let Some(i) = pick(collection, collections.len()) {
                    self.lib.delete(EntityRef::Collection(collections[i])).unwrap();
                }
            }
            Local::Assess { deck, dates } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    let list = DATES[dates].iter().map(|d| (*d).to_owned()).collect();
                    self.lib.set_deck(decks[i], vec![DeckField::Assessments(list)]).unwrap();
                }
            }
            Local::MarkDeckNice { deck, on } => {
                let decks = self.decks();
                if let Some(i) = pick(deck, decks.len()) {
                    self.lib.set_deck(decks[i], vec![DeckField::Nice(on)]).unwrap();
                }
            }
            Local::Nest { .. } | Local::ArchiveDeck { .. } | Local::ArchiveCollection { .. } => {
                self.organise(op);
            }
            Local::MarkNice { card, on } => self.edit(card, CardField::Nice(on)),
            Local::Import { source, version, answers, take } => self.import(source, version, answers, take),
            Local::Set { setting } => {
                let (setting, value) = SETTINGS[setting];
                self.lib.set_setting(setting, value).unwrap();
            }
        }
    }

    fn import(&mut self, source: usize, version: i64, answers: usize, take: bool) {
        let id = format!("anki:g{source}");
        let state = self.lib.sources("anki:").unwrap().remove(&id);
        let collection = state
            .as_ref()
            .and_then(|s| s.collection)
            .filter(|c| self.collections().contains(c))
            .map_or_else(|| ImportCollection::New("File".into()), ImportCollection::Existing);
        // The file's answers sit at fixed times, so a later version repeats
        // the earlier ones; the last of them is after the import began.
        let now = self.clock.now_ms();
        let reviews = (0..answers)
            .map(|i| ImportReview {
                key: PromptKey::Front,
                grade: GRADES[i % GRADES.len()],
                at_ms: T0 + (i64::try_from(i).unwrap() - 3) * 600_000 + version * 60_000,
                duration_ms: 1_000,
            })
            .collect();
        let card = ImportCard {
            matched: state.map(|s| s.card),
            take_fields: take,
            keep_edits: false,
            deck: vec!["File".into(), ["a", "b"][source % 2].into()],
            here: Vec::new(),
            new: kata_core::model::NewCard {
                kind: CardKind::Basic,
                front: format!("v{version}"),
                back: String::new(),
                extra: String::new(),
                tags: Vec::new(),
            },
            source: Some(SourceMark { id, version }),
            added: Some(T0 - version * 86_400_000),
            suspended: false,
            reviews,
        };
        self.lib.import_batch(&ImportBatch { collection, cards: vec![card], started_ms: now }).unwrap();
    }

    fn edit(&mut self, card: usize, field: CardField) {
        let cards = self.cards();
        if !cards.is_empty() {
            self.lib.edit_card(cards[card % cards.len()], vec![field]).unwrap();
        }
    }
}

/// The entity an event changes, as raw bytes. A review changes its card; a
/// retraction changes no entity, so it stands alone, keyed by its review.
#[allow(clippy::match_same_arms, reason = "the arms bind ids of different types")]
fn target(op: &Op) -> Vec<u8> {
    let id = match op {
        Op::Retract { review } => {
            let mut key = review.device.as_uuid().as_bytes().to_vec();
            key.extend(review.seq.to_be_bytes());
            return key;
        }
        Op::SetCollection { id, .. } => id.as_uuid(),
        Op::SetDeck { id, .. } => id.as_uuid(),
        Op::SetCard { id, .. } => id.as_uuid(),
        Op::Delete { target: EntityRef::Collection(id), .. } => id.as_uuid(),
        Op::Delete { target: EntityRef::Deck(id), .. } => id.as_uuid(),
        Op::Delete { target: EntityRef::Card(id), .. } => id.as_uuid(),
        Op::Review(review) => review.prompt.card.as_uuid(),
        Op::Setting { name, .. } => return format!("setting {name}").into_bytes(),
    };
    id.as_bytes().to_vec()
}

/// Intent, not just agreement. An event a device makes is:
/// - ordered after every change to the same entity the device already held,
///   whatever its wall clock says, or the change would silently lose;
/// - no further ahead than the device's own ceiling or that entity's latest
///   reading, so a fast clock on one entity can't carry the device's other
///   changes ahead of later changes made elsewhere.
fn assert_clock_rules(device: &Device, before: &[Event]) {
    let mut latest: HashMap<Vec<u8>, Hlc> = HashMap::new();
    for event in before {
        let entry = latest.entry(target(&event.op)).or_insert(event.hlc);
        *entry = (*entry).max(event.hlc);
    }
    let held: std::collections::HashSet<_> = before.iter().map(|e| e.id).collect();
    for event in device.all_events().iter().filter(|e| !held.contains(&e.id)) {
        let seen = latest.get(&target(&event.op));
        if let Some(seen) = seen {
            assert!(event.hlc > *seen, "{:?} was made after seeing {seen:?}", event.hlc);
        }
        let allowed = seen.map_or(device.ceiling, |seen| device.ceiling.max(seen.wall_ms));
        assert!(event.hlc.wall_ms <= allowed, "{:?} is past the ceiling {allowed}", event.hlc);
    }
}

fn run(actions: &[Action]) -> Vec<Device> {
    let mut devices: Vec<Device> =
        (0..DEVICES).map(|i| Device::new(ManualClock::new(T0 + i64::try_from(i).unwrap() * 17))).collect();
    // A shared starting library, so card actions and reviews have targets.
    let deck = devices[0].lib.create_deck("shared", None).unwrap();
    let start =
        vec![card(CardKind::Basic, "a"), card(CardKind::Reversed, "b"), card(CardKind::Cloze, FRONTS[5])];
    devices[0].lib.add_cards(deck, start).unwrap();
    let shared = devices[0].all_events();
    for device in &mut devices[1..] {
        device.lib.apply_remote(&shared).unwrap();
    }
    for action in actions {
        match *action {
            Action::Local { device, ref op } => {
                let before = devices[device].all_events();
                devices[device].act(op);
                devices[device].raise_ceiling();
                assert_clock_rules(&devices[device], &before);
            }
            Action::Deliver { from, to, take, rotate, duplicate } => {
                let mut batch: Vec<Event> = devices[from]
                    .all_events()
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| take & (1 << (i % 64)) != 0)
                    .map(|(_, e)| e)
                    .collect();
                if !batch.is_empty() {
                    let by = rotate % batch.len();
                    batch.rotate_left(by);
                }
                devices[to].raise_ceiling();
                devices[to].lib.apply_remote(&batch).unwrap();
                if duplicate {
                    devices[to].lib.apply_remote(&batch).unwrap();
                }
            }
            Action::Skew { device, ms } => devices[device].clock.advance(ms),
            Action::Restart { device } => devices[device].closed(|_| ()),
            Action::Copy { from, to } => {
                if from != to {
                    let source = devices[from].closed(|d| (d.path.clone(), d.ceiling));
                    let target = &mut devices[to];
                    target.closed(|d| {
                        d.files += 1;
                        d.path = d.dir.path().join(format!("{}.kata", d.files));
                        std::fs::copy(&source.0, &d.path).unwrap();
                        // The copy carries the source's clock.
                        d.ceiling = d.ceiling.max(source.1);
                    });
                }
            }
        }
    }
    devices
}

fn deliver_everything(devices: &mut [Device]) {
    for _ in 0..2 {
        for from in 0..DEVICES {
            let batch = devices[from].all_events();
            for device in devices.iter_mut() {
                device.lib.apply_remote(&batch).unwrap();
            }
        }
    }
}

proptest! {
    #[test]
    fn all_devices_converge(actions in prop::collection::vec(action(), 1..80)) {
        let mut devices = run(&actions);
        deliver_everything(&mut devices);
        let first = devices[0].lib.snapshot().unwrap();
        for device in &devices[1..] {
            prop_assert_eq!(&device.lib.snapshot().unwrap(), &first);
        }
    }

    #[test]
    fn rebuild_equals_incremental(actions in prop::collection::vec(action(), 1..80)) {
        let mut devices = run(&actions);
        for device in &mut devices {
            let before = device.lib.snapshot().unwrap();
            device.lib.rebuild_projection().unwrap();
            prop_assert_eq!(device.lib.snapshot().unwrap(), before);
        }
    }
}
