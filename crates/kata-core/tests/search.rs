// SPDX-License-Identifier: AGPL-3.0-or-later
//! Searching every card's text, and paging through cards across decks.

mod common;

use std::collections::HashSet;
use std::path::Path;

use common::{
    UNDO_V4, UNDO_V5, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13, UNDO_V14,
};
use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{BrowsePage, BrowseQuery, CardState, Library, MAX_PAGE};
use proptest::prelude::*;
use rusqlite::Connection;

const T0: i64 = 1_764_800_000_000;

fn library() -> (Library, ManualClock) {
    let clock = ManualClock::new(T0);
    (Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock)
}

fn note(front: &str, back: &str, extra: &str) -> NewCard {
    NewCard {
        kind: CardKind::Basic,
        front: front.into(),
        back: back.into(),
        extra: extra.into(),
        tags: vec![],
    }
}

fn text(words: &str) -> BrowseQuery {
    BrowseQuery { text: words.into(), state: None, deck: None, own: false, drafts: false }
}

/// Every card the query finds, following `next` to the end. Bounded: a
/// thousand pages at most.
fn all(lib: &Library, query: &BrowseQuery, limit: u32) -> Vec<CardId> {
    let mut found = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..1_000 {
        let page = lib.browse(query, after.as_deref(), limit).unwrap();
        found.extend(page.rows.iter().map(|r| r.id));
        match page.next {
            Some(next) => after = Some(next),
            None => return found,
        }
    }
    panic!("paging never ended");
}

fn found(lib: &Library, words: &str) -> HashSet<CardId> {
    all(lib, &text(words), 100).into_iter().collect()
}

fn set(ids: &[CardId]) -> HashSet<CardId> {
    ids.iter().copied().collect()
}

#[test]
fn a_word_part_finds_its_card() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("let x = y.unwrap();", "", ""), note("other", "", "")]).unwrap();
    assert_eq!(found(&lib, "wrap"), set(&ids[..1]));
}

#[test]
fn code_finds_its_card() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib
        .add_cards(
            deck,
            vec![
                note("&s is a borrow", "", ""),
                note("Entry point", "fn main() {}", ""),
                note("{{c1::Paris}} is a capital", "", ""),
                note("nothing here", "plain", "words"),
            ],
        )
        .unwrap();
    assert_eq!(found(&lib, "&s"), set(&ids[..1]));
    assert_eq!(found(&lib, "fn main"), set(&ids[1..2]));
    assert_eq!(found(&lib, "{{c1::"), set(&ids[2..3]));
}

#[test]
fn case_and_accents_are_ignored() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("Café au lait", "", ""), note("cafeteria", "", "")]).unwrap();
    assert_eq!(found(&lib, "CAFE"), set(&ids));
    assert_eq!(found(&lib, "café au"), set(&ids[..1]));
}

#[test]
fn every_word_must_match() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("alpha", "beta", ""), note("alpha gamma", "", "")]).unwrap();
    assert_eq!(found(&lib, "alpha beta"), set(&ids[..1]));
    assert_eq!(found(&lib, "beta alpha"), set(&ids[..1]));
    assert_eq!(found(&lib, "  alpha  "), set(&ids));
    assert_eq!(found(&lib, "alpha delta"), set(&[]));
}

/// The cards whose fields hold every word of `query`, each word within one
/// field, case ignored: what search must find, for plain ASCII text.
fn oracle(cards: &[(CardId, [String; 3])], query: &str) -> HashSet<CardId> {
    let words: Vec<String> = query.split_whitespace().map(str::to_ascii_lowercase).collect();
    cards
        .iter()
        .filter(|(_, fields)| {
            words.iter().all(|w| fields.iter().any(|f| f.to_ascii_lowercase().contains(w.as_str())))
        })
        .map(|(id, _)| *id)
        .collect()
}

