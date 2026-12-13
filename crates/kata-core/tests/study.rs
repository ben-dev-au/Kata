// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reviewing, prompt schedules and the read models.

use kata_core::CoreError;
use kata_core::clock::{ManualClock, WallClock as _};
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{CardId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::{DAY_MS, PromptSchedule};
use kata_core::store::{DeckSummary, Library, Scope};

const T0: i64 = 1_764_800_000_000;

fn library() -> (Library, ManualClock) {
    let clock = ManualClock::new(T0);
    (Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock)
}

fn card(kind: CardKind, front: &str) -> NewCard {
    NewCard { kind, front: front.into(), back: "A".into(), extra: String::new(), tags: vec![] }
}

fn front(card: CardId) -> PromptRef {
    PromptRef { card, key: PromptKey::Front }
}

fn summary(lib: &Library, name: &str) -> DeckSummary {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.name == name).unwrap()
}

#[test]
fn new_card_is_next() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let next = lib.next_prompt(Scope::All).unwrap().unwrap();
    assert_eq!(next.prompt, front(id));
    assert_eq!(
        (next.deck, next.kind, next.front.as_str(), next.back.as_str()),
        (deck, CardKind::Basic, "Q", "A")
    );
    assert_eq!(lib.next_prompt(Scope::Deck(deck)).unwrap().unwrap().prompt, front(id));
}

#[test]
fn good_review_moves_due_into_future_and_off_next() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let schedule = lib.review(front(id), Grade::Good, StudyMode::Flip, 3_000).unwrap().schedule;
    assert!(schedule.due_ms.unwrap() > T0);
    assert_eq!(lib.next_prompt(Scope::All).unwrap(), None);
    clock.set(schedule.due_ms.unwrap());
    assert_eq!(lib.next_prompt(Scope::All).unwrap().unwrap().prompt, front(id));
    let detail = lib.card(id).unwrap().unwrap();
    assert_eq!(detail.prompts, [(PromptKey::Front, schedule)]);
}

#[test]
fn again_comes_back_before_good() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic, "1"), card(CardKind::Basic, "2")]).unwrap();
    lib.review(front(ids[0]), Grade::Good, StudyMode::Flip, 0).unwrap();
    let again = lib.review(front(ids[1]), Grade::Again, StudyMode::Flip, 0).unwrap().schedule;
    clock.set(again.due_ms.unwrap());
    assert_eq!(lib.next_prompt(Scope::All).unwrap().unwrap().prompt, front(ids[1]));
}

#[test]
fn due_prompts_come_before_new_ones() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let old = lib.add_card(deck, card(CardKind::Basic, "old")).unwrap();
    let due = lib.review(front(old), Grade::Again, StudyMode::Flip, 0).unwrap().schedule.due_ms.unwrap();
    lib.add_card(deck, card(CardKind::Basic, "new")).unwrap();
    clock.set(due + 1);
    assert_eq!(lib.next_prompt(Scope::All).unwrap().unwrap().prompt, front(old));
}

#[test]
fn deck_counts_due_new_total() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib
        .add_cards(
            deck,
            vec![card(CardKind::Basic, "1"), card(CardKind::Reversed, "2"), card(CardKind::Basic, "3")],
        )
        .unwrap();
    let s = summary(&lib, "D");
    assert_eq!((s.due, s.new, s.total), (0, 4, 3));
    let due = lib.review(front(ids[0]), Grade::Again, StudyMode::Flip, 0).unwrap().schedule.due_ms.unwrap();
    clock.set(due);
    let s = summary(&lib, "D");
    assert_eq!((s.due, s.new, s.total), (1, 3, 3));
}

#[test]
fn suspended_cards_are_skipped() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
    assert_eq!(lib.next_prompt(Scope::All).unwrap(), None);
    let s = summary(&lib, "D");
    assert_eq!((s.new, s.total), (0, 1));
}

