// SPDX-License-Identifier: AGPL-3.0-or-later
//! Search and paging timed on 35,000 cards of varied made-up text (words
//! from a made-up vocabulary, and lines of code), against the budgets in
//! the Phase 5 plan: a page of 100 within 3 ms, a search (and a list's first
//! page, which counts its matches) within 30 ms. Also
//! reports what the search index costs on disk and on upgrade. Exits 1 if
//! a budget is missed.
//!
//! Run with `cargo run --release -p kata-core --example search_bench`.

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kata_core::clock::ManualClock;
use kata_core::ids::{DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::store::{BrowseQuery, CardSort, CardState, Library, SortKey};
use rusqlite::Connection;

const CARDS: usize = 35_000;
const DECKS: usize = 40;
const RUNS: usize = 50;
/// Picking a sort may take this long: it is worked out once, as it is picked.
const SORT_MS: f64 = 50.0;
const T0: i64 = 1_764_800_000_000;
const PAGE: u32 = 100;
const GRADES: [Grade; 4] = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];

/// The tests' SQL for putting a file back a schema version at a time, so
/// the upgrade can be timed.
#[path = "../tests/common/mod.rs"]
mod common;

struct Gate {
    missed: bool,
}

impl Gate {
    fn check(&mut self, what: &str, took: Duration, budget_ms: f64) {
        let ms = took.as_secs_f64() * 1_000.0;
        let ok = ms <= budget_ms;
        self.missed |= !ok;
        println!(
            "{what:<40} {ms:>9.3} ms   budget {budget_ms:>6.1} ms   {}",
            if ok { "ok" } else { "MISSED" }
        );
    }
}

fn median(f: impl FnMut()) -> Duration {
    median_after(|| (), f)
}

/// The middle time `f` takes, with `before` run ahead of each and not timed.
fn median_after(mut before: impl FnMut(), mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            before();
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[RUNS / 2]
}

/// A small fixed pseudo-random sequence (xorshift), so every run builds
/// the same library.
struct Seq(u64);

impl Seq {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % below as u64).unwrap()
    }
}

/// 4,000 made-up words of two to four syllables.
fn vocabulary(seq: &mut Seq) -> Vec<String> {
    const SYLLABLES: [&str; 24] = [
        "ka", "ta", "mo", "ri", "sen", "lu", "pha", "gor", "vel", "ni", "dra", "zo", "quin", "bel", "tor",
        "ma", "cy", "lex", "on", "ur", "fi", "sto", "ne", "ix",
    ];
    (0..4_000).map(|_| (0..2 + seq.next(3)).map(|_| SYLLABLES[seq.next(SYLLABLES.len())]).collect()).collect()
}

