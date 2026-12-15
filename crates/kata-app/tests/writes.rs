// SPDX-License-Identifier: AGPL-3.0-or-later
//! The write queue: answers, retractions and edits leave the page at once
//! and are written in order behind it, an edit half a second after the last
//! change, and everything left is written when the app quits.

use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use kata_app::commands::{self, CardEdit, CardInput, CommandError, EditOutcomeView, PromptInput};
use kata_app::state::{Shared, open_library};
use kata_app::unsaved::Kept;
use kata_app::writes::{EDIT_DELAY_MS, Settled, SettledEdit, Unsaved, WriteState};
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, EntityRef, Op};
use kata_core::ids::{CardId, EventId};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

const T0: i64 = 1_764_800_000_000;
const SETTLE: Duration = Duration::from_secs(20);

/// Two editor pages' labels.
const A: &str = "editor-a";
const B: &str = "editor-b";

/// An edit written, as settling reports it: its number and outcome.
fn written(settled: Option<SettledEdit>) -> (u64, EditOutcomeView) {
    match settled {
        Some(SettledEdit { edit, result: Settled::Outcome(outcome) }) => (edit, outcome),
        other => panic!("not written: {other:?}"),
    }
}

/// A library in memory with one deck of `cards` basic cards; the shared
/// state over it, the clock, and the cards' ids.
fn shared_with(cards: usize) -> (Arc<Shared>, ManualClock, Vec<String>) {
    let clock = ManualClock::new(T0);
    let mut lib = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    let ids = add(&mut lib, cards);
    (opened(lib, &clock), clock, ids)
}

fn add(lib: &mut Library, cards: usize) -> Vec<String> {
    let deck = commands::create_deck(lib, "Capitals", None).unwrap();
    let inputs = (0..cards)
        .map(|i| CardInput {
            kind: CardKind::Basic,
            front: format!("Country {i}"),
            back: format!("City {i}"),
            extra: String::new(),
            choices: vec![],
            tags: vec![],
        })
        .collect();
    commands::add_cards(lib, &deck, inputs).unwrap()
}

fn opened(lib: Library, clock: &ManualClock) -> Arc<Shared> {
    let shared = Arc::new(Shared::with_clock(Box::new(clock.clone())));
    shared.opener().finish(Ok(lib));
    shared
}

fn front(card: &str) -> PromptInput {
    PromptInput { card: card.into(), key: "front".into() }
}

fn edit_front(text: &str) -> CardEdit {
    CardEdit {
        deck: None,
        kind: None,
        front: Some(text.into()),
        back: None,
        extra: None,
        choices: None,
        nice: None,
        tags: None,
    }
}

/// Every review stored, in the order written: (card, grade as text, its time, retracted).
fn reviews(shared: &Arc<Shared>) -> Vec<(String, String, i64, bool)> {
    shared.after_writes(|lib| Ok(reviews_in(lib))).unwrap()
}

fn reviews_in(lib: &Library) -> Vec<(String, String, i64, bool)> {
    let events = lib.events_since(&VersionVector::default()).unwrap();
    let retracted: Vec<EventId> = events
        .iter()
        .filter_map(|e| match e.op {
            Op::Retract { review } => Some(review),
            _ => None,
        })
        .collect();
    events
        .iter()
        .filter_map(|e| match &e.op {
            Op::Review(r) => Some((
                r.prompt.card.to_string(),
                format!("{:?}", r.grade),
                r.reviewed_at_ms,
                retracted.contains(&e.id),
            )),
            _ => None,
        })
        .collect()
}

fn event_count(lib: &Library) -> usize {
    lib.events_since(&VersionVector::default()).unwrap().len()
}

fn delete(shared: &Arc<Shared>, card: &str) {
    let id: CardId = card.parse().unwrap();
    shared.after_writes(|lib| lib.delete(EntityRef::Card(id)).map_err(CommandError::from)).unwrap();
}

fn settled(shared: &Arc<Shared>) -> WriteState {
    shared.settle_writes(SETTLE)
}

/// Hold the library busy until the returned sender is dropped or sent to.
fn hold(shared: &Arc<Shared>) -> (mpsc::Sender<()>, thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<()>();
    let started = Arc::new(Barrier::new(2));
    let held = Arc::clone(shared);
    let go = Arc::clone(&started);
    let handle = thread::spawn(move || {
        held.with(|_| {
            go.wait();
            let _ = rx.recv();
            Ok(())
        })
        .unwrap();
    });
    started.wait();
    (tx, handle)
}

#[test]
fn answers_are_written_in_the_order_queued() {
    let (shared, _, cards) = shared_with(3);
    let (release, holder) = hold(&shared);
    for (card, grade) in cards.iter().zip([Grade::Good, Grade::Again, Grade::Easy]) {
        shared.review_later(&front(card), grade, StudyMode::Flip, 4_000).unwrap();
    }
    drop(release);
    holder.join().unwrap();
    let state = settled(&shared);
    assert_eq!(state, WriteState { saving: false, failed: None, gone: vec![] });
    let written: Vec<_> = reviews(&shared).into_iter().map(|(card, grade, _, _)| (card, grade)).collect();
    assert_eq!(
        written,
        [
            (cards[0].clone(), "Good".into()),
            (cards[1].clone(), "Again".into()),
            (cards[2].clone(), "Easy".into())
        ]
    );
}