#[test]
fn removing_a_cloze_deactivates_its_prompt_but_keeps_history() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Cloze, "{{c1::a}} {{c2::b}}")).unwrap();
    let c2 = PromptRef { card: id, key: PromptKey::cloze(2).unwrap() };
    let reviewed = lib.review(c2, Grade::Good, StudyMode::Flip, 0).unwrap().schedule;
    clock.advance(1_000);
    lib.edit_card(id, vec![CardField::Front("{{c1::a}} b".into())]).unwrap();
    let keys: Vec<_> = lib.card(id).unwrap().unwrap().prompts.into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, [PromptKey::cloze(1).unwrap()]);
    assert!(matches!(lib.review(c2, Grade::Good, StudyMode::Flip, 0), Err(CoreError::NotFound(_))));
    clock.advance(1_000);
    lib.edit_card(id, vec![CardField::Front("{{c1::a}} {{c2::b}}".into())]).unwrap();
    let prompts = lib.card(id).unwrap().unwrap().prompts;
    assert_eq!(
        prompts,
        [(PromptKey::cloze(1).unwrap(), PromptSchedule::default()), (PromptKey::cloze(2).unwrap(), reviewed)]
    );
}

#[test]
fn cloze_card_without_clozes_never_appears_in_next() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Cloze, "no clozes here")).unwrap();
    assert_eq!(lib.next_prompt(Scope::All).unwrap(), None);
    assert_eq!(lib.card(id).unwrap().unwrap().prompts, []);
    assert_eq!(summary(&lib, "D").total, 1);
}

#[test]
fn cards_page_walks_all_cards_once() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let other = lib.create_deck("Other", None).unwrap();
    let ids = lib.add_cards(deck, (0..250).map(|i| card(CardKind::Basic, &i.to_string())).collect()).unwrap();
    lib.add_card(other, card(CardKind::Basic, "elsewhere")).unwrap();
    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let page = lib.cards_page(deck, after, 100).unwrap();
        if page.is_empty() {
            break;
        }
        assert!(page.len() <= 100);
        after = Some(page.last().unwrap().id);
        seen.extend(page.into_iter().map(|row| row.id));
    }
    assert_eq!(seen, ids);
}

#[test]
fn deleted_cards_are_not_counted_or_shown() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic, "1"), card(CardKind::Basic, "2")]).unwrap();
    lib.delete(EntityRef::Card(ids[0])).unwrap();
    let s = summary(&lib, "D");
    assert_eq!((s.new, s.total), (1, 1));
    assert_eq!(lib.cards_page(deck, None, 10).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), [ids[1]]);
    assert_eq!(lib.next_prompt(Scope::All).unwrap().unwrap().prompt, front(ids[1]));
    assert!(matches!(
        lib.review(front(ids[0]), Grade::Good, StudyMode::Flip, 0),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn decks_and_collections_list_live_ones_by_name() {
    let (mut lib, _) = library();
    let uni = lib.create_collection("Uni").unwrap();
    let art = lib.create_collection("Art").unwrap();
    lib.create_deck("b", Some(uni)).unwrap();
    let a = lib.create_deck("a", None).unwrap();
    let gone = lib.create_deck("gone", None).unwrap();
    lib.delete(EntityRef::Deck(gone)).unwrap();
    lib.delete(EntityRef::Collection(art)).unwrap();
    let names: Vec<_> =
        lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| (d.name, d.collection)).collect();
    assert_eq!(names, [("a".to_string(), None), ("b".to_string(), Some(uni))]);
    let cols: Vec<_> = lib.collections().unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(cols, ["Uni"]);
    assert_eq!(summary(&lib, "a").id, a);
}

#[test]
fn every_review_is_recorded_with_its_mode() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    for mode in
        [StudyMode::Flip, StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match, StudyMode::Cram]
    {
        lib.review(front(id), Grade::Good, mode, 0).unwrap();
    }
    assert_eq!(lib.card(id).unwrap().unwrap().prompts[0].1.reps, 5);
}

#[test]
fn reviewing_later_uses_elapsed_time() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let first = lib.review(front(id), Grade::Good, StudyMode::Flip, 0).unwrap().schedule;
    clock.advance(30 * DAY_MS);
    let second = lib.review(front(id), Grade::Good, StudyMode::Flip, 0).unwrap().schedule;
    assert!(second.due_ms.unwrap() - (T0 + 30 * DAY_MS) > first.due_ms.unwrap() - T0);
}

