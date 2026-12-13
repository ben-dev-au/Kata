// SPDX-License-Identifier: AGPL-3.0-or-later
//! What each study mode asks, a page at a time.

mod common;

use common::{HOUR_MS, T0, device_at, send};
use kata_core::CoreError;
use kata_core::answer::{Accents, Answer, typed_matches};
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{Ask, CardState, Library, NEW_PER_DAY, Scope, StudyPrompt, StudyQuery};
use proptest::prelude::*;

const DAY_START: i64 = T0 - HOUR_MS;

fn qa(kind: CardKind, front: &str, back: &str) -> NewCard {
    NewCard { kind, front: front.into(), back: back.into(), extra: String::new(), tags: vec![] }
}

fn basic(n: usize) -> Vec<NewCard> {
    (0..n).map(|i| qa(CardKind::Basic, &format!("Q{i}"), &format!("Answer {i}"))).collect()
}

fn query(scope: Scope, mode: StudyMode) -> StudyQuery {
    StudyQuery { scope, mode, day: Day::utc(DAY_START), cards: None, ask: Ask::Today }
}

/// Every prompt the query asks, in pages of `size`.
fn walk(lib: &Library, query: &StudyQuery, size: u32) -> Vec<StudyPrompt> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..10_000 {
        let page = lib.study(query, after.as_deref(), size).unwrap();
        if after.is_none() {
            assert!(page.total.is_some(), "the first page is counted");
        }
        out.extend(page.prompts);
        match page.next {
            Some(next) => after = Some(next),
            None => return out,
        }
    }
    panic!("pages never ended");
}

fn cards_of(prompts: &[StudyPrompt]) -> Vec<CardId> {
    prompts.iter().map(|p| p.view.prompt.card).collect()
}

fn front(card: CardId) -> PromptRef {
    PromptRef { card, key: PromptKey::Front }
}

fn library_with_deck() -> (Library, ManualClock, DeckId) {
    let (mut lib, clock) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    (lib, clock, deck)
}

#[test]
fn flip_asks_the_most_overdue_first() {
    let (mut lib, clock, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(4)).unwrap();
    // Reviewed an hour apart, all Good: due an hour apart, in that order.
    for (i, id) in [ids[2], ids[0], ids[1]].into_iter().enumerate() {
        clock.set(T0 + i64::try_from(i).unwrap() * HOUR_MS);
        lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    }
    clock.set(T0 + 365 * 24 * HOUR_MS);
    let mut q = query(Scope::Deck(deck), StudyMode::Flip);
    q.day = Day::utc(T0 + 364 * 24 * HOUR_MS);
    let asked = walk(&lib, &q, 50);
    assert_eq!(cards_of(&asked), [ids[2], ids[0], ids[1], ids[3]], "due ones by due, then new");
    assert_eq!(asked[0].state, CardState::Due);
    assert_eq!(asked[3].state, CardState::New);
    assert_eq!(lib.study(&q, None, 50).unwrap().total, Some(4));
}

#[test]
fn flip_adds_new_cards_up_to_the_days_limit() {
    let (mut lib, clock, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(45)).unwrap();
    let q = query(Scope::All, StudyMode::Flip);
    let asked = walk(&lib, &q, 7);
    assert_eq!(NEW_PER_DAY, 20);
    assert_eq!(cards_of(&asked), ids[..20]);
    for &id in &ids[..20] {
        lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    }
    clock.set(T0 + 60_000);
    assert!(walk(&lib, &q, 7).is_empty(), "the day's new cards are used up");
    assert_eq!(lib.study(&q, None, 7).unwrap().total, Some(0));
    // A new day: twenty more.
    let next_day = StudyQuery { day: Day::utc(T0 + 24 * HOUR_MS), ..q };
    assert_eq!(cards_of(&walk(&lib, &next_day, 7)), ids[20..40]);
}