#[test]
fn a_retraction_follows_its_review() {
    let (shared, _, cards) = shared_with(1);
    let (release, holder) = hold(&shared);
    let ticket = shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    // Queued before its review is written: it still finds it.
    shared.retract_later(&ticket.to_string()).unwrap();
    drop(release);
    holder.join().unwrap();
    settled(&shared);
    let written = reviews(&shared);
    assert_eq!(written.len(), 1);
    assert!(written[0].3, "the review is retracted: {written:?}");
}

#[test]
fn a_retraction_of_an_answer_never_written_does_nothing() {
    let (shared, _, cards) = shared_with(1);
    delete(&shared, &cards[0]);
    let ticket = shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    shared.retract_later(&ticket.to_string()).unwrap();
    let state = settled(&shared);
    assert_eq!(state, WriteState { saving: false, failed: None, gone: vec![ticket] });
    assert_eq!(reviews(&shared), []);
}

#[test]
fn an_edit_waits_half_a_second_then_writes_once() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let events_before = shared.after_writes(|lib| Ok(event_count(lib))).unwrap();
    let started = Instant::now();
    for text in ["Fra", "Franc", "France"] {
        shared.edit_card_later(card, A, &seen, edit_front(text)).unwrap();
        thread::sleep(Duration::from_millis(100));
    }
    // Nothing yet: the last change was under half a second ago.
    let not_yet = shared.with(|lib| Ok(event_count(lib))).unwrap();
    assert_eq!(not_yet, events_before);
    let (_, outcome) = written(shared.settle_edit(card, A).unwrap());
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "{outcome:?}");
    assert!(started.elapsed() >= Duration::from_millis(200 + EDIT_DELAY_MS));
    let events_after = shared.after_writes(|lib| Ok(event_count(lib))).unwrap();
    assert_eq!(events_after, events_before + 1, "three changes, one event");
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!(now.front, "France");
}

#[test]
fn drain_writes_a_waiting_edit_at_once() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let started = Instant::now();
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    shared.review_later(&front(card), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    shared.drain();
    // Left to wait, the edit could not be written before its half second
    // from queueing: that is the only bound, so a slow machine can't fail it.
    assert!(started.elapsed() < Duration::from_millis(EDIT_DELAY_MS), "{:?}", started.elapsed());
    let now = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!(now.front, "France");
    assert_eq!(shared.with(|lib| Ok(reviews_in(lib).len())).unwrap(), 1);
}

#[test]
fn a_gone_card_drops_its_answer_quietly() {
    let (shared, _, cards) = shared_with(2);
    delete(&shared, &cards[0]);
    let gone = shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    let state = settled(&shared);
    assert_eq!(state, WriteState { saving: false, failed: None, gone: vec![gone] });
    let written: Vec<_> = reviews(&shared).into_iter().map(|r| r.0).collect();
    assert_eq!(written, [cards[1].clone()]);
    // Told once.
    assert_eq!(settled(&shared).gone, []);
}

#[test]
fn bad_input_is_refused_when_queued() {
    let (shared, _, cards) = shared_with(1);
    let bad_card = PromptInput { card: "nope".into(), key: "front".into() };
    assert!(matches!(
        shared.review_later(&bad_card, Grade::Good, StudyMode::Flip, 1),
        Err(CommandError::BadId { .. })
    ));
    let bad_key = PromptInput { card: cards[0].clone(), key: "sideways".into() };
    assert!(matches!(
        shared.review_later(&bad_key, Grade::Good, StudyMode::Flip, 1),
        Err(CommandError::BadInput { .. })
    ));
    assert!(matches!(shared.retract_later("nope"), Err(CommandError::BadInput { .. })));
    assert!(matches!(
        shared.edit_card_later(&cards[0], A, "not a stamp", edit_front("x")),
        Err(CommandError::BadInput { .. })
    ));
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    let huge = "x".repeat(kata_core::event::MAX_FIELD_BYTES + 1);
    assert!(matches!(
        shared.edit_card_later(&cards[0], A, &seen, edit_front(&huge)),
        Err(CommandError::TooLarge { .. })
    ));
}

#[test]
fn queueing_returns_before_the_write() {
    let (shared, _, cards) = shared_with(1);
    let (release, holder) = hold(&shared);
    let seen = "00".repeat(7 * 29);
    let (queued, done) = mpsc::channel();
    let queueing = {
        let shared = Arc::clone(&shared);
        let card = cards[0].clone();
        thread::spawn(move || {
            shared.review_later(&front(&card), Grade::Good, StudyMode::Flip, 4_000).unwrap();
            shared.edit_card_later(&card, A, &seen, edit_front("France")).unwrap();
            queued.send(()).unwrap();
        })
    };
    // Both return while the library is still held: neither waits on it.
    // The wait is long only so a slow machine can't fail it.
    let returned = done.recv_timeout(Duration::from_secs(10));
    drop(release);
    holder.join().unwrap();
    queueing.join().unwrap();
    assert_eq!(returned, Ok(()), "queueing waited for the library");
}