#[test]
fn counts_and_next_follow_moves_suspends_and_deletes() {
    let (mut lib, _) = library();
    let from = lib.create_deck("From", None).unwrap();
    let to = lib.create_deck("To", None).unwrap();
    let ids = lib.add_cards(from, vec![card(CardKind::Reversed, "r"), card(CardKind::Basic, "b")]).unwrap();
    lib.edit_card(ids[0], vec![CardField::Deck(to)]).unwrap();
    assert_eq!((summary(&lib, "From").new, summary(&lib, "To").new), (1, 2));
    assert_eq!(lib.next_prompt(Scope::Deck(to)).unwrap().unwrap().prompt, front(ids[0]));
    lib.edit_card(ids[0], vec![CardField::Suspended(true)]).unwrap();
    assert_eq!(lib.next_prompt(Scope::Deck(to)).unwrap(), None);
    lib.edit_card(ids[0], vec![CardField::Suspended(false)]).unwrap();
    assert_eq!(summary(&lib, "To").new, 2);
    lib.delete(EntityRef::Card(ids[1])).unwrap();
    assert_eq!(lib.next_prompt(Scope::Deck(from)).unwrap(), None);
    assert_eq!(lib.next_prompt(Scope::All).unwrap().unwrap().prompt, front(ids[0]));
}

/// Found by review: with the wall clock set back, Again was folded before the
/// earlier Good and the prompt stayed away for a day.
#[test]
fn again_after_clock_steps_back_brings_prompt_back() {
    let (mut lib, clock) = library();
    clock.set(T0 + DAY_MS);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.review(front(id), Grade::Good, StudyMode::Flip, 0).unwrap();
    clock.set(T0);
    let again = lib.review(front(id), Grade::Again, StudyMode::Flip, 0).unwrap().schedule;
    assert!(again.due_ms.unwrap() < T0 + DAY_MS + 3_600_000, "due {:?}", again.due_ms);
    assert_eq!(again.reps, 2);
}

/// Found by the pull request review: after a review synced from a device
/// whose clock was ahead, a local Again was stamped at the same instant. Ties
/// go to the writer id, so when this device's id sorted first, the synced
/// Easy counted as the later answer and the Again was lost.
#[test]
fn again_after_a_synced_review_from_ahead_counts_as_later() {
    let ahead = ManualClock::new(T0 + DAY_MS);
    let mut remote = Library::open_in_memory(Box::new(ahead)).unwrap();
    let deck = remote.create_deck("D", None).unwrap();
    let id = remote.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    remote.review(front(id), Grade::Easy, StudyMode::Flip, 0).unwrap();
    let events = remote.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    // A local writer whose id sorts before the remote one: the order that lost.
    let (mut local, _) = std::iter::repeat_with(library).find(|(l, _)| l.device() < remote.device()).unwrap();
    local.apply_remote(&events).unwrap();
    let again = local.review(front(id), Grade::Again, StudyMode::Flip, 0).unwrap().schedule;
    assert_eq!(again.lapses, 1, "the Again must be the latest answer: {again:?}");
    assert!(again.due_ms.unwrap() < T0 + 2 * DAY_MS, "due {:?}", again.due_ms);
}

/// Raised in the pull request review: when the last review is dated at the
/// largest possible time, no later time exists, so a new review would tie
/// with it and could fold first. It is refused instead.
#[test]
fn review_after_one_dated_at_the_end_of_time_is_refused() {
    let mut remote = Library::open_in_memory(Box::new(ManualClock::new(i64::MAX))).unwrap();
    let deck = remote.create_deck("D", None).unwrap();
    let id = remote.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    remote.review(front(id), Grade::Easy, StudyMode::Flip, 0).unwrap();
    let events = remote.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let (mut local, _) = library();
    local.apply_remote(&events).unwrap();
    let result = local.review(front(id), Grade::Again, StudyMode::Flip, 0);
    assert!(matches!(result, Err(CoreError::InvalidInput(_))), "{result:?}");
}

