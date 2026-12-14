// SPDX-License-Identifier: AGPL-3.0-or-later
//! Undoing an answer: a retraction every device applies.

mod common;

use common::{
    HOUR_MS, T0, UNDO_V5, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13,
    UNDO_V14, card, device_at, send,
};
use kata_core::CoreError;
use kata_core::day::Day;
use kata_core::event::Op;
use kata_core::ids::{CardId, EventId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::{Ask, CardState, Library, Scope, StudyQuery};
use kata_core::version_vector::VersionVector;
use rusqlite::Connection;

fn front(card: CardId) -> PromptRef {
    PromptRef { card, key: PromptKey::Front }
}

fn schedule(lib: &Library, card: CardId) -> kata_core::scheduler::PromptSchedule {
    lib.card(card).unwrap().unwrap().prompts[0].1
}

fn event_count(lib: &Library) -> usize {
    lib.events_since(&VersionVector::default()).unwrap().len()
}

#[test]
fn a_review_names_its_event() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let reviewed = lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    let last = lib.events_since(&VersionVector::default()).unwrap().pop().unwrap();
    assert_eq!(last.id, reviewed.review);
    assert!(matches!(last.op, Op::Review(_)));
    assert_eq!(schedule(&lib, id), reviewed.schedule);
}

#[test]
fn a_retracted_review_leaves_the_schedule_as_before() {
    let (mut lib, clock) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    let before = schedule(&lib, id);
    let before_tables = lib.snapshot().unwrap();
    clock.advance(HOUR_MS);
    let again = lib.review(front(id), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    assert_ne!(again.schedule, before);
    let after = lib.retract(again.review).unwrap();
    assert_eq!(after, before);
    assert_eq!(schedule(&lib, id), before);
    // The prompt's row matches, every column of it; the review stays stored.
    let tables = lib.snapshot().unwrap();
    let prompts = |s: &kata_core::store::LibrarySnapshot| {
        s.tables.iter().find(|t| t.name == "prompts").unwrap().clone()
    };
    assert_eq!(prompts(&tables), prompts(&before_tables));
    let reviews = |s: &kata_core::store::LibrarySnapshot| {
        s.tables.iter().find(|t| t.name == "reviews").unwrap().rows.len()
    };
    assert_eq!(reviews(&tables), 2);
}

#[test]
fn retract_before_its_review_arrives_still_applies() {
    let (mut a, clock) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let (mut b, _) = device_at(T0);
    send(&a, &mut b);
    let fresh = schedule(&b, id);
    clock.advance(1_000);
    let reviewed = a.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    a.retract(reviewed.review).unwrap();
    let mut events = a.events_since(&b.version_vector().unwrap()).unwrap();
    assert_eq!(events.len(), 2);
    // The retraction first, alone; then the review.
    let review = events.remove(0);
    b.apply_remote(&events).unwrap();
    assert_eq!(schedule(&b, id), fresh);
    b.apply_remote(&[review]).unwrap();
    assert_eq!(schedule(&b, id), fresh);
    assert_eq!(b.snapshot().unwrap(), a.snapshot().unwrap());
}

#[test]
fn retracting_twice_changes_nothing() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.review(front(id), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    let reviewed = lib.review(front(id), Grade::Easy, StudyMode::Flip, 1_000).unwrap();
    let first = lib.retract(reviewed.review).unwrap();
    let events = event_count(&lib);
    assert_eq!(lib.retract(reviewed.review).unwrap(), first);
    assert_eq!(event_count(&lib), events, "no second event");
}

#[test]
fn only_a_stored_review_can_be_retracted() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let not_a_review = lib.events_since(&VersionVector::default()).unwrap()[0].id;
    let unknown = EventId { device: lib.device(), seq: 999 };
    for id in [not_a_review, unknown] {
        assert!(matches!(lib.retract(id), Err(CoreError::NotFound(_))), "{id:?}");
    }
}