#[test]
fn an_answer_keeps_the_time_it_was_given() {
    let (shared, clock, cards) = shared_with(1);
    let (release, holder) = hold(&shared);
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    clock.advance(60_000);
    drop(release);
    holder.join().unwrap();
    settled(&shared);
    assert_eq!(reviews(&shared)[0].2, T0);
}

#[test]
fn a_read_waits_for_writes_queued_before_it() {
    let (shared, _, cards) = shared_with(1);
    let (release, holder) = hold(&shared);
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    let reader = {
        let shared = Arc::clone(&shared);
        thread::spawn(move || shared.after_writes(|lib| Ok(reviews_in(lib).len())).unwrap())
    };
    drop(release);
    holder.join().unwrap();
    assert_eq!(reader.join().unwrap(), 1);
}

#[test]
fn a_read_brings_a_waiting_edit_forward() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let started = Instant::now();
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!(now.front, "France");
    // As in the drain: the half second from queueing is the only bound.
    assert!(started.elapsed() < Duration::from_millis(EDIT_DELAY_MS), "{:?}", started.elapsed());
}

#[test]
fn typing_after_a_write_is_not_a_change_elsewhere() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("Fran")).unwrap();
    let (_, first) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(first, EditOutcomeView::Saved { .. }));
    // The page hadn't heard of that save when it sent this, so it sends the old stamp.
    let later = shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let (edit, second) = written(shared.flush_edit(card, A).unwrap());
    assert_eq!(edit, later);
    assert!(matches!(second, EditOutcomeView::Saved { .. }), "{second:?}");
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!(now.front, "France");
}

#[test]
fn a_change_made_elsewhere_is_still_found() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.after_writes(|lib| commands::edit_card(lib, card, &seen, edit_front("Elsewhere"))).unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    let (_, settled) = written(shared.flush_edit(card, A).unwrap());
    let EditOutcomeView::ChangedElsewhere { card: theirs } = settled else { panic!("{settled:?}") };
    assert_eq!(theirs.front, "Elsewhere");
}

#[test]
fn a_change_made_elsewhere_to_another_field_lets_the_edit_through() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.after_writes(|lib| commands::edit_card(lib, card, &seen, edit_back("Elsewhere"))).unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    let (_, settled) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(settled, EditOutcomeView::Saved { .. }), "{settled:?}");
    assert_eq!(sides(&shared, card), ("Mine".into(), "Elsewhere".into()));
    // The editor never saw that back: changing it meets the change.
    shared.edit_card_later(card, A, &seen, edit_back("Mine too")).unwrap();
    let (_, settled) = written(shared.flush_edit(card, A).unwrap());
    let EditOutcomeView::ChangedElsewhere { card: theirs } = settled else { panic!("{settled:?}") };
    assert_eq!(theirs.back, "Elsewhere");
}

#[test]
fn an_editor_goes_on_from_its_own_save_past_a_change_elsewhere_and_another_editors_refusal() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    // The back changes elsewhere; A saves its front over it.
    shared.after_writes(|lib| commands::edit_card(lib, card, &seen, edit_back("Elsewhere"))).unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("Fran")).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    // B, from the same read, changes the front too: it hears of A's change.
    shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    let (_, theirs) = written(shared.flush_edit(card, B).unwrap());
    assert!(matches!(theirs, EditOutcomeView::ChangedElsewhere { .. }), "{theirs:?}");
    // A hadn't heard of its own save, and goes on typing: still its own.
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let (_, mine) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(mine, EditOutcomeView::Saved { .. }), "{mine:?}");
    assert_eq!(sides(&shared, card), ("France".into(), "Elsewhere".into()));
}

#[test]
fn a_fault_that_always_fails_does_not_block_the_queue() {
    let (shared, _, cards) = shared_with(2);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    // A move into a deck deleted meanwhile: refused when written, every time.
    let bad = CardEdit { deck: Some(deleted_deck(&shared)), ..edit_front("Which?") };
    let edit = shared.edit_card_later(card, A, &seen, bad).unwrap();
    assert_eq!(
        shared.flush_edit(card, A),
        Ok(Some(SettledEdit { edit, result: Settled::Refused(CommandError::Gone) }))
    );
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    assert_eq!(settled(&shared), WriteState { saving: false, failed: None, gone: vec![] });
    assert_eq!(reviews(&shared).len(), 1);
}

