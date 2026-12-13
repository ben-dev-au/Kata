// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync timings and folder sizes for a made-up library of 35,000 cards and
//! about 22,500 reviews, synced through a folder on this disk. Exits 1 if a
//! budgeted round misses its budget; first syncs are reported, not budgeted.
//!
//! Run with `cargo run --release -p kata-sync --example sync_bench`.

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::CardField;
use kata_core::ids::{CardId, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::store::Library;
use kata_sync::folder::LocalFolder;
use kata_sync::transport::Thresholds;
use kata_sync::{FolderTransport, SyncReport, Transport};

const CARDS: usize = 35_000;
const DECKS: usize = 20;
const REVIEWED: usize = 5_000;
/// Files in the folder for the quiet round: one segment for each round
/// with an edit, compaction held off so they stay.
const FILES: usize = 1_000;
const RUNS: usize = 50;
const T0: i64 = 1_764_800_000_000;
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
            "{what:<40} {ms:>10.3} ms   budget {budget_ms:>6.1} ms   {}",
            if ok { "ok" } else { "MISSED" }
        );
    }

    fn report(what: &str, took: Duration, note: &str) {
        println!("{what:<40} {:>10.0} ms   ({note})", took.as_secs_f64() * 1_000.0);
    }
}

/// Time `f`, returning what it gave.
fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let out = f();
    (out, start.elapsed())
}

/// The median of `RUNS` timed calls.
fn median(mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS).map(|_| timed(&mut f).1).collect();
    times.sort();
    times[RUNS / 2]
}

fn card(n: usize) -> NewCard {
    let kind = if n.is_multiple_of(7) { CardKind::Cloze } else { CardKind::Basic };
    let front = if kind == CardKind::Cloze {
        format!("Term {n} means {{{{c1::meaning {n}}}}}")
    } else {
        format!("Question number {n}?")
    };
    NewCard {
        kind,
        front,
        back: format!("Answer {n}"),
        extra: String::new(),
        tags: vec![format!("t{}", n % 9)],
    }
}

/// Build the library: 35,000 cards in 20 decks, then 1 to 8 reviews for
/// each of 5,000 cards. Return its cards.
fn build(lib: &mut Library, clock: &ManualClock) -> Vec<CardId> {
    let per_deck = CARDS / DECKS;
    for d in 0..DECKS {
        let deck = lib.create_deck(&format!("Deck {d}"), None).unwrap();
        lib.add_cards(deck, (0..per_deck).map(|i| card(d * per_deck + i)).collect()).unwrap();
    }
    let cards: Vec<CardId> = lib
        .decks(&Day::utc(0))
        .unwrap()
        .iter()
        .flat_map(|deck| lib.cards_page(deck.id, None, u32::MAX).unwrap())
        .map(|c| c.id)
        .collect();
    for n in 0..REVIEWED {
        let detail = lib.card(cards[n]).unwrap().unwrap();
        let prompt = PromptRef { card: detail.id, key: detail.prompts[0].0 };
        for r in 0..=(n % 8) {
            clock.set(T0 + i64::try_from(r).unwrap() * 7 * DAY_MS + i64::try_from(n).unwrap() * 1_000);
            lib.review(prompt, GRADES[(n + r) % 4], StudyMode::Flip, 4_000).unwrap();
        }
    }
    cards
}

/// The files under `dir` and their total size in bytes.
fn size(dir: &Path) -> (usize, u64) {
    let (mut files, mut bytes) = (0, 0);
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.metadata().unwrap();
        if meta.is_dir() {
            let (f, b) = size(&entry.path());
            files += f;
            bytes += b;
        } else {
            files += 1;
            bytes += meta.len();
        }
    }
    (files, bytes)
}

fn megabytes(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let mb = bytes as f64 / 1e6;
    format!("{mb:.1} MB")
}

fn round(sync: &mut FolderTransport<LocalFolder>, lib: &mut Library) -> SyncReport {
    sync.sync(lib).unwrap()
}

fn main() -> ExitCode {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    let clock = ManualClock::new(T0);
    // No compaction, so the folder holds every segment the edits make: the
    // rounds are timed against a folder at its fullest.
    let transport = || {
        FolderTransport::new(LocalFolder::new(root.clone()), Box::new(clock.clone()))
            .with_thresholds(Thresholds { segments: usize::MAX, small_archives: usize::MAX })
    };
    let mut gate = Gate { missed: false };

    let mut a = Library::open(&dir.path().join("a.kata"), Box::new(clock.clone())).unwrap();
    let (cards, took) = timed(|| build(&mut a, &clock));
    let events = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap().len();
    Gate::report("building the library", took, &format!("{} cards, {events} events", cards.len()));
    clock.set(T0 + 90 * DAY_MS);

    let mut sync_a = transport();
    let (report, took) = timed(|| round(&mut sync_a, &mut a));
    Gate::report("first sync into an empty folder", took, &format!("{} events published", report.published));
    let (files, bytes) = size(&root);
    println!("{:<40} {files} files, {}", "folder after the first sync", megabytes(bytes));
    let (_, backup) = size(&root.join("backups"));
    println!("{:<40} {}", "one backup", megabytes(backup));

    let mut b = Library::open(&dir.path().join("b.kata"), Box::new(clock.clone())).unwrap();
    let mut sync_b = transport();
    let (report, took) = timed(|| round(&mut sync_b, &mut b));
    Gate::report("a second device's first pull", took, &format!("{} events applied", report.applied));
    assert_eq!(report.applied, u64::try_from(events).unwrap());

    gate.check(
        "a round with nothing new",
        median(|| assert_eq!(round(&mut sync_b, &mut b).applied, 0)),
        20.0,
    );

    let mut n = 0;
    let mut edit = |lib: &mut Library| {
        n += 1;
        lib.edit_card(cards[n % cards.len()], vec![CardField::Back(format!("Edited {n}"))]).unwrap();
    };
    gate.check(
        "a round with one edit",
        median(|| {
            edit(&mut a);
            assert_eq!(round(&mut sync_a, &mut a).published, 1);
        }),
        50.0,
    );
    // Take in those edits, then make the folder hold many small segments.
    round(&mut sync_b, &mut b);
    let ((), took) = timed(|| {
        for _ in 0..FILES {
            edit(&mut a);
            round(&mut sync_a, &mut a);
        }
    });
    Gate::report(&format!("{FILES} rounds with one edit each"), took, "not budgeted");
    round(&mut sync_b, &mut b);
    let (files, bytes) = size(&root);
    println!("{:<40} {files} files, {}", "folder of many segments", megabytes(bytes));
    assert!(files >= FILES, "only {files} files: compacted");
    gate.check(
        &format!("a round with nothing new, {files} files"),
        median(|| assert_eq!(round(&mut sync_b, &mut b).applied, 0)),
        20.0,
    );
    gate.check(
        &format!("a round with one edit, {files} files"),
        median(|| {
            edit(&mut a);
            assert_eq!(round(&mut sync_a, &mut a).published, 1);
        }),
        50.0,
    );

    if gate.missed {
        println!("A budget was missed.");
        ExitCode::FAILURE
    } else {
        println!("All budgets met.");
        ExitCode::SUCCESS
    }
}
