// SPDX-License-Identifier: AGPL-3.0-or-later
//! The performance gate: a made-up library of 35,000 cards, timed against the
//! budgets in the roadmap. Exits 1 if any budget is missed.
//!
//! Run with `cargo run --release -p kata-core --example bench`.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kata_core::clock::{ManualClock, WallClock as _};
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, EntityRef, SourceMark};
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::settings::Setting;
use kata_core::store::{
    Ask, ImportBatch, ImportCard, ImportCollection, ImportReview, Library, Scope, StudyQuery,
};

const CARDS: usize = 35_000;
const DECKS: usize = 50;
const REVIEWED: usize = 5_000;
const RUNS: usize = 200;
const T0: i64 = 1_764_800_000_000;
/// The time zone days are read in: one with clock changes.
const ZONE: &str = "Australia/Sydney";
const HOUR: i64 = 3_600_000;
const GRADES: [Grade; 4] = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];

struct Gate {
    missed: bool,
}

impl Gate {
    fn check(&mut self, what: &str, took: Duration, budget_ms: f64) {
        let ms = took.as_secs_f64() * 1_000.0;
        let ok = ms <= budget_ms;
        self.missed |= !ok;
        println!(
            "{:<34} {:>10.3} ms   budget {:>7.1} ms   {}",
            what,
            ms,
            budget_ms,
            if ok { "ok" } else { "MISSED" }
        );
    }
}

/// The median of `RUNS` timed calls.
fn median(f: impl FnMut()) -> Duration {
    median_of(RUNS, f)
}

/// The median of `runs` timed calls.
fn median_of(runs: usize, mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[runs / 2]
}

/// Made-up content: numbered questions, every fifth card reversed, every
/// seventh a cloze, every eleventh with a code block.
fn made_up(n: usize) -> NewCard {
    let (kind, front) = if n.is_multiple_of(7) {
        (CardKind::Cloze, format!("Term {n} means {{{{c1::meaning {n}}}}} and {{{{c2::use {n}}}}}"))
    } else if n.is_multiple_of(5) {
        (CardKind::Reversed, format!("Word {n}"))
    } else if n.is_multiple_of(11) {
        (CardKind::Basic, format!("What does this print?\n\n```rust\nprintln!(\"{{}}\", {n} * 2);\n```"))
    } else {
        (CardKind::Basic, format!("Question number {n}?"))
    };
    NewCard {
        kind,
        front,
        back: format!("Answer {n}"),
        extra: String::new(),
        tags: vec![format!("t{}", n % 9)],
    }
}

fn build(path: &Path, clock: &ManualClock, gate: &mut Gate) -> Vec<DeckId> {
    let mut lib = Library::open(path, Box::new(clock.clone())).unwrap();
    let start = Instant::now();
    let decks: Vec<DeckId> =
        (0..DECKS).map(|d| lib.create_deck(&format!("Deck {d}"), None).unwrap()).collect();
    let per_deck = CARDS / DECKS;
    for (d, deck) in decks.iter().enumerate() {
        lib.add_cards(*deck, (0..per_deck).map(|i| made_up(d * per_deck + i)).collect()).unwrap();
    }
    gate.check("building 35,000 cards", start.elapsed(), 2_000.0);

    // 1 to 8 reviews for each of 5,000 cards, spread over two months.
    let start = Instant::now();
    let mut reviews = 0;
    let cards: Vec<Vec<CardId>> = decks
        .iter()
        .map(|deck| lib.cards_page(*deck, None, u32::MAX).unwrap().into_iter().map(|c| c.id).collect())
        .collect();
    for n in 0..REVIEWED {
        let card = lib.card(cards[n % DECKS][n / DECKS]).unwrap().unwrap();
        let prompt = PromptRef { card: card.id, key: card.prompts[0].0 };
        for r in 0..=(n % 8) {
            clock.set(T0 + i64::try_from(r).unwrap() * 7 * DAY_MS + i64::try_from(n).unwrap() * 1_000);
            lib.review(prompt, GRADES[(n + r) % 4], StudyMode::Flip, 4_000).unwrap();
            reviews += 1;
        }
    }
    println!(
        "{:<34} {:>10.0} ms   ({reviews} reviews, not budgeted)",
        "adding reviews",
        start.elapsed().as_secs_f64() * 1e3
    );
    decks
}