/// A library in a file, and a second connection to it.
fn on_disk(dir: &Path) -> (Arc<Shared>, Vec<String>, rusqlite::Connection) {
    let clock = ManualClock::new(T0);
    let path = dir.join("library.kata");
    let mut lib = open_library(&path).unwrap();
    let cards = add(&mut lib, 2);
    drop(lib);
    let lib = Library::open(&path, Box::new(clock.clone())).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    (opened(lib, &clock), cards, other)
}

#[test]
fn a_failing_write_is_reported_and_kept_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    // Another program holds the library: every write waits, then fails.
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    let state = settled(&shared);
    assert!(state.saving && state.failed.is_some(), "{state:?}");
    other.execute_batch("COMMIT").unwrap();
    // Kept: nothing is tried again until asked.
    thread::sleep(Duration::from_millis(100));
    assert!(settled(&shared).failed.is_some());
    shared.retry_writes();
    assert_eq!(settled(&shared), WriteState { saving: false, failed: None, gone: vec![] });
    assert_eq!(reviews(&shared).len(), 2);
}

#[test]
fn a_read_that_offers_cards_says_answers_wait_while_they_cant_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    assert!(settled(&shared).failed.is_some());
    // Read now, it would offer both cards again: it says why it can't.
    let mut ran = false;
    let read = shared.after_writes(|_| {
        ran = true;
        Ok(())
    });
    assert_eq!(
        (read, ran),
        (Err(CommandError::AnswersWaiting { answers: 2, elsewhere: false, unlocked: 0 }), false)
    );
    // A read that only shows the library answers all the same.
    assert_eq!(shared.after_own_writes(|_| Ok(())), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    // Saved on Try again: then the read answers, with both written.
    shared.retry_writes();
    assert_eq!(shared.after_writes(|lib| Ok(reviews_in(lib).len())), Ok(2));
}

#[test]
fn a_read_that_offers_cards_goes_ahead_past_a_failed_edit_with_no_answer_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let _ = shared.flush_edit(card, A);
    assert!(settled(&shared).failed.is_some());
    assert_eq!(shared.after_writes(|_| Ok(())), Ok(()));
    other.execute_batch("COMMIT").unwrap();
}

/// How long the drain takes over one answer the library never lets it
/// write, the writer having tried it first or not.
fn drain_while_held(writer_tries_first: bool) -> Duration {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    if !writer_tries_first {
        shared.hold_writer();
    }
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    // Either the writer's try has failed, or it took nothing.
    let state = if writer_tries_first { settled(&shared) } else { settle_briefly(&shared) };
    assert_eq!(state.failed.is_some(), writer_tries_first, "{state:?}");
    let started = Instant::now();
    shared.drain();
    let took = started.elapsed();
    other.execute_batch("COMMIT").unwrap();
    took
}

#[test]
fn drain_tries_an_answer_never_started_once() {
    // One try, at the database's own patience (5 s), and no more.
    let took = drain_while_held(false);
    assert!(took >= Duration::from_secs(4) && took < Duration::from_secs(8), "{took:?}");
}

#[test]
fn drain_tries_an_answer_that_failed_once_more() {
    // The writer's failed try doesn't count: the drain gives it one more.
    let took = drain_while_held(true);
    assert!(took >= Duration::from_secs(4) && took < Duration::from_secs(8), "{took:?}");
}

#[test]
fn nothing_is_queued_once_the_app_is_quitting() {
    let (shared, _, cards) = shared_with(1);
    shared.drain();
    assert!(matches!(
        shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000),
        Err(CommandError::Failed { .. })
    ));
    assert!(matches!(shared.retract_later("0"), Err(CommandError::Failed { .. })));
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    assert!(matches!(
        shared.edit_card_later(&cards[0], A, &seen, edit_front("x")),
        Err(CommandError::Failed { .. })
    ));
}

#[test]
fn an_edit_queued_after_an_answer_is_written_after_it() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared
        .edit_card_later(card, A, &seen, CardEdit { back: Some("Paris".into()), ..edit_front("France") })
        .unwrap();
    shared.review_later(&front(card), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    // Made a cloze while the first edit still waits: the front prompt goes,
    // but only after the answer to it, as queued.
    let cloze = CardEdit { kind: Some(CardKind::Cloze), ..edit_front("{{c1::France}}") };
    shared.edit_card_later(card, A, &seen, cloze).unwrap();
    assert_eq!(settled(&shared), WriteState { saving: false, failed: None, gone: vec![] });
    assert_eq!(reviews(&shared).len(), 1);
    let (_, outcome) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "{outcome:?}");
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!((now.front.as_str(), now.back.as_str()), ("{{c1::France}}", "Paris"));
}

#[test]
fn an_edit_from_an_older_read_is_not_written_with_a_newer_stamp() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let old = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let EditOutcomeView::Saved { seen: new } =
        shared.after_writes(|lib| commands::edit_card(lib, card, &old, edit_front("Elsewhere"))).unwrap()
    else {
        panic!("the first edit saves")
    };
    // A window that read the change edits from it; one that read before it
    // edits too, while the first still waits.
    shared.edit_card_later(card, A, &new, edit_front("Mine")).unwrap();
    shared.edit_card_later(card, A, &old, edit_front("Stale")).unwrap();
    let (_, outcome) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(outcome, EditOutcomeView::ChangedElsewhere { .. }), "{outcome:?}");
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!(now.front, "Mine");
}

