// SPDX-License-Identifier: AGPL-3.0-or-later
//! Card state (new, learning, mastered, due) and the per-deck counts Home
//! and the deck page show.

mod common;

use std::fmt::Write as _;
use std::path::Path;

use common::{
    UNDO_V4, UNDO_V5, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13, UNDO_V14,
};
use kata_core::clock::{ManualClock, WallClock};
use kata_core::day::Day;
use kata_core::event::CardField;
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::store::{BrowseQuery, CardState, DeckSummary, Library, MASTERED_DAYS, SCHEMA_VERSION};
use proptest::prelude::*;
use rusqlite::Connection;

const T0: i64 = 1_764_800_000_000;

fn library() -> (Library, ManualClock) {
    let clock = ManualClock::new(T0);
    (Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock)
}

fn card(kind: CardKind) -> NewCard {
    NewCard { kind, front: "Q".into(), back: "A".into(), extra: String::new(), tags: vec![] }
}

fn prompt(card: CardId, key: PromptKey) -> PromptRef {
    PromptRef { card, key }
}

fn stability(lib: &Library, p: PromptRef) -> f64 {
    let detail = lib.card(p.card).unwrap().unwrap();
    let (_, schedule) = detail.prompts.iter().find(|(k, _)| *k == p.key).unwrap();
    f64::from(schedule.memory.unwrap().stability)
}

/// Review `p` Easy, each time on its due date, until its stability reaches
/// `days`; then put the clock back to `now`. Bounded: 30 reviews at most.
fn strengthen(lib: &mut Library, clock: &ManualClock, p: PromptRef, days: f64) {
    let now = clock.now_ms();
    for _ in 0..30 {
        let schedule = lib.review(p, Grade::Easy, StudyMode::Flip, 2_000).unwrap().schedule;
        if f64::from(schedule.memory.unwrap().stability) >= days {
            clock.set(now);
            return;
        }
        clock.set(schedule.due_ms.unwrap());
    }
    panic!("stability never reached {days} days");
}

fn summary(lib: &Library, deck: DeckId) -> DeckSummary {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap()
}

#[test]
fn a_new_card_is_new() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic)).unwrap();
    assert_eq!(lib.card_state(id).unwrap(), Some(CardState::New));
    let d = summary(&lib, deck);
    assert_eq!((d.unreviewed, d.learning, d.mastered), (1, 0, 0));
}

#[test]
fn a_card_is_mastered_only_when_every_prompt_is() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Reversed)).unwrap();
    strengthen(&mut lib, &clock, prompt(id, PromptKey::Front), 30.0);
    lib.review(prompt(id, PromptKey::Back), Grade::Good, StudyMode::Flip, 2_000).unwrap();
    assert!(stability(&lib, prompt(id, PromptKey::Back)) < MASTERED_DAYS);
    assert_eq!(lib.card_state(id).unwrap(), Some(CardState::Learning));
    assert_eq!((summary(&lib, deck).learning, summary(&lib, deck).mastered), (1, 0));

    strengthen(&mut lib, &clock, prompt(id, PromptKey::Back), MASTERED_DAYS);
    assert_eq!(lib.card_state(id).unwrap(), Some(CardState::Mastered));
    assert_eq!((summary(&lib, deck).learning, summary(&lib, deck).mastered), (0, 1));
}

#[test]
fn due_wins_over_mastered() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic)).unwrap();
    let p = prompt(id, PromptKey::Front);
    strengthen(&mut lib, &clock, p, 30.0);
    assert_eq!(lib.card_state(id).unwrap(), Some(CardState::Mastered));
    let due = lib.card(id).unwrap().unwrap().prompts[0].1.due_ms.unwrap();
    clock.set(due);
    assert_eq!(lib.card_state(id).unwrap(), Some(CardState::Due));
    // The deck's progress still counts it mastered; its due count has it.
    let d = summary(&lib, deck);
    assert_eq!((d.mastered, d.due), (1, 1));
}

#[test]
fn a_prompt_no_longer_asked_does_not_make_a_card_due() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let mut cloze = card(CardKind::Cloze);
    cloze.front = "{{c1::a}} {{c2::b}}".into();
    let id = lib.add_card(deck, cloze).unwrap();
    let two = PromptKey::Cloze(std::num::NonZeroU16::new(2).unwrap());
    let schedule = lib.review(prompt(id, two), Grade::Good, StudyMode::Flip, 2_000).unwrap().schedule;
    // The second cloze goes; its prompt keeps its history but isn't asked.
    lib.edit_card(id, vec![CardField::Front("{{c1::a}} b".into())]).unwrap();
    clock.set(schedule.due_ms.unwrap());
    assert_eq!(lib.card_state(id).unwrap(), Some(CardState::New));
    assert_eq!(summary(&lib, deck).due, 0);
    let listed = |state| {
        let query =
            BrowseQuery { text: String::new(), state: Some(state), deck: None, own: false, drafts: false };
        lib.browse(&query, None, 10).unwrap().rows.into_iter().map(|r| r.id).collect::<Vec<_>>()
    };
    assert_eq!((listed(CardState::Due), listed(CardState::New)), (vec![], vec![id]));
}