/// Today's view with over 10,000 due: 6,000 more cards answered once, two
/// decks with an assessment coming (one within days) and one nice to learn.
fn today_view(lib: &mut Library, clock: &ManualClock, decks: &[DeckId], day_start: i64, gate: &mut Gate) {
    for (n, deck) in decks.iter().enumerate() {
        let page = lib.cards_page(*deck, None, u32::MAX).unwrap();
        for (i, card) in page.iter().skip(REVIEWED / DECKS).take(6_000 / DECKS).enumerate() {
            clock.set(T0 + i64::try_from(n * 1_000 + i).unwrap() * 1_000);
            let key = lib.card(card.id).unwrap().unwrap().prompts[0].0;
            lib.review(PromptRef { card: card.id, key }, Grade::Good, StudyMode::Flip, 4_000).unwrap();
        }
    }
    // As the app asks: the day worked out from the zone's name on each read.
    let day = || Day::in_zone(ZONE, day_start + 9 * 3_600_000).unwrap();
    // Dates counted from the zone's own today.
    let today = day().date();
    let date = |days: i64| today.add_days(days).unwrap().to_string();
    clock.set(day_start + 9 * 3_600_000);
    lib.set_deck(decks[2], vec![DeckField::Assessments(vec![date(3)])]).unwrap();
    lib.set_deck(decks[5], vec![DeckField::Assessments(vec![date(20)])]).unwrap();
    lib.set_deck(decks[9], vec![DeckField::Nice(true)]).unwrap();
    let due: u32 = lib.decks(&Day::utc(day_start)).unwrap().iter().map(|d| d.due).sum();
    println!("{:<34} {due} prompts due", "today's view");
    gate.check("today() no limit", median(|| assert_ne!(lib.today(&day()).unwrap().offered.len(), 0)), 5.0);
    lib.set_setting(Setting::DailyMinutes, "60").unwrap();
    gate.check("today() 60 minutes", median(|| assert_ne!(lib.today(&day()).unwrap().offered.len(), 0)), 5.0);
    let days = lib.catching_up(&day()).unwrap().expect("due work waits");
    println!("{:<34} {days} days to catch up", "");
    // Read on its own after today's counts (decision 107): it reads the
    // offer again, asks about prompts spread through all that is due, and
    // follows the days ahead. It measured 5.6 to 6.0 ms here; 7 ms leaves
    // room for run-to-run noise and still catches a slower estimate.
    gate.check(
        "catching_up() 60 minutes",
        median(|| assert!(lib.catching_up(&day()).unwrap().is_some())),
        7.0,
    );
    // A year's holiday from tomorrow: what falls due in it is listed to study
    // early, up to the list's most.
    let holiday = format!(r#"[{{"from":"{}","to":"{}"}}]"#, date(1), date(366));
    lib.set_setting(Setting::Holidays, &holiday).unwrap();
    let early = lib.today(&day()).unwrap().early.len();
    println!("{:<34} {early} prompts to study early", "");
    gate.check(
        "today() before a year away",
        median(|| assert_ne!(lib.today(&day()).unwrap().early.len(), 0)),
        5.0,
    );
}

/// One card with 4,000 clozes, its most a 256 KB field allows in practice:
/// adding it and changing it stay in step with its size, not its square.
fn many_clozes(clock: &ManualClock, gate: &mut Gate) {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("clozes.kata"), Box::new(clock.clone())).unwrap();
    let deck = lib.create_deck("Clozes", None).unwrap();
    let front: String = (1..=4_000).fold(String::new(), |mut s, i| {
        let _ = write!(s, "{{{{c{i}::w}}}} ");
        s
    });
    let card =
        NewCard { kind: CardKind::Cloze, front, back: String::new(), extra: String::new(), tags: vec![] };
    let start = Instant::now();
    let id = lib.add_cards(deck, vec![card]).unwrap()[0];
    gate.check("a card with 4,000 clozes: adding", start.elapsed(), 100.0);
    let start = Instant::now();
    lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
    gate.check("a card with 4,000 clozes: suspending", start.elapsed(), 100.0);
}