#[test]
fn a_direct_write_waits_for_a_failed_answer_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    assert!(settled(&shared).failed.is_some());
    // Refused while the answer still can't be written: it is tried again first.
    let mut ran = false;
    let refused = shared.write_after_writes(|_| {
        ran = true;
        Ok(())
    });
    assert!(matches!(refused, Err(CommandError::Failed { .. })) && !ran, "{refused:?}");
    other.execute_batch("COMMIT").unwrap();
    // Adding a card follows the answer queued before it, which is written
    // first now the library is free again.
    let added = shared.write_after_writes(|lib| {
        let answers = reviews_in(lib).len();
        add(lib, 1);
        Ok(answers)
    });
    assert_eq!(added, Ok(1));
    assert_eq!(settled(&shared), WriteState { saving: false, failed: None, gone: vec![] });
}

/// An edit written before a later write fails settles as written: what the
/// queue met after it is no fault of this card's.
#[test]
fn an_edit_written_before_a_later_failure_is_settled() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    let card = &cards[0];
    let seen = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let mine = shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    assert!(matches!(shared.flush_edit(card, A), Ok(Some(_))), "the edit is written");
    // An answer queued after it fails before the edit's page asks again.
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    assert!(settled(&shared).failed.is_some());
    let settled_edit = shared.settle_edit(card, A);
    other.execute_batch("COMMIT").unwrap();
    let Ok(Some(SettledEdit { edit, result: Settled::Outcome(EditOutcomeView::Saved { .. }) })) =
        settled_edit
    else {
        panic!("settled as written: {settled_edit:?}")
    };
    assert_eq!(edit, mine);
    // The card's own edit held behind the failure still reports it.
    let seen = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("Again")).unwrap();
    assert!(matches!(shared.settle_edit(card, A), Err(CommandError::Failed { .. })));
    other.execute_batch("COMMIT").unwrap();
}

#[test]
fn a_discarded_edit_is_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    let card = &cards[0];
    let seen = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    assert!(matches!(shared.flush_edit(card, A), Err(CommandError::Failed { .. })));
    other.execute_batch("COMMIT").unwrap();
    // Left without saving: what an answer's retry writes no longer has it.
    shared.discard_edit(card, A).unwrap();
    assert_eq!(settled(&shared), WriteState { saving: false, failed: None, gone: vec![] });
    shared.retry_writes();
    shared.drain();
    let now = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!(now.front, "Country 0");
    assert_eq!(shared.settle_edit(card, A), Ok(None));
}

#[test]
fn an_edit_being_kept_on_quitting_cant_be_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    let card = &cards[0];
    let seen = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    // Quitting anyway has taken both to keep: the edit is in the kept file
    // now, and dropping it here would only lose what is queued behind it.
    let kept = shared.unsaved_items();
    assert_eq!(kept.len(), 2);
    assert!(matches!(shared.discard_edit(card, A), Err(CommandError::Failed { .. })));
    shared.forget_unsaved(kept.len());
    assert_eq!(shared.unsaved(), Unsaved { answers: 0, edits: 0, undos: 0 });
    other.execute_batch("COMMIT").unwrap();
}

#[test]
fn discarding_a_failed_edit_lets_the_answer_behind_it_write() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = on_disk(dir.path());
    let card = &cards[0];
    let seen = shared.with(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    assert!(matches!(shared.flush_edit(card, A), Err(CommandError::Failed { .. })));
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 4_000).unwrap();
    other.execute_batch("COMMIT").unwrap();
    // The failed head goes, and the answer behind it is written with no retry.
    shared.discard_edit(card, A).unwrap();
    assert_eq!(settled(&shared), WriteState { saving: false, failed: None, gone: vec![] });
    assert_eq!(shared.with(|lib| Ok(reviews_in(lib).len())), Ok(1));
    assert_eq!(shared.settle_edit(&cards[1], A), Ok(None), "no stale fault for another card");
}

#[test]
fn discarding_keeps_another_windows_edits_of_the_card() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let first = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let edit_back = |text: &str| CardEdit { front: None, back: Some(text.into()), ..edit_front("") };
    shared.edit_card_later(card, A, &first, edit_back("One")).unwrap();
    let (_, EditOutcomeView::Saved { seen: later }) = written(shared.flush_edit(card, A).unwrap()) else {
        panic!("the first edit saves")
    };
    // A window opened before that save edits the card; this one edits it
    // again, then leaves without saving.
    let theirs = shared.edit_card_later(card, B, &first, edit_front("Theirs")).unwrap();
    shared.edit_card_later(card, A, &later, edit_back("Two")).unwrap();
    shared.discard_edit(card, A).unwrap();
    let (edit, outcome) = written(shared.flush_edit(card, B).unwrap());
    assert_eq!(edit, theirs);
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "{outcome:?}");
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    assert_eq!((now.front.as_str(), now.back.as_str()), ("Theirs", "One"));
}