#[test]
fn fts_syntax_is_text() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let fronts = [
        "say \"hi\"",
        "a * b",
        "-x flag",
        "AND gate",
        "NEAR(a b)",
        "^a caret",
        "it's",
        "OR NOT",
        "col:umn",
        "plain",
        "100%",
        "snake_case",
        "back\\slash",
    ];
    let ids = lib.add_cards(deck, fronts.iter().map(|f| note(f, "", "")).collect()).unwrap();
    let cards: Vec<_> =
        ids.iter().zip(fronts).map(|(id, f)| (*id, [f.to_owned(), String::new(), String::new()])).collect();
    for query in [
        "\"",
        "*",
        "-x",
        "AND",
        "NEAR(a b)",
        "^a",
        "'",
        "\"hi\"",
        "OR",
        "NOT",
        "col:umn",
        "a*",
        "(",
        ")",
        "+",
        ":",
        "%",
        "_",
        "\\",
        "e_c",
        "0%",
        "%%%",
        "k\\s",
    ] {
        let expected = oracle(&cards, query);
        assert_eq!(found(&lib, query), expected, "query {query:?}");
    }
    assert_eq!(found(&lib, "NEAR(a b)"), set(&ids[4..5]));
}

#[test]
fn short_text_scans() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib
        .add_cards(
            deck,
            vec![note("Strings", "", ""), note("fn x", "", ""), note("none", "", "FN"), note("q", "", "")],
        )
        .unwrap();
    assert_eq!(found(&lib, "s"), set(&ids[..1]));
    assert_eq!(found(&lib, "fn"), set(&ids[1..3]));
    assert_eq!(found(&lib, "Q"), set(&ids[3..]));
}

#[test]
fn edits_and_deletes_reach_the_index() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, note("apple", "", "")).unwrap();
    lib.edit_card(id, vec![CardField::Front("banana".into())]).unwrap();
    assert_eq!(found(&lib, "apple"), set(&[]));
    assert_eq!(found(&lib, "banana"), set(&[id]));
    lib.edit_card(id, vec![CardField::Extra("cherry".into())]).unwrap();
    assert_eq!(found(&lib, "cherry banana"), set(&[id]));
    lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
    assert_eq!(found(&lib, "cherry"), set(&[id]), "suspended cards are still found");
    lib.delete(EntityRef::Card(id)).unwrap();
    assert_eq!(found(&lib, "banana"), set(&[]));
    assert_eq!(found(&lib, ""), set(&[]));
}

fn open(path: &Path, clock: &ManualClock) -> Library {
    Library::open(path, Box::new(clock.clone())).unwrap()
}

#[test]
fn rebuild_and_upgrade_fill_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let (live, gone, last) = {
        let mut lib = open(&path, &clock);
        let deck = lib.create_deck("D", None).unwrap();
        let ids =
            lib.add_cards(deck, (0..50).map(|n| note(&format!("word{n} shared"), "", "")).collect()).unwrap();
        lib.delete(EntityRef::Card(ids[0])).unwrap();
        (set(&ids[1..]), ids[0], ids[49])
    };
    // What a Phase 4 build left: no search index, schema version 3.
    Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} {UNDO_V4} PRAGMA user_version = 3;"
        ))
        .unwrap();
    let mut lib = open(&path, &clock);
    assert_eq!(found(&lib, "shared"), live);
    assert_eq!(found(&lib, "word0"), set(&[]));
    assert!(!found(&lib, "word1").contains(&gone));
    lib.rebuild_projection().unwrap();
    assert_eq!(found(&lib, "shared"), live);
    assert_eq!(found(&lib, "word49"), set(&[last]));
    assert_eq!(found(&lib, "word0"), set(&[]));
}

#[test]
fn vacuum_keeps_search() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let kept = {
        let mut lib = open(&path, &clock);
        let deck = lib.create_deck("D", None).unwrap();
        let ids =
            lib.add_cards(deck, (0..300).map(|n| note(&format!("term{n:03}"), "", "")).collect()).unwrap();
        for id in ids.iter().step_by(3) {
            lib.delete(EntityRef::Card(*id)).unwrap();
        }
        ids.into_iter().enumerate().filter(|(n, _)| n % 3 != 0).map(|(_, id)| id).collect::<Vec<_>>()
    };
    Connection::open(&path).unwrap().execute_batch("VACUUM;").unwrap();
    let lib = open(&path, &clock);
    assert_eq!(found(&lib, "term"), set(&kept));
    assert_eq!(found(&lib, "term299"), set(&kept[kept.len() - 1..]));
}