/// Study pages: the first of a session with thousands due, a page deep
/// into it, practice pages, and when the next review falls due.
/// Decks inside decks (Phase 8b): 450 more, nested 6 deep under the first
/// 9 (500 in all), then the deck list and studying a deck that holds 200.
/// The nesting is undone after, so later reads see the library as built.
fn trees(lib: &mut Library, decks: &[DeckId], day_start: i64, gate: &mut Gate) {
    let mut made = Vec::new();
    for (top, &top_deck) in decks.iter().enumerate().take(9) {
        let mut parent = top_deck;
        for level in 0..50 {
            let deck = lib.create_deck(&format!("Topic {top}.{level}"), None).unwrap();
            // Six deep, then start again under the top deck.
            let above = if level % 6 == 0 { top_deck } else { parent };
            lib.set_deck(deck, vec![DeckField::Parent(Some(above))]).unwrap();
            parent = deck;
            made.push(deck);
        }
    }
    // 200 of them, and 4 of the built decks with their cards, under one.
    for &deck in made.iter().skip(9).take(200).chain(&decks[10..14]) {
        lib.set_deck(deck, vec![DeckField::Parent(Some(decks[9]))]).unwrap();
    }
    gate.check(
        "decks(), 500 decks 6 deep",
        median(|| assert_eq!(lib.decks(&Day::utc(day_start)).unwrap().len(), DECKS + made.len())),
        7.0,
    );
    gate.check(
        "next_prompt(a deck holding 200)",
        median(|| assert!(lib.next_prompt(Scope::Deck(decks[9])).unwrap().is_some())),
        1.0,
    );
    let flip = StudyQuery {
        scope: Scope::Deck(decks[9]),
        mode: StudyMode::Flip,
        day: Day::in_zone(ZONE, day_start).unwrap(),
        cards: None,
        ask: Ask::Today,
    };
    gate.check(
        "study(a deck holding 200) page",
        median(|| assert_ne!(lib.study(&flip, None, 50).unwrap().prompts.len(), 0)),
        30.0,
    );
    for deck in made {
        lib.delete(EntityRef::Deck(deck)).unwrap();
    }
    for &deck in &decks[10..14] {
        lib.set_deck(deck, vec![DeckField::Parent(None)]).unwrap();
    }
}

fn study(lib: &Library, decks: &[DeckId], day_start: i64, gate: &mut Gate) {
    let day = Day::in_zone(ZONE, day_start).unwrap();
    let flip = StudyQuery {
        scope: Scope::All,
        mode: StudyMode::Flip,
        day: day.clone(),
        cards: None,
        ask: Ask::Today,
    };
    let first = lib.study(&flip, None, 50).unwrap();
    println!("{:<34} {} prompts in the session", "", first.total.unwrap());
    gate.check(
        "study(Flip) first page",
        median(|| assert_eq!(lib.study(&flip, None, 50).unwrap().prompts.len(), 50)),
        30.0,
    );
    let mut after = first.next;
    for _ in 0..4 {
        after = lib.study(&flip, after.as_deref(), 500).unwrap().next;
    }
    gate.check(
        "study(Flip) page 2,000 in",
        median(|| assert_eq!(lib.study(&flip, after.as_deref(), 50).unwrap().prompts.len(), 50)),
        3.0,
    );
    // A session sends every prompt it holds with each later page, so a page
    // deep into "Keep going" or Cram is read holding all those before it:
    // each is looked up to leave it out of what's left, a few microseconds
    // each. 2,000 held measured 3.9 to 5.6 ms here with another job
    // running; 8 ms leaves room for that and still catches a slower count.
    for (name, mode) in [("Flip, all due", StudyMode::Flip), ("Cram", StudyMode::Cram)] {
        let query = StudyQuery { mode, ask: Ask::AllDue, ..flip.clone() };
        let mut held: Vec<PromptRef> = Vec::new();
        let mut after = None;
        for _ in 0..4 {
            let page = lib.study_holding(&query, after.as_deref(), 500, &held).unwrap();
            held.extend(page.prompts.iter().map(|p| p.view.prompt));
            after = page.next;
        }
        gate.check(
            &format!("study({name}) page 2,000 in, held"),
            median(|| {
                assert_eq!(lib.study_holding(&query, after.as_deref(), 50, &held).unwrap().prompts.len(), 50);
            }),
            8.0,
        );
    }
    for mode in [StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match] {
        let practice = StudyQuery {
            scope: Scope::Deck(decks[7]),
            mode,
            day: day.clone(),
            cards: Some(20),
            ask: Ask::Today,
        };
        gate.check(
            &format!("study({mode:?}) practice page"),
            median(|| assert_eq!(lib.study(&practice, None, 20).unwrap().prompts.len(), 20)),
            30.0,
        );
    }
    let every =
        StudyQuery { scope: Scope::All, mode: StudyMode::MultipleChoice, day, cards: None, ask: Ask::Today };
    let start = Instant::now();
    let total = lib.study(&every, None, 20).unwrap().total.unwrap();
    println!(
        "{:<34} {:>10.1} ms   (not budgeted; {total} prompts counted)",
        "study(MultipleChoice) all, first",
        start.elapsed().as_secs_f64() * 1e3
    );
}