#[test]
fn a_held_writer_leaves_every_answer_to_the_drain() {
    let (shared, _, cards) = shared_with(1);
    shared.hold_writer();
    for grade in [Grade::Again, Grade::Good, Grade::Easy] {
        shared.review_later(&front(&cards[0]), grade, StudyMode::Flip, 1_000).unwrap();
    }
    assert!(settle_briefly(&shared).saving, "the writer took nothing");
    assert_eq!(shared.with(|lib| Ok(reviews_in(lib).len())), Ok(0));
    shared.drain();
    assert_eq!(shared.with(|lib| Ok(reviews_in(lib).len())), Ok(3));
}

fn settle_briefly(shared: &Arc<Shared>) -> WriteState {
    shared.settle_writes(Duration::from_millis(200))
}

/// The card as stored now: front and back.
fn sides(shared: &Arc<Shared>, card: &str) -> (String, String) {
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap();
    (now.front, now.back)
}

fn edit_back(text: &str) -> CardEdit {
    CardEdit { front: None, back: Some(text.into()), ..edit_front("") }
}

/// A deck made and deleted: moving a card into it is refused when written.
fn deleted_deck(shared: &Arc<Shared>) -> String {
    shared
        .after_writes(|lib| {
            let deck = commands::create_deck(lib, "Old", None)?;
            lib.delete(EntityRef::Deck(deck.parse().unwrap()))?;
            Ok(deck)
        })
        .unwrap()
}

#[test]
fn two_editors_on_one_card_each_keep_their_own_fields() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    // Two editors open on the card from the same read, each changing its own field.
    shared.edit_card_later(card, A, &seen, edit_back("Mine")).unwrap();
    shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    let (_, mine) = written(shared.flush_edit(card, A).unwrap());
    let (_, theirs) = written(shared.flush_edit(card, B).unwrap());
    assert!(matches!(mine, EditOutcomeView::Saved { .. }), "{mine:?}");
    assert!(matches!(theirs, EditOutcomeView::Saved { .. }), "{theirs:?}");
    assert_eq!(sides(&shared, card), ("Theirs".into(), "Mine".into()));
}

#[test]
fn two_editors_changing_one_field_from_one_read_never_lose_either() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    let (_, mine) = written(shared.flush_edit(card, A).unwrap());
    let (_, theirs) = written(shared.flush_edit(card, B).unwrap());
    assert!(matches!(mine, EditOutcomeView::Saved { .. }), "{mine:?}");
    // B read the card before A's save, and changes the same field: B hears
    // of A's change, which stands.
    let EditOutcomeView::ChangedElsewhere { card: now } = theirs else { panic!("{theirs:?}") };
    assert_eq!(now.front, "Mine");
    assert_eq!(sides(&shared, card).0, "Mine");
}

#[test]
fn an_editor_keeps_its_own_later_edits_past_another_editors_other_field() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("Fran")).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    shared.edit_card_later(card, B, &seen, edit_back("Paris")).unwrap();
    written(shared.flush_edit(card, B).unwrap());
    // A hadn't heard of its own save, and goes on typing in the same field.
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let (_, outcome) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "{outcome:?}");
    assert_eq!(sides(&shared, card), ("France".into(), "Paris".into()));
}

#[test]
fn an_editors_own_save_never_hands_it_another_editors_change() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("A front")).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    shared.edit_card_later(card, B, &seen, edit_back("B back")).unwrap();
    let (_, saved) = written(shared.flush_edit(card, B).unwrap());
    let EditOutcomeView::Saved { seen: now } = saved else { panic!("{saved:?}") };
    // B heard of its own save, never of A's: its front edit meets A's.
    shared.edit_card_later(card, B, &now, edit_front("B front")).unwrap();
    let (_, outcome) = written(shared.flush_edit(card, B).unwrap());
    assert!(matches!(outcome, EditOutcomeView::ChangedElsewhere { .. }), "{outcome:?}");
    assert_eq!(sides(&shared, card), ("A front".into(), "B back".into()));
}

#[test]
fn another_editors_change_of_kind_meets_an_edit_of_the_text() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let reversed = CardEdit { kind: Some(CardKind::Reversed), front: None, ..edit_front("") };
    shared.edit_card_later(card, A, &seen, reversed).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    shared.edit_card_later(card, B, &seen, edit_front("B front")).unwrap();
    let (_, outcome) = written(shared.flush_edit(card, B).unwrap());
    let EditOutcomeView::ChangedElsewhere { card: now } = outcome else { panic!("{outcome:?}") };
    assert_eq!((now.kind, now.front.as_str()), (CardKind::Reversed, "Country 0"));
}