/// Review the first prompt of `id` Easy until its stability passes 30
/// days, then put the clock back. Bounded: 30 reviews.
fn master(lib: &mut Library, clock: &ManualClock, id: CardId) {
    let now = T0;
    let p = PromptRef { card: id, key: PromptKey::Front };
    for _ in 0..30 {
        let s = lib.review(p, Grade::Easy, StudyMode::Flip, 2_000).unwrap().schedule;
        if s.memory.unwrap().stability >= 30.0 {
            clock.set(now);
            return;
        }
        clock.set(s.due_ms.unwrap());
    }
    panic!("never mastered");
}

#[test]
fn pages_join_without_gaps_or_repeats() {
    let (mut lib, clock) = library();
    // Names that differ only in case, and two decks with the same name.
    let names = ["beta", "Alpha", "alpha", "Gamma", "gamma", "delta", "Beta"];
    let decks: Vec<DeckId> = names.iter().map(|n| lib.create_deck(n, None).unwrap()).collect();
    let mut cards: Vec<(CardId, DeckId)> = Vec::new();
    for (i, deck) in decks.iter().enumerate() {
        let notes = (0..5_000)
            .map(|n| note(&format!("card {i} {n}"), if n % 7 == 0 { "seven" } else { "" }, ""))
            .collect();
        cards.extend(lib.add_cards(*deck, notes).unwrap().into_iter().map(|id| (id, *deck)));
    }
    for (n, (id, _)) in cards.iter().enumerate().filter(|(n, _)| n % 500 == 0) {
        if n % 1_000 == 0 {
            master(&mut lib, &clock, *id);
        } else {
            lib.review(PromptRef { card: *id, key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 2_000)
                .unwrap();
        }
    }
    // Expected order: deck name case-folded, deck id, card creation.
    let mut order: Vec<(String, DeckId)> =
        names.iter().zip(&decks).map(|(n, d)| (n.to_lowercase(), *d)).collect();
    order.sort();
    let rank = |d: DeckId| order.iter().position(|(_, o)| *o == d).unwrap();
    let mut expected: Vec<(CardId, DeckId)> = cards.clone();
    expected.sort_by_key(|(id, d)| (rank(*d), *id));

    let queries = [
        BrowseQuery { text: String::new(), state: None, deck: None, own: false, drafts: false },
        BrowseQuery { text: "seven".into(), state: None, deck: None, own: false, drafts: false },
        BrowseQuery {
            text: String::new(),
            state: Some(CardState::New),
            deck: None,
            own: false,
            drafts: false,
        },
        BrowseQuery {
            text: String::new(),
            state: Some(CardState::Learning),
            deck: None,
            own: false,
            drafts: false,
        },
        BrowseQuery {
            text: String::new(),
            state: Some(CardState::Mastered),
            deck: None,
            own: false,
            drafts: false,
        },
        BrowseQuery { text: String::new(), state: None, deck: Some(decks[2]), own: false, drafts: false },
    ];
    for query in &queries {
        let want: Vec<CardId> = expected
            .iter()
            .filter(|(id, d)| {
                let state = lib.card_state(*id).unwrap().unwrap();
                query.state.is_none_or(|s| s == state)
                    && query.deck.is_none_or(|q| q == *d)
                    && (query.text.is_empty() || found_text(&lib, *id, &query.text))
            })
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(all(&lib, query, 100), want, "{query:?}");
        let first = lib.browse(query, None, 100).unwrap();
        assert_eq!(first.total, Some(u32::try_from(want.len()).unwrap()), "{query:?}");
    }
}

fn found_text(lib: &Library, id: CardId, words: &str) -> bool {
    let c = lib.card(id).unwrap().unwrap();
    oracle(&[(id, [c.front, c.back, c.extra])], words).contains(&id)
}

#[test]
fn a_due_card_is_listed_as_due_only() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("one", "", ""), note("two", "", "")]).unwrap();
    let due = lib
        .review(PromptRef { card: ids[0], key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 2_000)
        .unwrap();
    let by = |state| {
        set(&all(
            &lib,
            &BrowseQuery { text: String::new(), state: Some(state), deck: None, own: false, drafts: false },
            10,
        ))
    };
    assert_eq!((by(CardState::Learning), by(CardState::Due)), (set(&ids[..1]), set(&[])));
    clock.set(due.schedule.due_ms.unwrap());
    assert_eq!((by(CardState::Learning), by(CardState::Due)), (set(&[]), set(&ids[..1])));
    assert_eq!(by(CardState::New), set(&ids[1..]));
    let page = lib.browse(&text("one"), None, 10).unwrap();
    assert_eq!(page.rows[0].state, CardState::Due);
}