fn sentence(seq: &mut Seq, words: &[String], length: usize) -> String {
    // Some words far more common than others, as in real text.
    (0..length)
        .map(|_| {
            let range = seq.next(words.len()) + 1;
            words[seq.next(range)].as_str()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn made_up(seq: &mut Seq, words: &[String], n: usize) -> NewCard {
    let front = if n.is_multiple_of(6) {
        format!(
            "What does this return?\n\n```rust\nfn {}(x: &str) -> Option<usize> {{ x.find('{}') }}\n```",
            words[seq.next(words.len())],
            words[seq.next(words.len())]
        )
    } else {
        let length = 6 + seq.next(10);
        format!("{}?", sentence(seq, words, length))
    };
    let length = 10 + seq.next(30);
    let back = sentence(seq, words, length);
    let extra = if n.is_multiple_of(3) { sentence(seq, words, 20) } else { String::new() };
    // One card in five is tagged, some twice, as an imported deck's are.
    let tags = if n.is_multiple_of(5) {
        vec![format!("topic::{}", n % 40), format!("week{}", n % 12)]
    } else {
        vec![]
    };
    NewCard { kind: CardKind::Basic, front, back, extra, tags }
}

fn build(path: &Path, clock: &ManualClock) -> Vec<String> {
    let mut lib = Library::open(path, Box::new(clock.clone())).unwrap();
    let mut seq = Seq(0x2545_f491_4f6c_dd1d);
    let words = vocabulary(&mut seq);
    let decks: Vec<DeckId> =
        (0..DECKS).map(|d| lib.create_deck(&format!("{} {d}", words[d]), None).unwrap()).collect();
    let mut ids = Vec::new();
    for (d, deck) in decks.iter().enumerate() {
        let cards =
            (d * CARDS / DECKS..(d + 1) * CARDS / DECKS).map(|n| made_up(&mut seq, &words, n)).collect();
        ids.extend(lib.add_cards(*deck, cards).unwrap());
    }
    // Some cards studied over two months, so states are mixed: learning,
    // mastered, and (90 days on) due.
    for (n, id) in ids.iter().enumerate().filter(|(n, _)| n % 12 == 0) {
        let prompt = PromptRef { card: *id, key: PromptKey::Front };
        for r in 0..=(n % 5) {
            clock.set(T0 + i64::try_from(r * 12 + n % 7).unwrap() * DAY_MS);
            lib.review(prompt, GRADES[(n + r) % 4], StudyMode::Flip, 4_000).unwrap();
        }
    }
    clock.set(T0 + 90 * DAY_MS);
    words
}

fn size(path: &Path) -> u64 {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
    let page: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    u64::try_from(pages * page).unwrap()
}

fn query(text: &str, state: Option<CardState>) -> BrowseQuery {
    BrowseQuery { text: text.into(), states: state.map(|s| vec![s]), ..BrowseQuery::default() }
}

/// Each state's list: its first page (which counts), its last page by
/// `next`, and its last page by row number.
fn lists(lib: &Library, gate: &mut Gate) {
    for (what, q) in [
        ("page: all cards", query("", None)),
        ("page: new cards", query("", Some(CardState::New))),
        ("page: due cards", query("", Some(CardState::Due))),
        ("page: mastered cards", query("", Some(CardState::Mastered))),
    ] {
        let total = lib.browse(&q, None, PAGE).unwrap().total.unwrap();
        // The first page also counts the matches, once per list: it is
        // budgeted as a search. The pages scrolling fetches are not.
        gate.check(
            &format!("{what} ({total}), first"),
            median(|| drop(lib.browse(&q, None, PAGE).unwrap())),
            30.0,
        );
        let mut after = None;
        let mut last = None;
        for _ in 0..1_000 {
            let page = lib.browse(&q, after.as_deref(), PAGE).unwrap();
            match page.next {
                Some(next) => {
                    last = after.replace(next);
                }
                None => break,
            }
        }
        let cursor = after.or(last);
        gate.check(
            &format!("{what}, last"),
            median(|| drop(lib.browse(&q, cursor.as_deref(), PAGE).unwrap())),
            3.0,
        );
        // A jump to the end by row number, as after a change far down.
        gate.check(
            &format!("{what}, at the last row"),
            median(|| drop(lib.browse_at(&q, total.saturating_sub(PAGE), PAGE).unwrap())),
            30.0,
        );
    }
}

/// Every card sorted each way a list can be, and each filter: a first page
/// (which sorts, or counts), then a page scrolled to near the end.
fn sorts_and_filters(lib: &Library, gate: &mut Gate) {
    let other = BrowseQuery {
        text: "qqqqzz".into(),
        sort: Some(CardSort { key: SortKey::Added, reversed: true }),
        ..BrowseQuery::default()
    };
    for key in [SortKey::Added, SortKey::Due, SortKey::Studied, SortKey::Known, SortKey::Question] {
        let q = BrowseQuery { sort: Some(CardSort { key, reversed: false }), ..BrowseQuery::default() };
        gate.check(
            &format!("sorted: {key:?}, first"),
            // Another list first, untimed, so the order isn't the one kept.
            median_after(
                || drop(lib.browse_at(&other, 0, 1).unwrap()),
                || drop(lib.browse(&q, None, PAGE).unwrap()),
            ),
            SORT_MS,
        );
        let near_end = u32::try_from(CARDS).unwrap() - 2 * PAGE;
        let next = lib.browse_at(&q, near_end, PAGE).unwrap().next;
        gate.check(
            &format!("sorted: {key:?}, last"),
            median(|| drop(lib.browse(&q, next.as_deref(), PAGE).unwrap())),
            3.0,
        );
    }
    let all = BrowseQuery::default;
    let but_mastered = vec![CardState::Due, CardState::Learning, CardState::New];
    for (what, q) in [
        ("all but mastered", BrowseQuery { states: Some(but_mastered), ..all() }),
        ("one type", BrowseQuery { kinds: Some(vec![CardKind::Basic]), ..all() }),
        ("one tag", BrowseQuery { tags: Some(vec!["week3".into()]), ..all() }),
        ("often forgotten", BrowseQuery { forgotten: true, ..all() }),
        ("none suspended", BrowseQuery { suspended: Some(false), ..all() }),
    ] {
        gate.check(
            &format!("filtered: {what}, first"),
            median(|| drop(lib.browse(&q, None, PAGE).unwrap())),
            30.0,
        );
    }
    gate.check("tags in use", median(|| drop(lib.tags_used(None).unwrap())), 30.0);
}

/// Short words over 35,000 cards of Japanese, where every field needs
/// folding and no word is long enough for the index to narrow the cards.
fn japanese(clock: &ManualClock, gate: &mut Gate) {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("japanese.kata"), Box::new(clock.clone())).unwrap();
    let deck = lib.create_deck("日本語", None).unwrap();
    let text: Vec<char> =
        "日本語を勉強しています。漢字の読み方が難しいですね。東京大学に行きたいと思います。"
            .chars()
            .collect();
    let cards: Vec<NewCard> = (0..CARDS)
        .map(|i| {
            let front: String = (0..60).map(|j| text[(i * 7 + j * 3) % text.len()]).collect();
            NewCard { kind: CardKind::Basic, front, back: String::new(), extra: String::new(), tags: vec![] }
        })
        .collect();
    for chunk in cards.chunks(1_000) {
        lib.add_cards(deck, chunk.to_vec()).unwrap();
    }
    for (what, text) in [("a common word", "日を"), ("nothing matches", "猫犬"), ("one letter", "x")] {
        let q = query(text, None);
        let total = lib.browse(&q, None, PAGE).unwrap().total.unwrap();
        gate.check(
            &format!("search, Japanese: {what} ({total})"),
            median(|| drop(lib.browse(&q, None, PAGE).unwrap())),
            30.0,
        );
    }
}

#[allow(clippy::cast_precision_loss, reason = "sizes are reported to one decimal place")]
fn main() -> ExitCode {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("search.kata");
    let clock = ManualClock::new(T0);
    let start = Instant::now();
    let words = build(&path, &clock);
    println!(
        "{:<40} {:>9.0} ms   (not budgeted)",
        "building 35,000 cards",
        start.elapsed().as_secs_f64() * 1e3
    );

    // The index's cost on disk: the same file with and without it.
    let with = size(&path);
    let bare = dir.path().join("bare.kata");
    std::fs::copy(&path, &bare).unwrap();
    {
        let conn = Connection::open(&bare).unwrap();
        // Back to version 3, so the upgrade below runs every step since.
        let undo = [
            common::UNDO_V14,
            common::UNDO_V13,
            common::UNDO_V12,
            common::UNDO_V11,
            common::UNDO_V10,
            common::UNDO_V9,
            common::UNDO_V8,
            common::UNDO_V7,
            common::UNDO_V6,
            common::UNDO_V5,
            common::UNDO_V4,
        ]
        .join(" ");
        conn.execute_batch(&format!("{undo} PRAGMA user_version = 3; VACUUM;")).unwrap();
    }
    let without = size(&bare);
    let mb = |b: u64| b as f64 / 1_048_576.0;
    println!(
        "{:<40} {:>9.1} MB   ({:.1} MB without the versions since 3, x{:.2})",
        "library file",
        mb(with),
        mb(without),
        with as f64 / without as f64
    );
    let start = Instant::now();
    drop(Library::open(&bare, Box::new(clock.clone())).unwrap());
    println!(
        "{:<40} {:>9.0} ms   (once, not budgeted)",
        "upgrading from version 3",
        start.elapsed().as_secs_f64() * 1e3
    );

    let lib = Library::open(&path, Box::new(clock.clone())).unwrap();
    let mut gate = Gate { missed: false };
    let common = words[0].clone();
    let rare = words[3_999].clone();
    let part: String = words[1].chars().skip(1).take(4).collect();
    let pair = format!("{} {}", words[0], words[2]);
    // About 200 characters of common words, as if pasted from notes.
    let paragraph = words[..40].join(" ").chars().take(200).collect::<String>();
    let searches = [
        ("search: a common word", query(&common, None)),
        ("search: a rare word", query(&rare, None)),
        ("search: part of a word", query(&part, None)),
        ("search: two words", query(&pair, None)),
        ("search: code (fn main)", query("fn main", None)),
        ("search: one letter", query("k", None)),
        ("search: two letters, new cards", query("fn", Some(CardState::New))),
        ("search: nothing matches", query("qqqqzz", None)),
        ("search: a pasted paragraph", query(&paragraph, None)),
    ];
    for (what, q) in &searches {
        let total = lib.browse(q, None, PAGE).unwrap().total.unwrap();
        gate.check(&format!("{what} ({total})"), median(|| drop(lib.browse(q, None, PAGE).unwrap())), 30.0);
    }

    lists(&lib, &mut gate);
    sorts_and_filters(&lib, &mut gate);
    let q = query(&common, None);
    let total = lib.browse(&q, None, PAGE).unwrap().total.unwrap();
    gate.check(
        "search: a common word, at the last row",
        median(|| drop(lib.browse_at(&q, total.saturating_sub(PAGE), PAGE).unwrap())),
        30.0,
    );
    japanese(&clock, &mut gate);
    if gate.missed {
        println!("A budget was missed.");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