#[test]
fn an_edit_kept_on_quitting_goes_from_its_own_read_past_another_editors_change() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("Mine")).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    shared.hold_writer();
    shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    let kept = shared.unsaved_items();
    // Kept from B's own read: replayed, it meets A's change as one made
    // since, never overwrites it.
    assert!(matches!(&kept[..], [Kept::Edit { seen: s, .. }] if *s == seen), "{kept:?}");
}

#[test]
fn each_editor_settles_only_its_own_edits() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let mine = shared.edit_card_later(card, A, &seen, edit_back("Mine")).unwrap();
    let theirs = shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    assert_eq!(written(shared.settle_edit(card, A).unwrap()).0, mine);
    assert_eq!(written(shared.settle_edit(card, B).unwrap()).0, theirs);
    // An editor that queued nothing hears of nothing.
    assert_eq!(shared.settle_edit(card, "editor-c"), Ok(None));
}

#[test]
fn a_refused_edit_names_itself_and_never_reaches_another_editor() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let gone_deck = deleted_deck(&shared);
    let refused = shared
        .edit_card_later(card, A, &seen, CardEdit { deck: Some(gone_deck), ..edit_front("Which?") })
        .unwrap();
    let theirs = shared.flush_edit(card, A);
    // A later editor of the card never hears that old refusal: not before
    // it edits, nor after.
    assert_eq!(shared.settle_edit(card, B), Ok(None));
    let later = shared.edit_card_later(card, B, &seen, edit_back("Later")).unwrap();
    let (edit, outcome) = written(shared.flush_edit(card, B).unwrap());
    assert_eq!(edit, later);
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "{outcome:?}");
    // The refused editor hears which of its edits was refused, and why.
    assert_eq!(theirs, Ok(Some(SettledEdit { edit: refused, result: Settled::Refused(CommandError::Gone) })));
}

#[test]
fn discarding_drops_only_that_editors_edits() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    // Nothing is written until B has left, however slow this thread is.
    let (release, holder) = hold(&shared);
    shared.edit_card_later(card, A, &seen, edit_back("Kept")).unwrap();
    shared.edit_card_later(card, B, &seen, edit_front("Dropped")).unwrap();
    // B leaves without saving: A's edit, from the same read, is still written.
    shared.discard_edit(card, B).unwrap();
    drop(release);
    holder.join().unwrap();
    let (_, outcome) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "{outcome:?}");
    assert_eq!(sides(&shared, card), ("Country 0".into(), "Kept".into()));
    assert_eq!(shared.settle_edit(card, B), Ok(None));
}

/// Three answers queued while another program holds the library, left to
/// the drain on quitting: how long it took, and what it left.
fn drain_three_held_answers(dir: &Path) -> (Arc<Shared>, Duration, Unsaved) {
    let (shared, cards, other) = on_disk(dir);
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    for grade in [Grade::Again, Grade::Good, Grade::Easy] {
        shared.review_later(&front(&cards[0]), grade, StudyMode::Flip, 1_000).unwrap();
    }
    let started = Instant::now();
    let unsaved = shared.drain();
    let took = started.elapsed();
    other.execute_batch("COMMIT").unwrap();
    eprintln!("the drain over 3 answers it couldn't write took {took:?}");
    (shared, took, unsaved)
}

#[test]
fn the_drain_stops_at_the_first_failure_and_keeps_the_rest_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, took, unsaved) = drain_three_held_answers(dir.path());
    // One try, at the database's own patience (5 s), not one per answer.
    assert!(took < Duration::from_secs(8), "{took:?}");
    assert_eq!(unsaved, Unsaved { answers: 3, edits: 0, undos: 0 });
    // All three kept: once the library is free they are written, in order.
    assert_eq!(shared.drain(), Unsaved::default());
    let grades: Vec<_> = shared.with(|lib| Ok(reviews_in(lib))).unwrap().into_iter().map(|r| r.1).collect();
    assert_eq!(grades, ["Again", "Good", "Easy"]);
}

#[test]
fn two_drains_at_once_write_each_item_once() {
    let (shared, _, cards) = shared_with(1);
    shared.hold_writer();
    let grades = [Grade::Again, Grade::Hard, Grade::Good, Grade::Easy];
    for grade in grades.iter().cycle().take(200) {
        shared.review_later(&front(&cards[0]), *grade, StudyMode::Flip, 1_000).unwrap();
    }
    // The system quits the app while a held quit is being tried again.
    let other = {
        let shared = Arc::clone(&shared);
        thread::spawn(move || shared.drain())
    };
    let mine = shared.drain();
    let theirs = other.join().unwrap();
    assert_eq!((mine, theirs), (Unsaved::default(), Unsaved::default()));
    assert_eq!(shared.with(|lib| Ok(reviews_in(lib).len())), Ok(200));
}

#[test]
fn an_editor_writes_on_from_its_own_save_after_another_editors_edit_is_refused() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("Fran")).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    let (_, theirs) = written(shared.flush_edit(card, B).unwrap());
    assert!(matches!(theirs, EditOutcomeView::ChangedElsewhere { .. }), "{theirs:?}");
    // Nothing but A's own save changed the card: A writes on from it.
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let (_, outcome) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(outcome, EditOutcomeView::Saved { .. }), "A's own follow-on: {outcome:?}");
}