#[test]
fn the_days_limit_counts_cards_not_sides() {
    let (mut lib, _, deck) = library_with_deck();
    let ids = lib
        .add_cards(deck, (0..25).map(|i| qa(CardKind::Reversed, &format!("F{i}"), "B")).collect())
        .unwrap();
    let asked = walk(&lib, &query(Scope::All, StudyMode::Flip), 9);
    assert_eq!(asked.len(), 40, "both sides of twenty cards");
    let mut cards = cards_of(&asked);
    cards.dedup();
    assert_eq!(cards, ids[..20]);
}

/// The distinct cards in `prompts`, in the order first asked.
fn distinct_cards(prompts: &[StudyPrompt]) -> Vec<CardId> {
    let mut seen = Vec::new();
    for card in cards_of(prompts) {
        if !seen.contains(&card) {
            seen.push(card);
        }
    }
    seen
}

#[test]
fn a_card_begun_today_keeps_its_new_side_without_a_second_slot() {
    let (mut lib, _, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(25)).unwrap();
    let both = lib.add_cards(deck, vec![qa(CardKind::Reversed, "F", "B")]).unwrap()[0];
    lib.review(front(both), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    // The reversed card used one of the day's twenty: nineteen more, and its new side.
    let asked = walk(&lib, &query(Scope::All, StudyMode::Flip), 9);
    let cards = distinct_cards(&asked);
    assert_eq!(cards.len(), 20, "{cards:?}");
    assert!(cards.contains(&both), "the card begun today still asks its new side");
    assert_eq!(cards.iter().filter(|c| ids.contains(c)).count(), 19);
}

#[test]
fn a_due_card_with_a_new_side_takes_one_slot() {
    let (mut lib, clock, deck) = library_with_deck();
    let both = lib.add_cards(deck, vec![qa(CardKind::Reversed, "F", "B")]).unwrap()[0];
    let ids = lib.add_cards(deck, basic(25)).unwrap();
    lib.review(front(both), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    clock.set(T0 + 90 * 24 * HOUR_MS);
    let q = StudyQuery { day: Day::utc(T0 + 89 * 24 * HOUR_MS), ..query(Scope::All, StudyMode::Flip) };
    let asked = walk(&lib, &q, 9);
    let cards = distinct_cards(&asked);
    // The due card with both its sides, its new side in one of the day's
    // twenty (begun on another day, it isn't begun today); then nineteen more.
    assert_eq!(cards.len(), 20, "{cards:?}");
    assert_eq!(cards[0], both);
    assert_eq!(asked.iter().filter(|p| p.view.prompt.card == both).count(), 2);
    assert_eq!(cards[1..], ids[..19]);
}

/// What the deck list says Review due asks in `deck`: its due cards, its
/// cards begun today with a side still new, and the new cards it begins.
fn ready_in(lib: &Library, day_start: i64, deck: DeckId) -> usize {
    let d = lib.decks(&Day::utc(day_start)).unwrap().into_iter().find(|d| d.id == deck).unwrap();
    (d.due_cards + d.started_cards + d.new_cards) as usize
}

/// What the deck list says Review all asks, deck by deck.
fn ready_all(lib: &Library, day_start: i64) -> Vec<(DeckId, usize)> {
    lib.decks(&Day::utc(day_start))
        .unwrap()
        .into_iter()
        .map(|d| (d.id, (d.due_cards + d.started_cards + d.new_taken) as usize))
        .collect()
}

#[test]
fn the_deck_list_counts_what_review_due_asks() {
    let (mut lib, clock, deck) = library_with_deck();
    let other = lib.create_deck("E", None).unwrap();
    // Oldest first: a due card with a new side in one deck, then more new
    // cards than the day allows in the other, so a slot the due card took
    // wrongly would come out of a different deck.
    let due = lib.add_cards(other, vec![qa(CardKind::Reversed, "Due", "B")]).unwrap()[0];
    // Old, but begun only today, on one side: it sits among the first slots.
    let passed = lib.add_cards(other, vec![qa(CardKind::Reversed, "Passed", "B")]).unwrap()[0];
    lib.add_cards(deck, basic(30)).unwrap();
    lib.add_cards(other, basic(5)).unwrap();
    lib.review(front(due), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    clock.set(T0 + 90 * 24 * HOUR_MS);
    // The UTC day the reviews below are written on: T0 falls late in its UTC day.
    let day = T0 + 90 * 24 * HOUR_MS;
    // Begun today and missed, so due again within the day, with a side still new.
    let begun = lib.add_cards(deck, vec![qa(CardKind::Reversed, "Begun", "B")]).unwrap()[0];
    lib.review(front(begun), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    lib.review(front(passed), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    clock.set(T0 + 90 * 24 * HOUR_MS + HOUR_MS);
    // Begun today with a side still new: missed, so due, in one deck; passed,
    // so begun and not due, in the other. The comparisons below then cover
    // begun cards, not only due and new ones.
    for (d, due_and_begun) in [(deck, (1, 0)), (other, (1, 1))] {
        let listed = lib.decks(&Day::utc(day)).unwrap().into_iter().find(|l| l.id == d).unwrap();
        assert_eq!((listed.due_cards, listed.started_cards), due_and_begun, "deck {d:?}");
    }
    for (scope, d) in [(Scope::Deck(deck), deck), (Scope::Deck(other), other)] {
        let asked = walk(&lib, &StudyQuery { day: Day::utc(day), ..query(scope, StudyMode::Flip) }, 9);
        assert_eq!(ready_in(&lib, day, d), distinct_cards(&asked).len(), "deck {d:?}");
    }
    let asked = walk(&lib, &StudyQuery { day: Day::utc(day), ..query(Scope::All, StudyMode::Flip) }, 9);
    let cards = distinct_cards(&asked);
    let all = ready_all(&lib, day);
    assert_eq!(all.iter().map(|(_, n)| n).sum::<usize>(), cards.len());
    for (d, n) in all {
        let mine = lib.cards_page(d, None, 1_000).unwrap().into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(cards.iter().filter(|c| mine.contains(c)).count(), n, "deck {d:?}");
    }
}

#[test]
fn a_new_card_reviewed_on_another_device_counts_towards_the_limit() {
    let (mut a, _, deck) = library_with_deck();
    let ids = a.add_cards(deck, basic(25)).unwrap();
    let (mut b, _) = device_at(T0);
    send(&a, &mut b);
    b.review(front(ids[24]), Grade::Good, StudyMode::Typed, 1_000).unwrap();
    send(&b, &mut a);
    let asked = walk(&a, &query(Scope::Deck(deck), StudyMode::Flip), 50);
    assert_eq!(cards_of(&asked), ids[..19]);
}

#[test]
fn a_page_after_the_day_turns_follows_the_new_day() {
    let (mut lib, _, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(30)).unwrap();
    for &id in &ids[..15] {
        lib.review(front(id), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    }
    let q = query(Scope::All, StudyMode::Flip);
    let first = lib.study(&q, None, 2).unwrap();
    assert_eq!(first.total, Some(5));
    assert_eq!(cards_of(&first.prompts), ids[15..17]);
    let midnight = StudyQuery { day: Day::utc(T0 + 24 * HOUR_MS), ..q };
    let rest = lib.study(&midnight, first.next.as_deref(), 50).unwrap();
    assert_eq!(cards_of(&rest.prompts), ids[17..30], "a new day's twenty, less the two already asked");
}

#[test]
fn practice_takes_due_then_oldest_then_new() {
    let (mut lib, clock, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(5)).unwrap();
    let (late, early, due, fresh) = (ids[0], ids[1], ids[2], ids[3]);
    lib.review(front(early), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    clock.set(T0 + HOUR_MS);
    lib.review(front(late), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    clock.set(T0 + 2 * HOUR_MS);
    let again = lib.review(front(due), Grade::Again, StudyMode::Flip, 1_000).unwrap().schedule;
    clock.set(again.due_ms.unwrap());
    for mode in [StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match, StudyMode::Cram] {
        let asked = walk(&lib, &query(Scope::Deck(deck), mode), 2);
        assert_eq!(cards_of(&asked), [due, early, late, fresh, ids[4]], "{mode:?}");
    }
}

#[test]
fn typed_and_match_skip_cards_without_a_short_answer() {
    let (mut lib, _, deck) = library_with_deck();
    let ids = lib
        .add_cards(
            deck,
            vec![
                qa(CardKind::Basic, "Capital of France?", "**Paris**"),
                qa(CardKind::Basic, "Long", &"a".repeat(61)),
                qa(CardKind::Basic, "Two lines", "one\ntwo"),
                qa(CardKind::Basic, "Picture", "![a heart](heart.png)"),
                qa(CardKind::Cloze, "The {{c1::Seine}} runs through {{c2::a city that is long enough to go over sixty characters in all}}", ""),
            ],
        )
        .unwrap();
    for mode in [StudyMode::Typed, StudyMode::Match] {
        let page = lib.study(&query(Scope::Deck(deck), mode), None, 50).unwrap();
        assert_eq!(page.total, Some(2), "{mode:?}");
        let asked: Vec<_> = page.prompts.iter().map(|p| (p.view.prompt, p.answer.clone())).collect();
        assert_eq!(
            asked,
            [
                (front(ids[0]), Some("Paris".to_owned())),
                (PromptRef { card: ids[4], key: PromptKey::cloze(1).unwrap() }, Some("Seine".to_owned())),
            ],
            "{mode:?}"
        );
    }
    assert_eq!(walk(&lib, &query(Scope::Deck(deck), StudyMode::Flip), 50).len(), 6);
    assert_eq!(walk(&lib, &query(Scope::Deck(deck), StudyMode::Cram), 50).len(), 6);
}

fn answer(text: &str) -> Answer {
    Answer { text: text.into(), code: false }
}

/// Whether two options would read as the same answer.
fn same(a: &str, b: &str) -> bool {
    typed_matches(&answer(a), b, Accents::Count)
}

#[test]
fn multiple_choice_uses_a_cards_own_options_first() {
    let (mut lib, _, deck) = library_with_deck();
    let id = lib.add_card(deck, qa(CardKind::MultipleChoice, "Capital of France?", "Paris")).unwrap();
    lib.edit_card(id, vec![CardField::Choices(vec!["Lyon".into(), "*Nice*".into(), "Lille".into()])])
        .unwrap();
    lib.add_cards(deck, basic(6)).unwrap();
    let page = lib.study(&query(Scope::Deck(deck), StudyMode::MultipleChoice), None, 50).unwrap();
    let asked = page.prompts.iter().find(|p| p.view.prompt.card == id).unwrap();
    let mut options = asked.options.clone();
    options.sort();
    assert_eq!(options, ["Lille", "Lyon", "Nice", "Paris"]);
}

#[test]
fn a_cards_own_options_are_topped_up_from_the_deck() {
    let (mut lib, _, deck) = library_with_deck();
    let id = lib.add_card(deck, qa(CardKind::MultipleChoice, "Capital of France?", "Paris")).unwrap();
    // One is the right answer again, written differently: not an option.
    lib.edit_card(id, vec![CardField::Choices(vec!["Lyon".into(), "paris.".into()])]).unwrap();
    lib.add_cards(deck, basic(6)).unwrap();
    let page = lib.study(&query(Scope::Deck(deck), StudyMode::MultipleChoice), None, 50).unwrap();
    let options = &page.prompts.iter().find(|p| p.view.prompt.card == id).unwrap().options;
    assert_eq!(options.len(), 4);
    assert!(options.contains(&"Lyon".to_owned()));
    assert_eq!(options.iter().filter(|o| same("Paris", o)).count(), 1);
}

#[test]
fn multiple_choice_takes_other_answers_from_the_deck() {
    let (mut lib, _, deck) = library_with_deck();
    let other = lib.create_deck("Other", None).unwrap();
    lib.add_cards(other, (0..20).map(|i| qa(CardKind::Basic, "Q", &format!("Elsewhere {i}"))).collect())
        .unwrap();
    let backs = ["Paris", "Rome", "Berlin", "Madrid", "paris.", "Rome", "Oslo"];
    lib.add_cards(deck, backs.iter().map(|b| qa(CardKind::Basic, "Capital?", b)).collect()).unwrap();
    let asked = walk(&lib, &query(Scope::Deck(deck), StudyMode::MultipleChoice), 3);
    assert_eq!(asked.len(), backs.len());
    for p in &asked {
        let right = p.answer.as_deref().unwrap();
        assert_eq!(p.options.len(), 4, "{p:?}");
        assert_eq!(p.options.iter().filter(|o| same(right, o)).count(), 1, "{p:?}");
        for (i, a) in p.options.iter().enumerate() {
            assert!(backs.contains(&a.as_str()), "{a:?} is from another deck");
            assert!(!p.options[..i].iter().any(|b| same(a, b)), "{a:?} twice in {p:?}");
        }
    }
}

#[test]
fn multiple_choice_skips_a_prompt_with_too_few_answers() {
    let (mut lib, _, deck) = library_with_deck();
    lib.add_cards(
        deck,
        vec![qa(CardKind::Basic, "1", "a"), qa(CardKind::Basic, "2", "b"), qa(CardKind::Basic, "3", "c")],
    )
    .unwrap();
    // The same answer again adds nothing to choose from.
    lib.add_card(deck, qa(CardKind::Basic, "4", "A.")).unwrap();
    let q = query(Scope::Deck(deck), StudyMode::MultipleChoice);
    let page = lib.study(&q, None, 50).unwrap();
    assert_eq!((page.total, page.prompts.len()), (Some(0), 0));
    lib.add_card(deck, qa(CardKind::Basic, "5", "d")).unwrap();
    assert_eq!(walk(&lib, &q, 50).len(), 5);
}

#[test]
fn option_order_is_the_same_each_time() {
    let (mut lib, _, deck) = library_with_deck();
    lib.add_cards(deck, basic(24)).unwrap();
    let q = query(Scope::Deck(deck), StudyMode::MultipleChoice);
    let once = walk(&lib, &q, 50);
    assert_eq!(once, walk(&lib, &q, 5));
    let places: std::collections::HashSet<usize> = once
        .iter()
        .map(|p| p.options.iter().position(|o| Some(o.as_str()) == p.answer.as_deref()).unwrap())
        .collect();
    assert!(places.len() > 1, "the right answer moves about: {places:?}");
}

#[test]
fn cram_asks_every_card_due_or_not() {
    let (mut lib, _, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(30)).unwrap();
    lib.add_card(deck, qa(CardKind::Basic, "Long", &"a".repeat(200))).unwrap();
    for &id in &ids[..10] {
        lib.review(front(id), Grade::Easy, StudyMode::Flip, 1_000).unwrap();
    }
    assert_eq!(walk(&lib, &query(Scope::All, StudyMode::Cram), 4).len(), 31);
    assert_eq!(
        walk(&lib, &query(Scope::All, StudyMode::Flip), 4).len(),
        10,
        "Flip: not due, and the day's new cards"
    );
}

#[test]
fn a_session_takes_at_most_its_cards() {
    let (mut lib, clock, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(30)).unwrap();
    for &id in &ids[..6] {
        lib.review(front(id), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    }
    clock.set(T0 + HOUR_MS);
    for mode in
        [StudyMode::Flip, StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match, StudyMode::Cram]
    {
        let all = walk(&lib, &query(Scope::Deck(deck), mode), 50);
        let expected = if mode == StudyMode::Flip { 6 + 14 } else { 30 };
        assert_eq!(all.len(), expected, "{mode:?}: None takes all");
        let ten = StudyQuery { cards: Some(10), ..query(Scope::Deck(deck), mode) };
        assert_eq!(lib.study(&ten, None, 3).unwrap().total, Some(10), "{mode:?}");
        assert_eq!(walk(&lib, &ten, 3), all[..10], "{mode:?}");
        assert_eq!(walk(&lib, &ten, 50), all[..10], "{mode:?}");
    }
    let none = StudyQuery { cards: Some(0), ..query(Scope::All, StudyMode::Flip) };
    assert!(matches!(lib.study(&none, None, 10), Err(CoreError::InvalidInput(_))));
}

#[test]
fn a_later_page_counts_what_is_left_after_unread_cards_go() {
    for (mode, cards) in [
        (StudyMode::Flip, None),
        (StudyMode::Cram, None),
        (StudyMode::Typed, Some(25)),
        (StudyMode::Match, Some(25)),
        (StudyMode::MultipleChoice, Some(25)),
    ] {
        let (mut lib, _, deck) = library_with_deck();
        let ids = lib.add_cards(deck, basic(30)).unwrap();
        let q = StudyQuery { cards, ..query(Scope::Deck(deck), mode) };
        let first = lib.study(&q, None, 5).unwrap();
        let total = first.total.unwrap();
        // Deleted elsewhere before their page is read.
        for &id in &ids[10..13] {
            lib.delete(EntityRef::Card(id)).unwrap();
        }
        let mut pages = vec![lib.study(&q, first.next.as_deref(), 5).unwrap()];
        for _ in 0..100 {
            let Some(next) = pages.last().and_then(|p| p.next.clone()) else { break };
            pages.push(lib.study(&q, Some(&next), 5).unwrap());
        }
        // Each later page says how many it and the pages after it ask: what is left now.
        for (i, page) in pages.iter().enumerate() {
            let left: usize = pages[i..].iter().map(|p| p.prompts.len()).sum();
            assert_eq!(page.total, Some(u32::try_from(left).unwrap()), "{mode:?} page {i}");
        }
        if mode == StudyMode::Cram {
            assert_eq!(pages[0].total, Some(total - 5 - 3), "cut by the three gone");
        }
    }
    // A practice session with no limit isn't counted again: that would walk the whole deck each page.
    let (mut lib, _, deck) = library_with_deck();
    lib.add_cards(deck, basic(30)).unwrap();
    let q = query(Scope::Deck(deck), StudyMode::Typed);
    let first = lib.study(&q, None, 5).unwrap();
    assert_eq!(lib.study(&q, first.next.as_deref(), 5).unwrap().total, None);
}

#[test]
fn suspended_and_deleted_cards_are_never_asked() {
    let (mut lib, _, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(6)).unwrap();
    lib.edit_card(ids[1], vec![CardField::Suspended(true)]).unwrap();
    lib.delete(EntityRef::Card(ids[3])).unwrap();
    for mode in
        [StudyMode::Flip, StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match, StudyMode::Cram]
    {
        let asked = cards_of(&walk(&lib, &query(Scope::All, mode), 2));
        assert_eq!(asked, [ids[0], ids[2], ids[4], ids[5]], "{mode:?}");
    }
}

#[test]
fn a_card_answered_mid_session_is_not_asked_again() {
    let (mut lib, clock, deck) = library_with_deck();
    let ids = lib.add_cards(deck, basic(8)).unwrap();
    for mode in [StudyMode::Flip, StudyMode::Typed, StudyMode::Cram] {
        let q = query(Scope::Deck(deck), mode);
        let mut asked = Vec::new();
        let mut after = None;
        for _ in 0..20 {
            let page = lib.study(&q, after.as_deref(), 2).unwrap();
            for p in &page.prompts {
                // Answering takes a moment after the page is read.
                clock.advance(10 * 60_000);
                lib.review(p.view.prompt, Grade::Again, mode, 1_000).unwrap();
            }
            asked.extend(cards_of(&page.prompts));
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        assert_eq!(asked, ids, "{mode:?}");
    }
}

#[test]
fn a_bad_cursor_or_page_size_is_refused() {
    let (mut lib, _, deck) = library_with_deck();
    lib.add_cards(deck, basic(3)).unwrap();
    let q = query(Scope::All, StudyMode::Flip);
    let next = lib.study(&q, None, 1).unwrap().next.unwrap();
    for bad in ["", "zz", "00", &next[..next.len() - 2], &format!("{next}00"), &next.to_uppercase()] {
        assert!(matches!(lib.study(&q, Some(bad), 1), Err(CoreError::BadCursor)), "{bad:?}");
    }
    assert!(matches!(lib.study(&q, None, 0), Err(CoreError::InvalidInput(_))));
    assert!(matches!(lib.study(&q, None, 501), Err(CoreError::InvalidInput(_))));
}

#[test]
fn next_due_is_the_earliest_after_now() {
    let (mut lib, clock, deck) = library_with_deck();
    let other = lib.create_deck("Other", None).unwrap();
    let ids = lib.add_cards(deck, basic(3)).unwrap();
    let elsewhere = lib.add_card(other, qa(CardKind::Basic, "Q", "A")).unwrap();
    assert_eq!(lib.next_due(Scope::All).unwrap(), None, "new cards have no due time");
    let soon =
        lib.review(front(elsewhere), Grade::Again, StudyMode::Flip, 1_000).unwrap().schedule.due_ms.unwrap();
    let later =
        lib.review(front(ids[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap().schedule.due_ms.unwrap();
    let again =
        lib.review(front(ids[1]), Grade::Again, StudyMode::Flip, 1_000).unwrap().schedule.due_ms.unwrap();
    assert!(soon < later);
    assert_eq!(lib.next_due(Scope::All).unwrap(), Some(soon.min(again)));
    assert_eq!(lib.next_due(Scope::Deck(deck)).unwrap(), Some(again));
    // Once due, it is asked now, not next.
    clock.set(again);
    assert_eq!(lib.next_due(Scope::Deck(deck)).unwrap(), Some(later));
}

/// A deck of cards in every state, some with long answers.
fn mixed_library(n: usize) -> (Library, DeckId) {
    let (mut lib, clock, deck) = library_with_deck();
    let cards = (0..n)
        .map(|i| match i % 5 {
            0 => qa(CardKind::Reversed, &format!("F{i}"), &format!("B{i}")),
            1 => qa(CardKind::Cloze, &format!("{{{{c1::x{i}}}}} {{{{c2::y{i}}}}}"), ""),
            2 => qa(CardKind::Basic, "Long", &"z".repeat(70 + i)),
            _ => qa(CardKind::Basic, &format!("Q{i}"), &format!("A{i}")),
        })
        .collect();
    let ids = lib.add_cards(deck, cards).unwrap();
    for (i, &id) in ids.iter().enumerate().filter(|(i, _)| i % 3 == 0) {
        let grade = if i % 2 == 0 { Grade::Again } else { Grade::Good };
        let key = if i % 5 == 1 { PromptKey::cloze(1).unwrap() } else { PromptKey::Front };
        lib.review(PromptRef { card: id, key }, grade, StudyMode::Flip, 1_000).unwrap();
        clock.advance(60_000);
    }
    clock.advance(HOUR_MS);
    (lib, deck)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn pages_walk_without_repeats(
        n in 0_usize..40,
        size in 1_u32..12,
        cards in prop::option::of(1_u32..30),
        mode in prop_oneof![
            Just(StudyMode::Flip), Just(StudyMode::Typed), Just(StudyMode::MultipleChoice),
            Just(StudyMode::Match), Just(StudyMode::Cram),
        ],
    ) {
        let (lib, deck) = mixed_library(n);
        let q = StudyQuery { cards, ..query(Scope::Deck(deck), mode) };
        let whole = lib.study(&q, None, 500).unwrap();
        prop_assert_eq!(whole.next, None);
        prop_assert_eq!(whole.total, Some(u32::try_from(whole.prompts.len()).unwrap()));
        let paged = walk(&lib, &q, size);
        prop_assert_eq!(&paged, &whole.prompts);
        let mut seen = std::collections::HashSet::new();
        for p in &paged {
            prop_assert!(seen.insert(p.view.prompt), "{:?} twice", p.view.prompt);
        }
    }
}