/// Cards a file brings in per batch, as the import writes them.
const IMPORT_BATCH: usize = 1_000;
/// Answers a file brings in all, spread over its cards.
const IMPORTED_ANSWERS: usize = 600_000;

/// A file's cards as import batches: 35,000 cards in 50 sub-decks, with
/// `answers` answers spread over them, the last a few dated after the
/// import began.
fn file_batches(answers: usize) -> Vec<Vec<ImportCard>> {
    let per_card = answers / CARDS;
    let started = T0 + 400 * DAY_MS;
    let cards: Vec<ImportCard> = (0..CARDS)
        .map(|n| {
            let new = made_up(n);
            let key = if new.kind == CardKind::Cloze {
                PromptKey::Cloze(std::num::NonZeroU16::MIN)
            } else {
                PromptKey::Front
            };
            let first = T0 + i64::try_from(n).unwrap() * 1_000;
            let reviews = (0..per_card)
                .map(|r| ImportReview {
                    key,
                    // A third of the cards settle on Good from an answer that
                    // varies by card, so cards are mastered over many days.
                    grade: if n.is_multiple_of(3) && r >= n % 25 { Grade::Good } else { GRADES[(n + r) % 4] },
                    // A day apart, the last of every hundredth card tomorrow.
                    at_ms: if r + 1 == per_card && n.is_multiple_of(100) {
                        started + DAY_MS
                    } else {
                        first + i64::try_from(r).unwrap() * DAY_MS
                    },
                    duration_ms: 4_000,
                })
                .collect();
            ImportCard {
                matched: None,
                take_fields: true,
                keep_edits: false,
                deck: vec!["File".into(), format!("Deck {}", n % DECKS)],
                here: Vec::new(),
                new,
                source: Some(SourceMark { id: format!("anki:note{n}"), version: 1 }),
                added: Some(first),
                suspended: false,
                reviews,
            }
        })
        .collect();
    cards.chunks(IMPORT_BATCH).map(<[ImportCard]>::to_vec).collect()
}

/// A file imported into a new library, batch by batch; the time taken.
fn import_file(path: &Path, clock: &ManualClock, batches: &[Vec<ImportCard>]) -> Duration {
    let mut lib = Library::open(path, Box::new(clock.clone())).unwrap();
    let started = T0 + 400 * DAY_MS;
    clock.set(started);
    let start = Instant::now();
    let mut collection = ImportCollection::New("File".into());
    for cards in batches {
        let batch = ImportBatch { collection: collection.clone(), cards: cards.clone(), started_ms: started };
        let report = lib.import_batch(&batch).unwrap();
        collection = ImportCollection::Existing(report.collection.unwrap());
    }
    start.elapsed()
}

/// Rebuilding every prompt's schedule and strong spans from the answers.
fn rebuild(lib: &mut Library) {
    let start = Instant::now();
    lib.rebuild_projection().unwrap();
    println!(
        "{:<34} {:>10.0} ms   (not budgeted)",
        "rebuild_projection",
        start.elapsed().as_secs_f64() * 1e3
    );
}

/// The answers in the library Rewind is timed on.
const REWIND_ANSWERS: usize = 1_050_000;