#[test]
fn suspended_cards_count_in_total_only() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic), card(CardKind::Basic)]).unwrap();
    lib.edit_card(ids[0], vec![CardField::Suspended(true)]).unwrap();
    let d = summary(&lib, deck);
    assert_eq!((d.total, d.unreviewed, d.learning, d.mastered), (2, 1, 0, 0));
}

#[test]
fn a_missing_card_has_no_state() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic)).unwrap();
    lib.delete(kata_core::event::EntityRef::Card(id)).unwrap();
    assert_eq!(lib.card_state(id).unwrap(), None);
    assert_eq!(lib.card_state(CardId::from_uuid(uuid::Uuid::from_u128(7))).unwrap(), None);
}

/// Reviews count on their own day only: one just before midnight is
/// yesterday's, one at midnight today's, and none is counted twice.
#[test]
fn reviewed_today_counts_the_days_own_reviews() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic), card(CardKind::Basic)]).unwrap();
    let midnight = Day::utc(T0).end_ms();
    clock.set(midnight - 1);
    lib.review(prompt(ids[0], PromptKey::Front), Grade::Good, StudyMode::Flip, 2_000).unwrap();
    clock.set(midnight);
    lib.review(prompt(ids[1], PromptKey::Front), Grade::Good, StudyMode::Flip, 2_000).unwrap();
    let count = |at| lib.decks(&Day::utc(at)).unwrap()[0].reviewed_today;
    assert_eq!(count(midnight - 1), 1, "the day before midnight");
    assert_eq!(count(midnight), 1, "the day from midnight");
    assert_eq!(count(midnight + DAY_MS), 0, "the day after");
}

#[test]
fn an_empty_deck_counts_nothing() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let d = summary(&lib, deck);
    assert_eq!((d.total, d.unreviewed, d.learning, d.mastered, d.reviewed_today), (0, 0, 0, 0, 0));
}

/// A deck with one card in each state (and one suspended), on `clock`.
fn one_of_each(lib: &mut Library, clock: &ManualClock) -> (DeckId, [CardId; 4]) {
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, (0..4).map(|_| card(CardKind::Basic)).collect()).unwrap();
    lib.review(prompt(ids[1], PromptKey::Front), Grade::Good, StudyMode::Flip, 2_000).unwrap();
    strengthen(lib, clock, prompt(ids[2], PromptKey::Front), 30.0);
    lib.edit_card(ids[3], vec![CardField::Suspended(true)]).unwrap();
    (deck, [ids[0], ids[1], ids[2], ids[3]])
}

fn states(lib: &Library, ids: &[CardId]) -> Vec<Option<CardState>> {
    ids.iter().map(|id| lib.card_state(*id).unwrap()).collect()
}

fn open(path: &Path, clock: &ManualClock) -> Library {
    Library::open(path, Box::new(clock.clone())).unwrap()
}

#[test]
fn a_version_three_file_gains_progress() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let (deck, ids) = one_of_each(&mut open(&path, &clock), &clock);
    // What a Phase 4 build left: no progress on cards, schema version 3.
    Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} {UNDO_V4} PRAGMA user_version = 3;"
        ))
        .unwrap();
    let lib = open(&path, &clock);
    let d = summary(&lib, deck);
    assert_eq!((d.total, d.unreviewed, d.learning, d.mastered), (4, 1, 1, 1));
    let expected =
        [Some(CardState::New), Some(CardState::Learning), Some(CardState::Mastered), Some(CardState::New)];
    assert_eq!(states(&lib, &ids), expected);
    let version: u32 =
        Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
    assert_eq!(version, SCHEMA_VERSION);
}