#[test]
fn a_retracted_first_review_makes_the_card_new_again() {
    let (mut lib, clock) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids =
        lib.add_cards(deck, (0..25).map(|i| card(CardKind::Basic, &format!("Q{i}"))).collect()).unwrap();
    let flip = StudyQuery {
        scope: Scope::All,
        mode: StudyMode::Flip,
        day: Day::utc(T0 - HOUR_MS),
        cards: None,
        ask: Ask::Today,
    };
    let reviewed = lib.review(front(ids[0]), Grade::Easy, StudyMode::Flip, 1_000).unwrap();
    clock.advance(1_000);
    let summary = |lib: &Library| lib.decks(&Day::utc(T0 - HOUR_MS)).unwrap().remove(0);
    assert_eq!(lib.card_state(ids[0]).unwrap(), Some(CardState::Learning));
    assert_eq!((summary(&lib).unreviewed, summary(&lib).reviewed_today), (24, 1));
    assert_eq!(lib.study(&flip, None, 50).unwrap().total, Some(19));
    lib.retract(reviewed.review).unwrap();
    assert_eq!(lib.card_state(ids[0]).unwrap(), Some(CardState::New));
    assert_eq!((summary(&lib).unreviewed, summary(&lib).reviewed_today), (25, 0));
    let page = lib.study(&flip, None, 50).unwrap();
    assert_eq!(page.total, Some(20), "the day's new cards come back");
    assert_eq!(page.prompts[0].view.prompt, front(ids[0]));
}

#[test]
fn a_version_4_file_gains_the_retraction_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.kata");
    let clock = kata_core::clock::ManualClock::new(T0);
    let id = {
        let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        let deck = lib.create_deck("D", None).unwrap();
        let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
        lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
        id
    };
    Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} PRAGMA user_version = 4;"
        ))
        .unwrap();
    let mut lib = Library::open(&path, Box::new(clock)).unwrap();
    let version: u32 =
        Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
    assert_eq!(version, kata_core::store::SCHEMA_VERSION);
    let reviewed = lib.review(front(id), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    lib.retract(reviewed.review).unwrap();
}

#[test]
fn undoing_the_only_review_of_a_prompt_no_longer_asked_leaves_no_trace() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Cloze, "{{c1::x}} {{c2::y}}")).unwrap();
    let c1 = PromptRef { card: id, key: PromptKey::cloze(1).unwrap() };
    let reviewed = lib.review(c1, Grade::Good, StudyMode::Flip, 1_000).unwrap();
    // The card stops asking c1; its history keeps the prompt.
    lib.edit_card(id, vec![kata_core::event::CardField::Front("{{c2::y}}".into())]).unwrap();
    lib.retract(reviewed.review).unwrap();
    // A prompt row exists only while the card asks it or a review counts
    // for it, whatever order its events came in.
    let live = lib.snapshot().unwrap();
    let prompts = live.tables.iter().find(|t| t.name == "prompts").unwrap();
    let keys: Vec<_> = prompts.rows.iter().map(|r| r[1].clone()).collect();
    assert_eq!(keys, [kata_core::store::Cell::Text("c2".into())]);
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), live);
}

/// A library on disk in `dir` with one card, and a second connection on it
/// that drops a prompt's row as its schedule is written, so reading the
/// schedule back fails.
fn spoiled_after_write(dir: &std::path::Path) -> (Library, CardId, Connection) {
    let path = dir.join("library.kata");
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let other = Connection::open(&path).unwrap();
    other
        .execute_batch(
            "CREATE TRIGGER spoil AFTER UPDATE OF reps ON prompts BEGIN
                 DELETE FROM prompts WHERE card = NEW.card AND key = NEW.key;
             END;",
        )
        .unwrap();
    (lib, id, other)
}

#[test]
fn an_answer_that_fails_is_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let (mut lib, id, other) = spoiled_after_write(dir.path());
    let before = event_count(&lib);
    // The schedule can't be read back after the write: the write is undone
    // with it, so a failure always means nothing was written.
    assert!(lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).is_err());
    assert_eq!(event_count(&lib), before, "nothing written");
    other.execute_batch("DROP TRIGGER spoil").unwrap();
    lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert_eq!(event_count(&lib), before + 1, "written once, when tried again");
}

#[test]
fn an_undo_that_fails_is_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let answer = lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    // Undoing works the prompt's schedule out again; a second connection
    // spoils its count as it is written, so reading it back fails.
    let other = Connection::open(&path).unwrap();
    other
        .execute_batch(
            "CREATE TRIGGER spoil AFTER UPDATE OF reps ON prompts WHEN NEW.reps >= 0 BEGIN
                 UPDATE prompts SET reps = -1 WHERE card = NEW.card AND key = NEW.key;
             END;",
        )
        .unwrap();
    let before = event_count(&lib);
    assert!(lib.retract(answer.review).is_err());
    assert_eq!(event_count(&lib), before, "nothing written");
    other.execute_batch("DROP TRIGGER spoil").unwrap();
    lib.retract(answer.review).unwrap();
    assert_eq!(event_count(&lib), before + 1, "written once, when tried again");
}