/// Decision 79: a card suspended on another device while it's in a session
/// keeps both: the answer given is recorded, and the card stays suspended.
#[test]
fn answering_a_card_suspended_meanwhile_keeps_the_answer_and_the_suspension() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    // Loaded into the session, then suspended elsewhere.
    let asked = front(id);
    lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
    lib.review(asked, Grade::Good, StudyMode::Flip, 3_000).unwrap();
    assert_eq!(summary(&lib, "D").reviewed_today, 1);
    assert!(lib.card(id).unwrap().unwrap().suspended);
    assert_eq!(lib.next_prompt(Scope::All).unwrap(), None);
}

/// Each device takes in everything the other has written.
fn exchange(a: &mut Library, b: &mut Library) {
    let none = kata_core::version_vector::VersionVector::default();
    let from_a = a.events_since(&none).unwrap();
    let from_b = b.events_since(&none).unwrap();
    b.apply_remote(&from_a).unwrap();
    a.apply_remote(&from_b).unwrap();
}

/// Decision 79 across two real devices: the session device answers a card
/// the other device suspended, before or after the suspension arrives. Both
/// end with the answer and the suspension.
#[test]
fn a_card_suspended_on_another_device_keeps_the_answer_and_the_suspension_on_both() {
    for suspension_arrives_first in [true, false] {
        let (mut session, _) = library();
        let (mut other, _) = library();
        let deck = session.create_deck("D", None).unwrap();
        let id = session.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
        exchange(&mut session, &mut other);
        let asked = front(id);
        other.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
        if suspension_arrives_first {
            exchange(&mut session, &mut other);
        }
        session.review(asked, Grade::Good, StudyMode::Flip, 3_000).unwrap();
        exchange(&mut session, &mut other);
        for (name, lib) in [("session", &session), ("other", &other)] {
            let at = format!("{name}, suspension first: {suspension_arrives_first}");
            assert_eq!(summary(lib, "D").reviewed_today, 1, "{at}");
            assert!(lib.card(id).unwrap().unwrap().suspended, "{at}");
            assert_eq!(lib.next_prompt(Scope::All).unwrap(), None, "{at}");
        }
    }
}

/// A card can arrive before its deck (another device's file synced first).
/// Until the deck arrives the card is in no deck the app lists, so study
/// doesn't offer it either.
#[test]
fn a_card_whose_deck_has_not_arrived_is_not_offered() {
    let none = kata_core::version_vector::VersionVector::default();
    let (mut a, _) = library();
    let deck = a.create_deck("D", None).unwrap();
    let (mut b, _) = library();
    b.apply_remote(&a.events_since(&none).unwrap()).unwrap();
    b.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let all = b.events_since(&none).unwrap();
    let (from_a, from_b): (Vec<_>, Vec<_>) = all.into_iter().partition(|e| e.id.device == a.device());
    let (mut local, _) = library();
    local.apply_remote(&from_b).unwrap();
    assert_eq!(local.decks(&Day::utc(T0)).unwrap(), vec![]);
    assert_eq!(local.next_prompt(Scope::All).unwrap(), None);
    local.apply_remote(&from_a).unwrap();
    assert!(local.next_prompt(Scope::All).unwrap().is_some());
}

/// A deck row first made by its delete still lets a card that was waiting
/// for it be offered: a card added on another device as the deck was
/// deleted brings the deck back, as `DECK_IS_LIVE` says.
#[test]
fn a_waiting_card_is_offered_once_its_deck_arrives_by_a_delete() {
    let none = kata_core::version_vector::VersionVector::default();
    let (mut a, _) = library();
    let deck = a.create_deck("D", None).unwrap();
    let (mut b, _) = library();
    b.apply_remote(&a.events_since(&none).unwrap()).unwrap();
    b.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let made = a.events_since(&none).unwrap();
    a.delete(EntityRef::Deck(deck)).unwrap();
    let deleted: Vec<_> = a.events_since(&none).unwrap().into_iter().filter(|e| !made.contains(e)).collect();
    let from_b: Vec<_> =
        b.events_since(&none).unwrap().into_iter().filter(|e| e.id.device == b.device()).collect();
    let (mut local, _) = library();
    local.apply_remote(&from_b).unwrap();
    assert_eq!(local.next_prompt(Scope::All).unwrap(), None);
    // Only the delete has come: the row it makes is enough.
    local.apply_remote(&deleted).unwrap();
    assert!(local.next_prompt(Scope::All).unwrap().is_some());
}