/// Rewind on a library with over a million answers: a day's work set back,
/// then everything back to before the import.
fn rewinds(dir: &Path, clock: &ManualClock, gate: &mut Gate) {
    let path = dir.join("rewind.kata");
    let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
    clock.set(T0 + 399 * DAY_MS);
    lib.create_deck("Before the import", None).unwrap();
    let before_import = lib.rewind_points().unwrap()[0].key.clone();
    drop(lib);
    import_file(&path, clock, &file_batches(REWIND_ANSWERS));
    let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
    clock.set(T0 + 402 * DAY_MS);
    let today = Day::utc(clock.now_ms());
    gate.check(
        "stats (35k cards, 1M answers)",
        median(|| assert!(lib.stats(&today).unwrap().mastered.len() > 1)),
        50.0,
    );
    lib.review(lib.next_prompt(Scope::All).unwrap().unwrap().prompt, Grade::Good, StudyMode::Flip, 3_000)
        .unwrap();
    let before_work = lib.rewind_points().unwrap()[0].key.clone();

    // A day's work: 300 answers, 200 edits, 20 deletes, 50 cards added and a
    // setting, over eight hours.
    let mut decks =
        lib.decks(&Day::utc(T0 + 402 * DAY_MS)).unwrap().into_iter().filter(|d| d.total >= 300).map(|d| d.id);
    let (first, second) = (decks.next().unwrap(), decks.next().unwrap());
    let edited: Vec<CardId> = lib.cards_page(first, None, 220).unwrap().into_iter().map(|c| c.id).collect();
    for (n, id) in edited.iter().enumerate() {
        clock.set(T0 + 402 * DAY_MS + HOUR + i64::try_from(n).unwrap() * 60_000);
        if n < 200 {
            lib.edit_card(*id, vec![CardField::Back(format!("Edited {n}"))]).unwrap();
        } else {
            lib.delete(EntityRef::Card(*id)).unwrap();
        }
    }
    for n in 0..300 {
        clock.set(T0 + 402 * DAY_MS + 5 * HOUR + n * 30_000);
        let next = lib.next_prompt(Scope::Deck(second)).unwrap().unwrap();
        lib.review(next.prompt, GRADES[usize::try_from(n).unwrap() % 4], StudyMode::Flip, 3_000).unwrap();
    }
    lib.add_cards(second, (0..50).map(|n| made_up(CARDS + n)).collect()).unwrap();
    lib.set_setting(Setting::NewPerDay, "30").unwrap();
    clock.set(T0 + 403 * DAY_MS);

    gate.check(
        "rewind points and a preview",
        median_of(5, || {
            assert!(lib.rewind_points().unwrap().len() > 2);
            assert_eq!(lib.rewind_preview(&before_work).unwrap().edits, 200);
        }),
        200.0,
    );
    let start = Instant::now();
    let report = lib.rewind(&before_work, &|_, _| {}).unwrap();
    gate.check("rewinding a day's work", start.elapsed(), 4_000.0);
    assert_eq!(report.deleted, 50);
    let start = Instant::now();
    let report = lib.rewind(&before_import, &|_, _| {}).unwrap();
    gate.check("rewinding past 35,000 cards", start.elapsed(), 10_000.0);
    assert!(report.deleted >= u32::try_from(CARDS).unwrap());
}

/// Importing a large file: its cards alone, then with a long history.
fn imports(dir: &Path, clock: &ManualClock, gate: &mut Gate) {
    let cards = file_batches(0);
    gate.check(
        "importing 35,000 cards",
        import_file(&dir.join("import-cards.kata"), clock, &cards),
        10_000.0,
    );
    let answered = file_batches(IMPORTED_ANSWERS);
    let took = import_file(&dir.join("import-answers.kata"), clock, &answered);
    gate.check("importing 600,000 answers", took, 25_000.0);
}