#[test]
fn an_editors_edit_kept_after_another_editors_refusal_goes_from_its_own_save() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("Fran")).unwrap();
    let (_, saved) = written(shared.flush_edit(card, A).unwrap());
    let EditOutcomeView::Saved { seen: now } = saved else { panic!("{saved:?}") };
    shared.edit_card_later(card, B, &seen, edit_front("Theirs")).unwrap();
    written(shared.flush_edit(card, B).unwrap());
    shared.hold_writer();
    shared.edit_card_later(card, A, &seen, edit_front("France")).unwrap();
    let kept = shared.unsaved_items();
    assert!(matches!(&kept[..], [Kept::Edit { seen: s, .. }] if *s == now), "{kept:?}");
}

#[test]
fn an_editors_own_save_still_goes_on_after_another_editors_edit_is_refused() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let gone = deleted_deck(&shared);
    shared.edit_card_later(card, A, &seen, edit_front("A1")).unwrap();
    assert!(matches!(written(shared.flush_edit(card, A).unwrap()).1, EditOutcomeView::Saved { .. }));
    // B moves the card to a deck deleted since: refused, nothing written.
    let moved = CardEdit { deck: Some(gone), front: None, ..edit_front("") };
    shared.edit_card_later(card, B, &seen, moved).unwrap();
    assert!(matches!(
        shared.flush_edit(card, B).unwrap(),
        Some(SettledEdit { result: Settled::Refused(_), .. })
    ));
    // A's page hasn't heard of its own save yet, so it still sends from the read.
    shared.edit_card_later(card, A, &seen, edit_front("A2")).unwrap();
    let (_, later) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(later, EditOutcomeView::Saved { .. }), "{later:?}");
    assert_eq!(sides(&shared, card).0, "A2");
}

#[test]
fn an_editors_own_save_still_goes_on_after_its_own_edit_is_refused() {
    let (shared, _, cards) = shared_with(1);
    let card = &cards[0];
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    let gone = deleted_deck(&shared);
    shared.edit_card_later(card, A, &seen, edit_front("A1")).unwrap();
    written(shared.flush_edit(card, A).unwrap());
    let moved = CardEdit { deck: Some(gone), ..edit_front("A1") };
    shared.edit_card_later(card, A, &seen, moved).unwrap();
    assert!(matches!(
        shared.flush_edit(card, A).unwrap(),
        Some(SettledEdit { result: Settled::Refused(_), .. })
    ));
    shared.edit_card_later(card, A, &seen, edit_front("A2")).unwrap();
    let (_, later) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(later, EditOutcomeView::Saved { .. }), "{later:?}");
    assert_eq!(sides(&shared, card).0, "A2");
}

#[test]
fn an_editors_own_save_still_goes_on_after_its_card_is_deleted_and_comes_back() {
    let (shared, clock, cards) = shared_with(1);
    let card = &cards[0];
    let id: CardId = card.parse().unwrap();
    let seen = shared.after_writes(|lib| commands::card_for_edit(lib, card)).unwrap().unwrap().seen;
    shared.edit_card_later(card, A, &seen, edit_front("A1")).unwrap();
    assert!(matches!(written(shared.flush_edit(card, A).unwrap()).1, EditOutcomeView::Saved { .. }));
    // A phone that has the card.
    let phone_clock = ManualClock::new(T0);
    let mut phone = Library::open_in_memory(Box::new(phone_clock.clone())).unwrap();
    let none = VersionVector::default();
    phone.apply_remote(&shared.after_writes(|lib| Ok(lib.events_since(&none)?)).unwrap()).unwrap();
    // Deleted here, so B's edit finds it gone.
    clock.set(T0 + 60_000);
    shared.after_writes(|lib| Ok(lib.delete(EntityRef::Card(id))?)).unwrap();
    shared.edit_card_later(card, B, &seen, edit_front("B1")).unwrap();
    assert!(matches!(written(shared.flush_edit(card, B).unwrap()).1, EditOutcomeView::Gone));
    // The phone edited the back after the delete: syncing it brings the card back.
    phone_clock.set(T0 + 120_000);
    phone.edit_card(id, vec![CardField::Back("Phone".into())]).unwrap();
    let from_phone = phone.events_since(&none).unwrap();
    shared.after_writes(|lib| Ok(lib.apply_remote(&from_phone)?)).unwrap();
    // A's page hasn't heard of its own save yet, so it still sends from the read.
    shared.edit_card_later(card, A, &seen, edit_front("A2")).unwrap();
    let (_, later) = written(shared.flush_edit(card, A).unwrap());
    assert!(matches!(later, EditOutcomeView::Saved { .. }), "{later:?}");
    assert_eq!(sides(&shared, card), ("A2".into(), "Phone".into()));
}