/// Studying a deck asks the cards of every deck inside it too (Phase 8b).
#[test]
fn studying_a_parent_asks_its_sub_decks_cards() {
    let (mut lib, _clock) = library();
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    let deeper = lib.create_deck("Deeper", None).unwrap();
    lib.set_deck(topic, vec![kata_core::event::DeckField::Parent(Some(course))]).unwrap();
    lib.set_deck(deeper, vec![kata_core::event::DeckField::Parent(Some(topic))]).unwrap();
    let id = lib.add_card(deeper, card(CardKind::Basic, "deep")).unwrap();
    assert_eq!(lib.next_prompt(Scope::Deck(course)).unwrap().unwrap().prompt, front(id));
    assert_eq!(lib.next_prompt(Scope::Deck(topic)).unwrap().unwrap().prompt, front(id));
    let other = lib.create_deck("Other", None).unwrap();
    assert_eq!(lib.next_prompt(Scope::Deck(other)).unwrap(), None);
}

/// A card added on another device to a deck archived here stays hidden.
#[test]
fn a_card_added_elsewhere_to_an_archived_deck_stays_hidden() {
    let (mut here, _a) = library();
    let (mut there, _b) = library();
    let deck = here.create_deck("Deck", None).unwrap();
    there.apply_remote(&here.events_since(&there.version_vector().unwrap()).unwrap()).unwrap();
    here.set_deck(deck, vec![kata_core::event::DeckField::Archived(true)]).unwrap();
    there.add_card(deck, card(CardKind::Basic, "late")).unwrap();
    here.apply_remote(&there.events_since(&here.version_vector().unwrap()).unwrap()).unwrap();
    assert_eq!(here.next_prompt(Scope::All).unwrap(), None);
    assert!(here.decks(&Day::utc(0)).unwrap().iter().all(|d| d.id != deck), "left off the deck list");
}

/// The deck list says when a deck was last studied (an answer undone aside)
/// and last changed, to sort by (decision 120).
#[test]
fn a_deck_says_when_it_was_last_studied_and_changed() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    assert_eq!((summary(&lib, "D").last_studied, summary(&lib, "D").changed), (None, T0));
    clock.advance(1_000);
    let first = lib.review(front(id), Grade::Good, StudyMode::Flip, 0).unwrap().review;
    assert_eq!(summary(&lib, "D").last_studied, Some(T0 + 1_000));
    assert_eq!(summary(&lib, "D").changed, T0, "an answer is no change");
    lib.retract(first).unwrap();
    assert_eq!(summary(&lib, "D").last_studied, None, "undone");
    clock.advance(1_000);
    lib.edit_card(id, vec![CardField::Back("B".into())]).unwrap();
    assert_eq!(summary(&lib, "D").changed, T0 + 2_000);
}

/// A resting deck says when it comes round again (decision 129): its next
/// prompt's due time, once nothing is due now.
#[test]
fn next_due_is_the_earliest_due_time_when_nothing_is_due() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let first = lib.add_card(deck, card(CardKind::Basic, "Q1")).unwrap();
    let second = lib.add_card(deck, card(CardKind::Basic, "Q2")).unwrap();
    assert_eq!(summary(&lib, "D").next_due, None, "nothing scheduled yet");
    let soon = lib.review(front(first), Grade::Again, StudyMode::Flip, 0).unwrap().schedule.due_ms.unwrap();
    let later = lib.review(front(second), Grade::Easy, StudyMode::Flip, 0).unwrap().schedule.due_ms.unwrap();
    assert!(soon < later);
    assert_eq!(summary(&lib, "D").next_due, Some(soon), "the earliest");
    clock.advance(soon - clock.now_ms());
    assert_eq!(summary(&lib, "D").due, 1);
    assert_eq!(summary(&lib, "D").next_due, None, "something is due now");
}