#[test]
fn a_card_added_mid_scroll_is_neither_lost_nor_repeated() {
    let (mut lib, _) = library();
    let a = lib.create_deck("A", None).unwrap();
    let b = lib.create_deck("B", None).unwrap();
    let in_a = lib.add_cards(a, (0..150).map(|n| note(&format!("a{n}"), "", "")).collect()).unwrap();
    let in_b = lib.add_cards(b, (0..150).map(|n| note(&format!("b{n}"), "", "")).collect()).unwrap();
    let query = text("");
    let first = lib.browse(&query, None, 100).unwrap();
    let mut seen: Vec<CardId> = first.rows.iter().map(|r| r.id).collect();
    // One added before the place reached (in A, after its last card, but A
    // is half read), one after it (in B), and one deleted ahead.
    let late_a = lib.add_card(a, note("late a", "", "")).unwrap();
    let late_b = lib.add_card(b, note("late b", "", "")).unwrap();
    lib.delete(EntityRef::Card(in_b[10])).unwrap();
    let mut after = first.next;
    for _ in 0..100 {
        let Some(cursor) = after else { break };
        let page = lib.browse(&query, Some(&cursor), 100).unwrap();
        seen.extend(page.rows.iter().map(|r| r.id));
        after = page.next;
    }
    let unique: HashSet<CardId> = seen.iter().copied().collect();
    assert_eq!(unique.len(), seen.len(), "no card twice");
    for id in in_a.iter().chain(&in_b).filter(|id| **id != in_b[10]) {
        assert!(unique.contains(id), "no card lost");
    }
    assert!(unique.contains(&late_a) && unique.contains(&late_b));
    assert!(!unique.contains(&in_b[10]));
}

/// Browse lists decks in the deck list's order, accents ignored, and its
/// pages still join across a deck with an accented name.
#[test]
fn browse_orders_accented_decks_with_their_letters() {
    let (mut lib, _) = library();
    let mut expected = Vec::new();
    for name in ["zebra", "Ébène", "apple"] {
        let deck = lib.create_deck(name, None).unwrap();
        let cards: Vec<_> =
            (0..3).map(|i| lib.add_card(deck, note(&format!("{name} {i}"), "b", "")).unwrap()).collect();
        expected.push((name, cards));
    }
    let query = BrowseQuery { text: String::new(), state: None, deck: None, own: false, drafts: false };
    let order: Vec<_> = ["apple", "Ébène", "zebra"]
        .iter()
        .flat_map(|n| {
            let mut ids = expected.iter().find(|(name, _)| name == n).unwrap().1.clone();
            ids.sort();
            ids
        })
        .collect();
    assert_eq!(all(&lib, &query, 2), order);
}

#[test]
fn a_bad_cursor_is_an_error() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    lib.add_cards(deck, (0..3).map(|n| note(&format!("x{n}"), "", "")).collect()).unwrap();
    let page = lib.browse(&text(""), None, 1).unwrap();
    let good = page.next.unwrap();
    let mut bad: Vec<String> =
        vec![String::new(), "garbage".into(), "%%%".into(), "é".into(), good[..good.len() - 1].to_owned()];
    bad.push(format!("{good}0"));
    bad.push(good.to_uppercase());
    bad.push("0".repeat(64) + "ff");
    for cursor in &bad {
        let result = lib.browse(&text(""), Some(cursor), 10);
        assert!(matches!(result, Err(CoreError::BadCursor)), "{cursor:?} gave {result:?}");
    }
    assert!(lib.browse(&text(""), Some(&good), 10).is_ok());
}