fn main() -> ExitCode {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bench.kata");
    let clock = ManualClock::new(T0);
    let mut gate = Gate { missed: false };
    let decks = build(&path, &clock, &mut gate);
    // A month after the last review, so plenty is due.
    clock.set(T0 + 90 * DAY_MS);

    gate.check(
        "reopening the file",
        median(|| drop(Library::open(&path, Box::new(clock.clone())).unwrap())),
        50.0,
    );

    // A big import leaves its cards to render in idle batches. Render them
    // as the app does, before timing study, which reads the stored HTML.
    let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
    assert_eq!(lib.stale_renders().unwrap(), u32::try_from(CARDS).unwrap());
    let (start, mut slowest, mut rendered) = (Instant::now(), Duration::ZERO, 0);
    loop {
        let batch = Instant::now();
        let done = lib.rerender(64).unwrap();
        slowest = slowest.max(batch.elapsed());
        if done == 0 {
            break;
        }
        rendered += done;
    }
    assert_eq!(rendered, u32::try_from(CARDS).unwrap());
    println!(
        "{:<34} {:>10.0} ms   (not budgeted; slowest batch of 64 {:.1} ms)",
        "rendering 35,000 in idle batches",
        start.elapsed().as_secs_f64() * 1e3,
        slowest.as_secs_f64() * 1e3
    );

    // A heavy day: the last week's round of reviews all fell in it.
    let day_start = T0 + 49 * DAY_MS;
    let today: u32 = lib.decks(&Day::utc(day_start)).unwrap().iter().map(|d| d.reviewed_today).sum();
    println!("{:<34} {today} reviews today", "");
    let due: u32 = lib.decks(&Day::utc(day_start)).unwrap().iter().map(|d| d.due).sum();
    println!("{:<34} {due} prompts due", "state");
    // 7 ms (decision 81): over half is two counts that visit every card and new prompt.
    gate.check("decks()", median(|| assert_eq!(lib.decks(&Day::utc(day_start)).unwrap().len(), DECKS)), 7.0);
    gate.check("next_prompt(All)", median(|| assert!(lib.next_prompt(Scope::All).unwrap().is_some())), 1.0);
    gate.check(
        "next_prompt(Deck)",
        median(|| assert!(lib.next_prompt(Scope::Deck(decks[7])).unwrap().is_some())),
        1.0,
    );
    study(&lib, &decks, day_start, &mut gate);
    trees(&mut lib, &decks, day_start, &mut gate);
    let middle = lib.cards_page(decks[3], None, 300).unwrap().last().unwrap().id;
    gate.check(
        "cards_page(100)",
        median(|| assert_eq!(lib.cards_page(decks[3], Some(middle), 100).unwrap().len(), 100)),
        3.0,
    );
    // The writer that built the library; this opening has its own id and
    // hasn't written yet.
    let mut seen = lib.version_vector().unwrap();
    let (builder, last) = seen.iter().max_by_key(|(_, seq)| *seq).unwrap();
    seen.set(builder, last - 1);
    gate.check("events_since (1 new)", median(|| assert_eq!(lib.events_since(&seen).unwrap().len(), 1)), 1.0);
    gate.check(
        "review then next_prompt",
        median(|| {
            let next = lib.next_prompt(Scope::All).unwrap().unwrap();
            lib.review(next.prompt, Grade::Good, StudyMode::Flip, 3_000).unwrap();
            assert!(lib.next_prompt(Scope::All).unwrap().is_some());
        }),
        5.0,
    );

    // The reviews just made fall due later.
    gate.check("next_due(All)", median(|| assert!(lib.next_due(Scope::All).unwrap().is_some())), 1.0);
    gate.check("answer_times()", median(|| assert!(lib.answer_times().unwrap().seen_ms >= 2_000)), 1.0);
    let ahead = lib.next_prompt(Scope::Deck(decks[7])).unwrap().unwrap();
    lib.review(ahead.prompt, Grade::Good, StudyMode::Flip, 3_000).unwrap();
    gate.check(
        "next_due(Deck)",
        median(|| assert!(lib.next_due(Scope::Deck(decks[7])).unwrap().is_some())),
        1.0,
    );

    // A new device takes in the whole library, as sync does: cards and every
    // answer, applied in one call. Not budgeted; it shows the cost of folding
    // a prompt again for each answer that arrives (Phase 9's history spike).
    let everything = lib.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let mut fresh = Library::open(&dir.path().join("new-device.kata"), Box::new(clock.clone())).unwrap();
    let start = Instant::now();
    fresh.apply_remote(&everything).unwrap();
    println!(
        "{:<34} {:>10.0} ms   (not budgeted; {} events)",
        "a new device takes in everything",
        start.elapsed().as_secs_f64() * 1e3,
        everything.len()
    );
    drop(fresh);

    rebuild(&mut lib);
    many_clozes(&clock, &mut gate);
    today_view(&mut lib, &clock, &decks, day_start, &mut gate);
    drop(lib);
    imports(dir.path(), &clock, &mut gate);
    rewinds(dir.path(), &clock, &mut gate);

    if gate.missed {
        println!("A budget was missed.");
        ExitCode::FAILURE
    } else {
        println!("All budgets met.");
        ExitCode::SUCCESS
    }
}
