// SPDX-License-Identifier: AGPL-3.0-or-later
//! Property tests: whatever devices do, and however their events are delivered
//! (in part, out of order, twice), every device ends with the same library.

mod common;

use common::{T0, card};
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, DeckField, EntityRef, Event};
use kata_core::ids::{CardId, CollectionId, DeckId, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use proptest::prelude::*;

const DEVICES: usize = 3;
const FRONTS: [&str; 6] = ["a", "b", "", "{{c1::x}}", "{{c2::y}}", "{{c1::x}} {{c2::y}}"];
const KINDS: [CardKind; 5] =
    [CardKind::Basic, CardKind::Reversed, CardKind::Cloze, CardKind::Typed, CardKind::MultipleChoice];
const GRADES: [Grade; 4] = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];

#[derive(Clone, Debug)]
enum Local {
    CreateDeck,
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
}

fn local() -> impl Strategy<Value = Local> {
    let i = || 0..16usize;
    prop_oneof![
        Just(Local::CreateDeck),
        (i(), 0..KINDS.len(), 0..FRONTS.len()).prop_map(|(deck, kind, front)| Local::AddCard {
            deck,
            kind,
            front
        }),
        (i(), 0..FRONTS.len()).prop_map(|(card, front)| Local::EditFront { card, front }),
        (i(), 0..3usize).prop_map(|(card, back)| Local::EditBack { card, back }),
        (i(), any::<bool>()).prop_map(|(card, on)| Local::Suspend { card, on }),
        (i(), i()).prop_map(|(card, deck)| Local::MoveCard { card, deck }),
        i().prop_map(|card| Local::DeleteCard { card }),
        i().prop_map(|deck| Local::DeleteDeck { deck }),
        (i(), 0..GRADES.len()).prop_map(|(prompt, grade)| Local::Review { prompt, grade }),
        Just(Local::CreateCollection),
        (i(), prop::option::of(i())).prop_map(|(deck, collection)| Local::MoveDeck { deck, collection }),
        (i(), 0..3usize).prop_map(|(deck, name)| Local::RenameDeck { deck, name }),
        i().prop_map(|collection| Local::DeleteCollection { collection }),
    ]
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        6 => (0..DEVICES, local()).prop_map(|(device, op)| Action::Local { device, op }),
        3 => (0..DEVICES, 0..DEVICES, any::<u64>(), 0..64usize, any::<bool>())
            .prop_map(|(from, to, take, rotate, duplicate)| Action::Deliver { from, to, take, rotate, duplicate }),
        1 => (0..DEVICES, -3_600_000..3_600_000i64).prop_map(|(device, ms)| Action::Skew { device, ms }),
    ]
}

struct Device {
    lib: Library,
    clock: ManualClock,
}

impl Device {
    fn decks(&self) -> Vec<DeckId> {
        self.lib.decks().unwrap().into_iter().map(|d| d.id).collect()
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
        }
    }

    fn edit(&mut self, card: usize, field: CardField) {
        let cards = self.cards();
        if !cards.is_empty() {
            self.lib.edit_card(cards[card % cards.len()], vec![field]).unwrap();
        }
    }
}

fn run(actions: &[Action]) -> Vec<Device> {
    let mut devices: Vec<Device> = (0..DEVICES)
        .map(|i| {
            let clock = ManualClock::new(T0 + i64::try_from(i).unwrap() * 17);
            Device { lib: Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock }
        })
        .collect();
    for action in actions {
        match *action {
            Action::Local { device, ref op } => devices[device].act(op),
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
                devices[to].lib.apply_remote(&batch).unwrap();
                if duplicate {
                    devices[to].lib.apply_remote(&batch).unwrap();
                }
            }
            Action::Skew { device, ms } => devices[device].clock.advance(ms),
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
    fn all_devices_converge(actions in prop::collection::vec(action(), 1..60)) {
        let mut devices = run(&actions);
        deliver_everything(&mut devices);
        let first = devices[0].lib.snapshot().unwrap();
        for device in &devices[1..] {
            prop_assert_eq!(&device.lib.snapshot().unwrap(), &first);
        }
    }

    #[test]
    fn rebuild_equals_incremental(actions in prop::collection::vec(action(), 1..60)) {
        let mut devices = run(&actions);
        for device in &mut devices {
            let before = device.lib.snapshot().unwrap();
            device.lib.rebuild_projection().unwrap();
            prop_assert_eq!(device.lib.snapshot().unwrap(), before);
        }
    }
}