#[test]
fn a_page_holds_at_most_the_limit() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    lib.add_cards(deck, (0..3).map(|n| note(&format!("x{n}"), "", "")).collect()).unwrap();
    let page: BrowsePage = lib.browse(&text(""), None, 2).unwrap();
    assert_eq!((page.rows.len(), page.total, page.next.is_some()), (2, Some(3), true));
    let last = lib.browse(&text(""), page.next.as_deref(), 2).unwrap();
    assert_eq!((last.rows.len(), last.total, last.next), (1, None, None));
    for limit in [0, MAX_PAGE + 1] {
        assert!(matches!(lib.browse(&text(""), None, limit), Err(CoreError::InvalidInput(_))), "{limit}");
    }
    assert!(lib.browse(&text(""), None, MAX_PAGE).is_ok());
}

#[test]
fn a_row_shows_the_first_line_of_the_front() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let long = "x".repeat(300);
    let ids = lib
        .add_cards(
            deck,
            vec![note("\n  \n**Bold** first\nsecond", "", ""), note(&long, "", ""), note("", "back", "")],
        )
        .unwrap();
    let rows = lib.browse(&text(""), None, 10).unwrap().rows;
    let front = |id| rows.iter().find(|r| r.id == id).unwrap().front.clone();
    assert_eq!(front(ids[0]), "**Bold** first");
    assert_eq!(front(ids[1]).chars().count(), 200);
    assert_eq!(front(ids[2]), "");
    assert!(rows.iter().all(|r| r.deck == deck && r.kind == CardKind::Basic && r.state == CardState::New));
}

#[test]
fn a_listed_cloze_card_never_shows_an_answer() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let long = format!("Say {{{{c1::{}}}}} twice", "secret ".repeat(40));
    // Closes past what a row reads of the front.
    let endless = format!("Say {{{{c1::{}}}}} twice", "secret ".repeat(400));
    // Read whole, to its last character: an opener with no close is no cloze.
    let opener = "No close {{c1::";
    let exact = format!("{opener}{}", "x".repeat(2_000 - opener.len()));
    let cases = [
        ("{{c1::secret}} is in {{c2::secret}}", "[\u{2026}] is in [\u{2026}]"),
        // Never the hint: in code, what follows the last `::` is answer.
        ("The {{c1::secret::a hint}} and `{{c2::std::secret}}`", "The [\u{2026}] and `[\u{2026}]`"),
        ("{{c1::secret\nsecret\n}} over lines\nsecond", "[\u{2026}] over lines"),
        (&long, "Say [\u{2026}] twice"),
        (&endless, "Say [\u{2026}]"),
        // Not a cloze, so review shows it as typed too.
        ("{{c1::open and {{c2::secret}}", "{{c1::open and [\u{2026}]"),
        ("No close {{c1::here", "No close {{c1::here"),
        (&exact, &exact[..200]),
    ];
    let cards = cases.iter().map(|(f, _)| NewCard { kind: CardKind::Cloze, ..note(f, "", "") }).collect();
    let ids = lib.add_cards(deck, cards).unwrap();
    // On any other kind the marks are only text, and review shows them.
    let basic = lib.add_card(deck, note("{{c1::plain}}", "", "")).unwrap();

    let rows = lib.browse(&text(""), None, 50).unwrap().rows;
    let front = |id| rows.iter().find(|r| r.id == id).unwrap().front.clone();
    for (&id, (typed, shown)) in ids.iter().zip(cases) {
        assert_eq!(front(id), shown, "{}", typed.chars().take(60).collect::<String>());
    }
    assert_eq!(front(basic), "{{c1::plain}}");
    // A jump down the list reads its rows another way.
    assert_eq!(lib.browse_at(&text(""), 0, 50).unwrap().rows, rows);
    // The answer still finds its card.
    assert!(found(&lib, "secret").contains(&ids[0]));
}

#[test]
fn rows_for_other_apps_keep_a_cloze_as_typed() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let cloze = NewCard { kind: CardKind::Cloze, ..note("{{c1::Paris::city}} is a capital", "", "") };
    let id = lib.add_card(deck, cloze).unwrap();
    assert_eq!(lib.rows(&[id]).unwrap()[0].front, "{{c1::Paris::city}} is a capital");
}

