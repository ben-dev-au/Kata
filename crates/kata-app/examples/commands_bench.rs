// SPDX-License-Identifier: AGPL-3.0-or-later
//! Times the app's commands on a made-up library of 35,000 cards in 40
//! decks, 5,000 of them reviewed, on a file on this disk, each answer
//! serialised as it crosses to the webview. Each budget is the core's own
//! plus 1 ms. Exits 1 if a budget is missed. Run with `cargo run --release -p kata-app --example
//! commands_bench`.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kata_app::commands::{self, BrowseInput, CardEdit, DayInput, PromptInput, ScopeInput, StudyInput};
use kata_app::state::Shared;
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::ids::PromptRef;
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::store::{Ask, CardState, Library};

const T0: i64 = 1_764_800_000_000;
const CARDS: usize = 35_000;
const DECKS: usize = 40;
const REVIEWED: usize = 5_000;
const RUNS: usize = 50;
/// Prompts read for the queueing runs: one for each answer, and to spare.
const QUEUED: u32 = 100;

struct Gate {
    missed: bool,
}

impl Gate {
    fn check(&mut self, what: &str, took: Duration, budget_ms: f64) {
        let ms = took.as_secs_f64() * 1e3;
        let ok = ms <= budget_ms;
        self.missed |= !ok;
        println!(
            "{what:<32} {ms:>7.3} ms   budget {budget_ms:>5.1} ms   {}",
            if ok { "ok" } else { "MISSED" }
        );
    }
}

fn serialised<T: serde::Serialize>(value: T) {
    std::hint::black_box(serde_json::to_vec(&value).unwrap());
}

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
    println!("library: {CARDS} cards in {DECKS} decks, {reviewed} reviewed");
    let mut gate = Gate { missed: false };
    let day = T0 + 30 * DAY_MS - 3_600_000;
    let sydney = DayInput { zone: "Australia/Sydney".into(), now: day };
    gate.check("decks", median(|| serialised(commands::decks(&lib, &sydney).unwrap())), 6.0);

    let all = BrowseInput { text: String::new(), state: None, deck: None, own: false, drafts: false };
    let due = BrowseInput { state: Some(CardState::Due), ..all.clone() };
    let search = BrowseInput { text: "question 12".into(), ..all.clone() };
    let first = commands::browse(&lib, all.clone(), None, 100).unwrap();
    gate.check(
        "browse, first page",
        median(|| serialised(commands::browse(&lib, all.clone(), None, 100).unwrap())),
        31.0,
    );
    gate.check(
        "browse, due, first page",
        median(|| serialised(commands::browse(&lib, due.clone(), None, 100).unwrap())),
        31.0,
    );
    gate.check(
        "browse, search",
        median(|| serialised(commands::browse(&lib, search.clone(), None, 100).unwrap())),
        31.0,
    );
    let last = first.total.unwrap_or(0).saturating_sub(100);
    gate.check(
        "browse_at, the last page",
        median(|| serialised(commands::browse_at(&lib, all.clone(), last, 100).unwrap())),
        31.0,
    );
    gate.check(
        "browse, next page",
        median(|| serialised(commands::browse(&lib, all.clone(), first.next.as_deref(), 100).unwrap())),
        4.0,
    );
    let id = first.rows[0].id.to_string();
    gate.check("card", median(|| serialised(commands::card(&lib, &id).unwrap())), 4.0);

    let deck = lib.decks(&Day::utc(0)).unwrap()[0].id.to_string();
    let mut n = 0;
    gate.check(
        "rename_deck",
        median(|| {
            n += 1;
            commands::rename_deck(&mut lib, &deck, &format!("Deck renamed {n}")).unwrap();
        }),
        6.0,
    );
    gate.check(
        "create_deck",
        median(|| {
            n += 1;
            serialised(commands::create_deck(&mut lib, &format!("New deck {n}"), None).unwrap());
        }),
        6.0,
    );
    // An answer and the page after it, as a session asks them: each run
    // answers a different card, as the one answered leaves the session.
    let flip = StudyInput {
        scope: ScopeInput::All,
        mode: StudyMode::Flip,
        day: DayInput { zone: "Australia/Sydney".into(), now: day },
        cards: None,
        ask: Ask::Today,
        holding: vec![],
    };
    gate.check(
        "review then study",
        median(|| {
            clock.advance(1_000);
            let page = commands::study(&lib, &flip, None, 20).unwrap();
            let asked = page.prompts[0].view.prompt;
            let prompt = PromptInput { card: asked.card.to_string(), key: asked.key.to_string() };
            serialised(commands::review(&mut lib, &prompt, Grade::Good, StudyMode::Flip, 4_000).unwrap());
            serialised(commands::study(&lib, &flip, None, 20).unwrap());
        }),
        20.0,
    );
    queueing(&mut gate, lib, &clock, &flip);
    if gate.missed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Queueing returns before the write (decision 78): the writer is busy with
/// the answers before, as when answering fast.
fn queueing(gate: &mut Gate, lib: Library, clock: &ManualClock, flip: &StudyInput) {
    // Queueing returns before the write (decision 78): the writer is busy
    // with the answers before, as when answering fast.
    let page = commands::study(&lib, flip, None, QUEUED).unwrap();
    let card = page.prompts[0].view.prompt.card.to_string();
    let seen = commands::card_for_edit(&lib, &card).unwrap().unwrap().seen;
    let shared = Arc::new(Shared::with_clock(Box::new(clock.clone())));
    shared.opener().finish(Ok(lib));
    let mut n = 0;
    let mut asked = page.prompts.iter().map(|p| p.view.prompt);
    gate.check(
        "queue an answer",
        median(|| {
            let p = asked.next().unwrap();
            let prompt = PromptInput { card: p.card.to_string(), key: p.key.to_string() };
            serialised(shared.review_later(&prompt, Grade::Good, StudyMode::Flip, 4_000).unwrap());
        }),
        1.0,
    );
    gate.check(
        "queue an edit",
        median(|| {
            n += 1;
            let edit = CardEdit {
                deck: None,
                kind: None,
                front: Some(format!("Edited {n}")),
                back: None,
                extra: None,
                choices: None,
                nice: None,
                tags: None,
            };
            serialised(shared.edit_card_later(&card, "bench", &seen, edit).unwrap());
        }),
        1.0,
    );
    shared.drain();
}
