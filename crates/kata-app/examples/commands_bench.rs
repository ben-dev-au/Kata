// SPDX-License-Identifier: AGPL-3.0-or-later
//! Times the app's commands on a made-up library of 35,000 cards in 40
//! decks, 5,000 of them reviewed, on a file on this disk. Exits 1 if a
//! budget is missed. Run with `cargo run --release -p kata-app --example
//! commands_bench`.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use kata_app::commands;
use kata_core::clock::ManualClock;
use kata_core::ids::PromptRef;
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::store::Library;

const T0: i64 = 1_764_800_000_000;
const CARDS: usize = 35_000;
const DECKS: usize = 40;
const REVIEWED: usize = 5_000;
const RUNS: usize = 50;
/// The Rust side of `decks`, answer serialised as it crosses to the webview.
const DECKS_BUDGET: Duration = Duration::from_millis(5);

fn card(n: usize) -> NewCard {
    NewCard {
        kind: if n.is_multiple_of(7) { CardKind::Cloze } else { CardKind::Basic },
        front: if n.is_multiple_of(7) {
            format!("Term {n} is {{{{c1::meaning {n}}}}}")
        } else {
            format!("Question {n}?")
        },
        back: format!("Answer {n}"),
        extra: String::new(),
        tags: vec![],
    }
}

fn median(mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[RUNS / 2]
}

fn main() -> ExitCode {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = Library::open(&dir.path().join("library.kata"), Box::new(clock.clone())).unwrap();
    let per_deck = CARDS / DECKS;
    let mut reviewed = 0;
    for d in 0..DECKS {
        let deck = lib.create_deck(&format!("Deck {d}"), None).unwrap();
        let ids = lib.add_cards(deck, (0..per_deck).map(|i| card(d * per_deck + i)).collect()).unwrap();
        for id in ids.into_iter().take(REVIEWED / DECKS) {
            let detail = lib.card(id).unwrap().unwrap();
            lib.review(PromptRef { card: id, key: detail.prompts[0].0 }, Grade::Good, StudyMode::Flip, 4_000)
                .unwrap();
            reviewed += 1;
        }
    }
    clock.set(T0 + 30 * DAY_MS);
    let took = median(|| {
        let decks = commands::decks(&lib).unwrap();
        std::hint::black_box(serde_json::to_vec(&decks).unwrap());
    });
    println!("library: {CARDS} cards in {DECKS} decks, {reviewed} reviewed");
    let ok = took <= DECKS_BUDGET;
    println!(
        "decks, serialised          {:>7.3} ms   budget {:>5.1} ms   {}",
        took.as_secs_f64() * 1e3,
        DECKS_BUDGET.as_secs_f64() * 1e3,
        if ok { "ok" } else { "MISSED" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