#[test]
fn long_search_text_is_refused() {
    let (lib, _) = library();
    let result = lib.browse(&text(&"ab ".repeat(200)), None, 10);
    assert!(matches!(result, Err(CoreError::InvalidInput(_))));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Search finds exactly the cards a plain substring check does, for
    /// text made of letters, digits and the characters FTS5 treats as
    /// syntax.
    #[test]
    fn search_matches_a_plain_substring_check(
        fields in prop::collection::vec(prop::array::uniform3("[aAbB1 \"*()^:'.%_\\\\-]{0,12}"), 1..12),
        query in "[aAbB1 \"*()^:'.%_\\\\-]{0,10}",
    ) {
        let (mut lib, _) = library();
        let deck = lib.create_deck("D", None).unwrap();
        let ids = lib.add_cards(deck, fields.iter().map(|[f, b, e]| note(f, b, e)).collect()).unwrap();
        let cards: Vec<_> = ids.into_iter().zip(fields).collect();
        prop_assert_eq!(found(&lib, &query), oracle(&cards, &query));
    }
}

#[test]
fn decks_are_listed_in_the_order_their_cards_are() {
    let (mut lib, _) = library();
    for name in ["Banana", "apple", "Cherry"] {
        let deck = lib.create_deck(name, None).unwrap();
        lib.add_cards(deck, vec![note(name, "", "")]).unwrap();
    }
    let decks: Vec<DeckId> = lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.id).collect();
    let names: Vec<String> = lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["apple", "Banana", "Cherry"]);
    let page = lib.browse(&BrowseQuery::default(), None, 10).unwrap();
    assert_eq!(page.rows.iter().map(|r| r.deck).collect::<Vec<_>>(), decks);
}

/// Rows in the index's own storage: any write to the index adds some.
fn index_rows(path: &Path) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM card_text_data", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_review_leaves_the_search_index_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let id = {
        let mut lib = open(&path, &clock);
        let deck = lib.create_deck("D", None).unwrap();
        lib.add_cards(deck, vec![note(&"long text ".repeat(2_000), "answer", "")]).unwrap()[0]
    };
    let before = index_rows(&path);
    {
        let mut lib = open(&path, &clock);
        let p = PromptRef { card: id, key: PromptKey::Front };
        for _ in 0..5 {
            let s = lib.review(p, Grade::Good, StudyMode::Flip, 2_000).unwrap().schedule;
            clock.set(s.due_ms.unwrap());
        }
        lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
        lib.edit_card(id, vec![CardField::Suspended(false)]).unwrap();
    }
    assert_eq!(index_rows(&path), before, "reviews or suspending rewrote the index");
    // An edit to the text still reaches it.
    {
        let mut lib = open(&path, &clock);
        lib.edit_card(id, vec![CardField::Back("renamed".into())]).unwrap();
        assert_eq!(found(&lib, "renamed"), set(&[id]));
    }
}

#[test]
fn a_decks_due_cards_are_those_the_due_filter_lists() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let reversed = |front: &str| NewCard { kind: CardKind::Reversed, ..note(front, "back", "") };
    let ids = lib.add_cards(deck, (0..4).map(|n| reversed(&format!("card {n}"))).collect()).unwrap();
    // Both prompts of three cards due again; one prompt of the fourth.
    for (n, id) in ids.iter().enumerate() {
        let keys: &[PromptKey] =
            if n < 3 { &[PromptKey::Front, PromptKey::Back] } else { &[PromptKey::Front] };
        for key in keys {
            lib.review(PromptRef { card: *id, key: *key }, Grade::Again, StudyMode::Flip, 2_000).unwrap();
        }
    }
    clock.set(T0 + 86_400_000);
    let summary = lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap();
    assert_eq!(summary.due, 7, "prompts due");
    assert_eq!(summary.due_cards, 4, "cards due");
    let filtered = BrowseQuery {
        text: String::new(),
        state: Some(CardState::Due),
        deck: Some(deck),
        own: false,
        drafts: false,
    };
    assert_eq!(lib.browse(&filtered, None, MAX_PAGE).unwrap().total, Some(4));
}

