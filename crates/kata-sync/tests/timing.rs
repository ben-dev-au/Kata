// SPDX-License-Identifier: AGPL-3.0-or-later
//! Checks that time rounds. Cargo runs test binaries one after another, so
//! these run apart from the busy parallel suites that made them flaky.

mod sim;

use std::time::{Duration, Instant};

use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_sync::{FolderTransport, Transport};
use sim::{Faults, START_MS, Sim, SimFolder};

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

    fn round(&mut self) {
        self.sync.sync(&mut self.lib).unwrap();
    }

    fn add(&mut self, n: usize) {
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
        self.lib.add_cards(deck, cards).unwrap();
    }
}

/// The median time of `n` rounds on `d`, time moving on a step after each.
fn median_round(sim: &Sim, d: &mut Device, n: usize) -> Duration {
    let mut rounds: Vec<_> = (0..n)
        .map(|_| {
            let start = Instant::now();
            d.round();
            sim.step();
            start.elapsed()
        })
        .collect();
    rounds.sort();
    rounds[n / 2]
}

/// Requests nobody here can answer cost little each round (found by
/// review: over half a second a round with 500 of them).
#[test]
fn requests_nobody_can_answer_cost_little() {
    let sim = Sim::new(42, Faults::NONE);
    let mut b = Device::new(&sim);
    for _ in 0..20 {
        b.add(1000);
    }
    median_round(&sim, &mut b, 5);
    let quiet = median_round(&sim, &mut b, 5);
    for _ in 0..500 {
        let writer = uuid::Uuid::new_v4();
        sim.put(&format!("wanted/{}/{writer}-1-5-0-{START_MS}.json", uuid::Uuid::new_v4()), b"x");
    }
    sim.step();
    // Every round of 30, the 90th percentile, so the rounds where the
    // requests fall due are counted.
    let mut rounds: Vec<_> = (0..30).map(|_| median_round(&sim, &mut b, 1)).collect();
    rounds.sort();
    let slow = rounds[rounds.len() * 9 / 10];
    assert!(slow < quiet * 10 + Duration::from_millis(50), "90th percentile {slow:?}, quiet {quiet:?}");
}