#[test]
fn rebuilding_the_projection_keeps_progress() {
    let (mut lib, clock) = library();
    let (deck, ids) = one_of_each(&mut lib, &clock);
    let before = (summary(&lib, deck), states(&lib, &ids));
    lib.rebuild_projection().unwrap();
    assert_eq!((summary(&lib, deck), states(&lib, &ids)), before);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Every card not suspended is exactly one of unreviewed, learning and
    /// mastered, and each card's own state agrees with the deck's counts.
    #[test]
    fn deck_counts_add_up(plan in prop::collection::vec((0..3u8, 0..4u8, any::<bool>()), 1..12)) {
        let (mut lib, clock) = library();
        let deck = lib.create_deck("D", None).unwrap();
        let mut ids = Vec::new();
        for (kind, reviews, suspended) in &plan {
            let kind = [CardKind::Basic, CardKind::Reversed, CardKind::Typed][usize::from(*kind)];
            let id = lib.add_card(deck, card(kind)).unwrap();
            for _ in 0..*reviews {
                lib.review(prompt(id, PromptKey::Front), Grade::Easy, StudyMode::Flip, 2_000).unwrap();
                clock.advance(40 * DAY_MS);
            }
            if *suspended {
                lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
            }
            ids.push((id, *suspended));
        }
        let d = summary(&lib, deck);
        let unsuspended = u32::try_from(ids.iter().filter(|(_, s)| !s).count()).unwrap();
        prop_assert_eq!(d.unreviewed + d.learning + d.mastered, unsuspended);
        prop_assert_eq!(d.total, u32::try_from(ids.len()).unwrap());
        let states: Vec<CardState> = ids.iter().filter(|(_, s)| !s).map(|(id, _)| lib.card_state(*id).unwrap().unwrap()).collect();
        let count = |s| u32::try_from(states.iter().filter(|&&x| x == s).count()).unwrap();
        // Due is shown apart, so a due card is one of the three underneath.
        prop_assert!(count(CardState::New) <= d.unreviewed);
        prop_assert!(count(CardState::Mastered) <= d.mastered);
        prop_assert_eq!(count(CardState::New) + count(CardState::Learning) + count(CardState::Mastered) + count(CardState::Due), unsuspended);
    }
}

/// Each live card's stored progress, beside the progress its active
/// prompts give when worked out afresh.
fn stored_and_fresh(path: &Path) -> Vec<(String, String)> {
    let conn = Connection::open(path).unwrap();
    let sql = format!(
        "SELECT k.progress, (SELECT CASE
           WHEN COUNT(*) > 0
             AND COUNT(*) = SUM(last_review IS NOT NULL AND stability >= {MASTERED_DAYS})
             THEN 'mastered'
           WHEN COUNT(last_review) > 0 THEN 'learning'
           ELSE 'new'
         END FROM prompts p WHERE p.card = k.id AND p.active = 1)
         FROM cards k WHERE k.live = 1"
    );
    let mut stmt = conn.prepare(&sql).unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Adding and removing clozes, reviews, suspending and time passing
    /// all leave every card's stored progress equal to its prompts'.
    #[test]
    fn stored_progress_follows_the_prompts(steps in prop::collection::vec((0..3usize, 0..4u8, 0..5u16), 1..30)) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.kata");
        let clock = ManualClock::new(T0);
        let mut lib = open(&path, &clock);
        let deck = lib.create_deck("D", None).unwrap();
        let clozes = |n: u16| (1..=n).fold(String::new(), |mut s, i| {
            let _ = write!(s, "{{{{c{i}::w}}}} ");
            s
        });
        let ids: Vec<CardId> = (0..3)
            .map(|_| lib.add_card(deck, NewCard { kind: CardKind::Cloze, front: clozes(2), back: String::new(), extra: String::new(), tags: vec![] }).unwrap())
            .collect();
        for (i, action, n) in steps {
            let id = ids[i];
            match action {
                0 => lib.edit_card(id, vec![CardField::Front(clozes(n))]).unwrap(),
                1 => {
                    let key = PromptKey::Cloze(std::num::NonZeroU16::new(n.max(1)).unwrap());
                    // A cloze the card no longer has can't be reviewed.
                    let _ = lib.review(prompt(id, key), Grade::Easy, StudyMode::Flip, 2_000);
                }
                2 => lib.edit_card(id, vec![CardField::Suspended(n % 2 == 0)]).unwrap(),
                _ => clock.advance(i64::from(n) * 30 * DAY_MS),
            }
        }
        drop(lib);
        for (stored, fresh) in stored_and_fresh(&path) {
            prop_assert_eq!(stored, fresh);
        }
    }
}

#[test]
fn new_cards_left_follow_the_daily_limit() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, (0..25).map(|_| card(CardKind::Basic)).collect()).unwrap();
    let other = lib.create_deck("E", None).unwrap();
    let both = lib.add_cards(other, vec![card(CardKind::Reversed)]).unwrap();
    // New cards are counted up to the slots left today: Review due begins no more.
    let d = summary(&lib, deck);
    assert_eq!((d.new_cards, d.new_left), (20, 20));
    lib.review(prompt(ids[0], PromptKey::Front), Grade::Good, StudyMode::Flip, 2_000).unwrap();
    let d = summary(&lib, deck);
    assert_eq!((d.new_cards, d.new_left), (19, 19));
    // The limit is the library's: every deck sees the same cards left.
    assert_eq!((summary(&lib, other).new_cards, summary(&lib, other).new_left), (1, 19));
    // A card begun on one side still has a new side to ask, without a second slot.
    lib.review(prompt(both[0], PromptKey::Front), Grade::Good, StudyMode::Flip, 3_000).unwrap();
    let e = summary(&lib, other);
    assert_eq!((e.new_cards, e.started_cards, e.new_left), (0, 1, 18));
}