#[test]
fn a_page_at_a_row_number_is_the_page_a_walk_reaches() {
    let (mut lib, clock) = library();
    let names = ["beta", "Alpha", "alpha", "Gamma", "delta"];
    let decks: Vec<DeckId> = names.iter().map(|n| lib.create_deck(n, None).unwrap()).collect();
    for (i, deck) in decks.iter().enumerate() {
        let notes = (0..230)
            .map(|n| note(&format!("card {i} {n}"), if n % 4 == 0 { "four" } else { "" }, ""))
            .collect();
        let ids = lib.add_cards(*deck, notes).unwrap();
        for id in ids.iter().step_by(9) {
            lib.review(PromptRef { card: *id, key: PromptKey::Front }, Grade::Again, StudyMode::Flip, 2_000)
                .unwrap();
        }
    }
    clock.set(T0 + 86_400_000);
    let queries = [
        BrowseQuery { text: String::new(), state: None, deck: None, own: false, drafts: false },
        text("four"),
        BrowseQuery {
            text: String::new(),
            state: Some(CardState::Due),
            deck: None,
            own: false,
            drafts: false,
        },
        BrowseQuery { text: String::new(), state: None, deck: Some(decks[2]), own: false, drafts: false },
    ];
    for query in &queries {
        let every = all(&lib, query, 37);
        let count = u32::try_from(every.len()).unwrap();
        assert!(count > 37, "{query:?}");
        for at in [0, 1, 36, 37, 100, count - 1, count, count + 50] {
            let page = lib.browse_at(query, at, 37).unwrap();
            assert_eq!(page.total, Some(count), "{query:?} at {at}");
            let want: Vec<CardId> = every.iter().skip(at as usize).take(37).copied().collect();
            assert_eq!(page.rows.iter().map(|r| r.id).collect::<Vec<_>>(), want, "{query:?} at {at}");
            // The page's `next` carries on where a walk would.
            match &page.next {
                Some(next) => {
                    let after = lib.browse(query, Some(next), 37).unwrap();
                    let then: Vec<CardId> = every.iter().skip(at as usize + 37).take(37).copied().collect();
                    assert_eq!(after.rows.iter().map(|r| r.id).collect::<Vec<_>>(), then);
                }
                None => assert!(at as usize + 37 >= every.len(), "{query:?} at {at}"),
            }
        }
    }
    assert!(matches!(lib.browse_at(&queries[0], 0, 0), Err(CoreError::InvalidInput(_))));
}

#[test]
fn a_pasted_paragraph_finds_the_cards_holding_every_word() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let words = [
        "the",
        "cardiac",
        "cycle",
        "has",
        "two",
        "phases",
        "systole",
        "and",
        "diastole",
        "during",
        "which",
        "ventricles",
        "contract",
        "relax",
        "in",
        "turn",
        "pressure",
        "volume",
    ];
    // Each card leaves out one word, but for the last, which holds them all;
    // some cards hold the words in another order, or in other case.
    let mut fields: Vec<[String; 3]> = (0..words.len())
        .map(|skip| {
            let text: Vec<&str> =
                words.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, w)| *w).collect();
            [text[..6].join(" "), text[6..].join(" ").to_uppercase(), String::new()]
        })
        .collect();
    fields.push([words.join(" "), String::new(), String::new()]);
    fields.push([words.iter().rev().copied().collect::<Vec<_>>().join(" "), String::new(), "x".into()]);
    let ids = lib.add_cards(deck, fields.iter().map(|[f, b, e]| note(f, b, e)).collect()).unwrap();
    let cards: Vec<_> = ids.iter().copied().zip(fields).collect();
    let paragraph = words.join(" ");
    let hits = found(&lib, &paragraph);
    assert_eq!(hits, oracle(&cards, &paragraph));
    // Both cards with every word; not the one without "cardiac", nor the
    // one without "volume" (no other word holds either).
    assert!(hits.contains(&ids[18]) && hits.contains(&ids[19]));
    assert!(!hits.contains(&ids[1]) && !hits.contains(&ids[17]));
    // Every word counts, even the shortest and the last.
    for skip in [0, 14, 17] {
        let fewer: Vec<&str> =
            words.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, w)| *w).collect();
        assert_eq!(
            found(&lib, &fewer.join(" ")),
            oracle(&cards, &fewer.join(" ")),
            "without {}",
            words[skip]
        );
    }
}

#[test]
fn accents_are_ignored_past_the_fourth_word() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("alpha bravo delta gamma Café", "", "")]).unwrap();
    assert_eq!(found(&lib, "cafe"), set(&ids));
    assert_eq!(found(&lib, "alpha bravo delta gamma cafe"), set(&ids));
    assert_eq!(found(&lib, "alpha bravo delta gamma CAFÉ"), set(&ids));
}

#[test]
fn a_word_with_a_combining_accent_finds_its_own_text() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("e\u{301}e", "", ""), note("ne\u{301}e", "", "")]).unwrap();
    assert_eq!(found(&lib, "e\u{301}e"), set(&ids));
    assert_eq!(found(&lib, "ne\u{301}e"), set(&ids[1..]));
}

#[test]
fn short_korean_words_find_their_cards() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("한국 사람", "", ""), note("물 주세요", "", "")]).unwrap();
    assert_eq!(found(&lib, "한국"), set(&ids[..1]));
    assert_eq!(found(&lib, "사람"), set(&ids[..1]));
    assert_eq!(found(&lib, "한국 사람"), set(&ids[..1]));
    assert_eq!(found(&lib, "물"), set(&ids[1..]));
    // A syllable doesn't match the syllables built on it.
    assert_eq!(found(&lib, "주"), set(&ids[1..]));
    assert_eq!(found(&lib, "가"), set(&[]));
}

#[test]
fn marks_the_index_keeps_are_kept() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("が", "", ""), note("か", "", ""), note("का", "", "")]).unwrap();
    assert_eq!(found(&lib, "か"), set(&ids[1..2]));
    assert_eq!(found(&lib, "が"), set(&ids[..1]));
    assert_eq!(found(&lib, "कि"), set(&[]));
}

#[test]
fn a_lone_mark_is_not_a_word() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("alpha", "", ""), note("beta", "", "")]).unwrap();
    assert_eq!(found(&lib, "\u{301}"), set(&ids));
    assert_eq!(found(&lib, "alpha \u{301}"), set(&ids[..1]));
}

#[test]
fn a_short_word_finds_what_a_longer_one_does_in_variant_forms() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    // Final sigma, and the micro sign beside the Greek mu.
    let ids = lib
        .add_cards(
            deck,
            vec![note("\u{3BB}\u{3CC}\u{3B3}\u{3BF}\u{3C2}", "", ""), note("5 \u{3BC}g", "", "")],
        )
        .unwrap();
    assert_eq!(found(&lib, "\u{393}\u{39F}\u{3A3}"), set(&ids[..1]));
    assert_eq!(found(&lib, "\u{39F}\u{3A3}"), set(&ids[..1]));
    assert_eq!(found(&lib, "\u{B5}g"), set(&ids[1..]));
}

/// Browse in a deck lists the cards of every deck inside it, a deck's own
/// cards before those of the decks inside it (decision 120).
#[test]
fn browse_in_a_parent_lists_its_sub_decks_cards_in_tree_order() {
    let (mut lib, _clock) = library();
    let course = lib.create_deck("Course", None).unwrap();
    let zoo = lib.create_deck("Zoo", None).unwrap();
    let anatomy = lib.create_deck("anatomy", None).unwrap();
    let elsewhere = lib.create_deck("Elsewhere", None).unwrap();
    for (deck, parent) in [(zoo, course), (anatomy, course)] {
        lib.set_deck(deck, vec![kata_core::event::DeckField::Parent(Some(parent))]).unwrap();
    }
    let z = lib.add_card(zoo, note("z", "", "")).unwrap();
    let a = lib.add_card(anatomy, note("a", "", "")).unwrap();
    let c = lib.add_card(course, note("c", "", "")).unwrap();
    lib.add_card(elsewhere, note("e", "", "")).unwrap();
    let query =
        BrowseQuery { text: String::new(), state: None, deck: Some(course), own: false, drafts: false };
    let ids = |page: &BrowsePage| page.rows.iter().map(|r| r.id).collect::<Vec<_>>();
    let all = lib.browse(&query, None, 10).unwrap();
    assert_eq!(ids(&all), [c, a, z]);
    assert_eq!(all.total, Some(3));
    // Page by page gives the same order.
    let first = lib.browse(&query, None, 1).unwrap();
    let second = lib.browse(&query, first.next.as_deref(), 1).unwrap();
    let third = lib.browse(&query, second.next.as_deref(), 1).unwrap();
    assert_eq!([ids(&first), ids(&second), ids(&third)].concat(), [c, a, z]);
    assert_eq!(ids(&lib.browse_at(&query, 2, 5).unwrap()), [z]);
}
