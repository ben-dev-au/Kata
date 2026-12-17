// SPDX-License-Identifier: AGPL-3.0-or-later
//! Drafts (cards an assistant wrote, waiting to be kept) and suggested
//! changes (an assistant's edit to a card, waiting beside it), and the
//! numeric ids AnkiConnect tools store.

mod common;

use common::{HOUR_MS, T0, card, device_at, exchange};
use kata_core::CoreError;
use kata_core::day::Day;
use kata_core::event::{CardField, DraftNote, EntityRef, Suggestion};
use kata_core::ids::{ApiTable, CardId, DeckId, api_id};
use kata_core::model::{CardKind, NewCard, StudyMode};
use kata_core::store::{Ask, BrowseQuery, DeckSummary, KeepCounts, Library, Scope, StudyQuery, waiting_mark};
use proptest::prelude::*;
use uuid::Uuid;

fn note() -> DraftNote {
    DraftNote {
        by: "Claude Desktop".into(),
        source: Some("Week 3 notes".into()),
        passage: Some("Cells divide.".into()),
    }
}

fn cards(fronts: &[&str]) -> Vec<(NewCard, Vec<String>)> {
    fronts.iter().map(|f| (card(CardKind::Basic, f), vec![])).collect()
}

fn summary(lib: &Library, deck: DeckId) -> DeckSummary {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap()
}

fn study_fronts(lib: &Library, mode: StudyMode) -> Vec<String> {
    let query = StudyQuery { scope: Scope::All, mode, day: Day::utc(T0), cards: None, ask: Ask::AllDue };
    lib.study(&query, None, 100).unwrap().prompts.into_iter().map(|p| p.view.front).collect()
}

fn browse(lib: &Library, drafts: bool) -> Vec<CardId> {
    let query = BrowseQuery { drafts, ..BrowseQuery::default() };
    lib.browse(&query, None, 100).unwrap().rows.into_iter().map(|r| r.id).collect()
}

/// A deck with one ordinary card and three drafts.
fn with_drafts() -> (Library, DeckId, CardId, Vec<CardId>) {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Biology", None).unwrap();
    let kept = lib.add_card(deck, card(CardKind::Basic, "Kept")).unwrap();
    let drafts = lib.add_cards_as(deck, cards(&["D1", "D2", "D3"]), Some(&note())).unwrap();
    (lib, deck, kept, drafts)
}

#[test]
fn a_draft_is_never_studied() {
    let (lib, deck, kept, drafts) = with_drafts();
    // Multiple choice needs four answers to offer options; it reads the same
    // studyable prompts.
    for mode in [StudyMode::Flip, StudyMode::Typed, StudyMode::Cram] {
        assert_eq!(study_fronts(&lib, mode), ["Kept"], "{mode:?}");
    }
    assert_eq!(lib.study_card(drafts[0], StudyMode::Flip).unwrap(), []);
    assert_eq!(lib.next_prompt(Scope::Deck(deck)).unwrap().unwrap().prompt.card, kept);
}

#[test]
fn a_draft_is_left_out_of_every_count() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Biology", None).unwrap();
    lib.add_card(deck, card(CardKind::Basic, "Kept")).unwrap();
    let before = summary(&lib, deck);
    lib.add_cards_as(deck, cards(&["D1", "D2", "D3"]), Some(&note())).unwrap();
    let after = summary(&lib, deck);
    assert_eq!(
        (
            after.due,
            after.new,
            after.new_cards,
            after.total,
            after.mastered,
            after.learning,
            after.unreviewed
        ),
        (
            before.due,
            before.new,
            before.new_cards,
            before.total,
            before.mastered,
            before.learning,
            before.unreviewed
        )
    );
    assert_eq!(after.total, 1);
}

#[test]
fn browse_leaves_drafts_out_unless_asked() {
    let (lib, _, kept, drafts) = with_drafts();
    assert_eq!(browse(&lib, false), [kept]);
    let mut asked = browse(&lib, true);
    asked.sort();
    let mut want = drafts.clone();
    want.sort();
    assert_eq!(asked, want);
    let row = lib.browse(&BrowseQuery { drafts: true, ..BrowseQuery::default() }, None, 1).unwrap().rows;
    assert_eq!(row[0].draft, Some(note()));
    assert_eq!(lib.card(drafts[0]).unwrap().unwrap().draft, Some(note()));
    assert_eq!(lib.drafts().unwrap().drafts, 3);
}

#[test]
fn keeping_a_draft_makes_it_an_ordinary_card() {
    let (mut lib, deck, _, drafts) = with_drafts();
    let counts = lib.keep_drafts(&drafts[..1]).unwrap();
    assert_eq!(counts, KeepCounts { drafts: 1, ..KeepCounts::default() });
    assert_eq!(lib.card(drafts[0]).unwrap().unwrap().draft, None);
    assert_eq!(summary(&lib, deck).total, 2);
    assert_eq!(study_fronts(&lib, StudyMode::Flip), ["Kept", "D1"]);
    assert_eq!(lib.drafts().unwrap().drafts, 2);
}

#[test]
fn discarding_drafts_is_one_delete_that_restores_together() {
    let (mut lib, _, _, drafts) = with_drafts();
    let counts = lib.discard_drafts(&drafts).unwrap();
    assert_eq!(counts.drafts, 3);
    assert_eq!(browse(&lib, true), []);
    let deleted = lib.recently_deleted(T0 + HOUR_MS).unwrap();
    assert_eq!(deleted.len(), 1, "one entry in Recently deleted");
    assert_eq!(deleted[0].cards, 3);
    lib.restore_deleted(deleted[0].what).unwrap();
    assert_eq!(browse(&lib, true).len(), 3, "back as drafts");
}

#[test]
fn keeping_500_drafts_is_one_commit() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Many", None).unwrap();
    let fronts: Vec<String> = (0..500).map(|i| format!("Card {i}")).collect();
    let list: Vec<&str> = fronts.iter().map(String::as_str).collect();
    let drafts = lib.add_cards_as(deck, cards(&list), Some(&note())).unwrap();
    let before = lib.version_vector().unwrap();
    let started = std::time::Instant::now();
    assert_eq!(lib.keep_drafts(&drafts).unwrap().drafts, 500);
    assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
    let written = lib.events_since(&before).unwrap();
    assert!(!written.is_empty(), "the keep was written");
    assert_eq!(summary(&lib, deck).total, 500);
}

#[test]
fn a_draft_edited_before_keeping_stays_a_draft() {
    let (mut lib, _, _, drafts) = with_drafts();
    lib.edit_card(drafts[0], vec![CardField::Front("D1, reworded".into())]).unwrap();
    let detail = lib.card(drafts[0]).unwrap().unwrap();
    assert_eq!((detail.front.as_str(), detail.draft), ("D1, reworded", Some(note())));
    assert_eq!(study_fronts(&lib, StudyMode::Flip), ["Kept"]);
}

fn suggestion(front: &str) -> Suggestion {
    Suggestion {
        front: Some(front.into()),
        back: None,
        extra: None,
        tags: Some(vec!["new".into()]),
        note: note(),
    }
}

/// A suggestion says whether it changed a draft at once, from the same
/// write that decided it, so a Keep just before can't make it wrong.
#[test]
fn a_suggestion_says_whether_it_changed_a_draft() {
    let (mut lib, _, kept, drafts) = with_drafts();
    assert!(lib.suggest(drafts[0], suggestion("D1, changed")).unwrap(), "a draft takes it at once");
    assert!(!lib.suggest(kept, suggestion("A")).unwrap(), "a kept card has it wait");
    lib.keep_drafts(&drafts[1..2]).unwrap();
    assert!(!lib.suggest(drafts[1], suggestion("B")).unwrap(), "kept just before: it waits");
}

/// A draft holding a suggestion (as an earlier build left them) takes it
/// in when changed again: what Drafts shows is what Keep keeps, and the
/// waiting fields the new change doesn't name stand.
#[test]
fn a_draft_changed_again_takes_in_a_suggestion_it_held() {
    let (mut lib, _, _, drafts) = with_drafts();
    let waiting = Suggestion { back: Some("Old back".into()), ..suggestion("Old front") };
    lib.edit_card(drafts[0], vec![CardField::Suggestion(Some(waiting))]).unwrap();
    lib.suggest(drafts[0], Suggestion { tags: None, ..suggestion("New front") }).unwrap();
    let detail = lib.card(drafts[0]).unwrap().unwrap();
    assert_eq!(detail.suggestion, None, "taken in");
    assert_eq!((detail.front.as_str(), detail.back.as_str()), ("New front", "Old back"));
    assert_eq!(detail.tags, ["new"], "the waiting tags stand");
    lib.keep_drafts(&drafts[..1]).unwrap();
    let kept = lib.card(drafts[0]).unwrap().unwrap();
    assert_eq!((kept.front.as_str(), kept.back.as_str()), ("New front", "Old back"));
}

/// Keep and Discard act only on what the person saw: a card whose waiting
/// content changed since it showed is left waiting, to be looked at again.
#[test]
fn keep_and_discard_leave_a_card_that_changed_since_it_showed() {
    let (mut lib, _, kept, drafts) = with_drafts();
    lib.suggest(kept, suggestion("A")).unwrap();
    let shown = |lib: &Library, id| lib.waiting_version(id).unwrap().unwrap();
    let seen: std::collections::HashMap<CardId, String> =
        [kept, drafts[0], drafts[1]].into_iter().map(|id| (id, shown(&lib, id))).collect();
    assert_eq!(
        lib.waiting_version(drafts[0]).unwrap(),
        Some(seen[&drafts[0]].clone()),
        "the same while unchanged"
    );
    lib.suggest(kept, suggestion("B")).unwrap();
    lib.suggest(drafts[0], Suggestion { tags: None, ..suggestion("D1, changed") }).unwrap();

    let counts = lib.keep_drafts_seen(&[kept, drafts[0], drafts[1]], &seen).unwrap();
    assert_eq!(counts, KeepCounts { drafts: 1, changed: 2, ..KeepCounts::default() });
    let card = lib.card(kept).unwrap().unwrap();
    assert_eq!((card.front.as_str(), card.suggestion.map(|s| s.front)), ("Kept", Some(Some("B".into()))));
    assert!(lib.card(drafts[0]).unwrap().unwrap().draft.is_some(), "still waiting");

    let counts = lib.discard_drafts_seen(&[kept, drafts[0]], &seen).unwrap();
    assert_eq!(counts, KeepCounts { changed: 2, ..KeepCounts::default() });
    assert!(lib.card(drafts[0]).unwrap().is_some(), "not discarded");

    // Without what was seen (an assistant's own Keep): as before.
    assert_eq!(lib.keep_drafts(&[kept]).unwrap(), KeepCounts { suggestions: 1, ..KeepCounts::default() });
    assert_eq!(lib.card(kept).unwrap().unwrap().front, "B");
}

/// Drafts marks the card it read, so its Keep can't take a change made
/// after the read that never showed; while unchanged, the library's own
/// mark of the card is the same.
#[test]
fn a_mark_of_the_card_shown_refuses_a_change_made_after_the_read() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("A")).unwrap();
    let read = lib.card(kept).unwrap().unwrap();
    let mark = waiting_mark(&read).unwrap();
    assert_eq!(lib.waiting_version(kept).unwrap(), Some(mark.clone()), "the same while unchanged");
    lib.suggest(kept, suggestion("B")).unwrap();
    let seen = [(kept, mark)].into_iter().collect();
    let counts = lib.keep_drafts_seen(&[kept], &seen).unwrap();
    assert_eq!(counts, KeepCounts { changed: 1, ..KeepCounts::default() });
}

/// A card kept or discarded in another window meanwhile no longer waits:
/// passed over, not called changed.
#[test]
fn keep_and_discard_pass_over_a_card_that_no_longer_waits() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("A")).unwrap();
    let seen = [(kept, lib.waiting_version(kept).unwrap().unwrap())].into_iter().collect();
    let first = lib.keep_drafts_seen(&[kept], &seen).unwrap();
    assert_eq!(first, KeepCounts { suggestions: 1, ..KeepCounts::default() });
    assert_eq!(lib.keep_drafts_seen(&[kept], &seen).unwrap(), KeepCounts::default());
    assert_eq!(lib.discard_drafts_seen(&[kept], &seen).unwrap(), KeepCounts::default());
}

#[test]
fn a_suggestion_leaves_the_card_studied_as_it_was() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("Kept, better")).unwrap();
    assert_eq!(study_fronts(&lib, StudyMode::Flip), ["Kept"]);
    let detail = lib.card(kept).unwrap().unwrap();
    assert_eq!(detail.front, "Kept");
    assert_eq!(detail.suggestion, Some(suggestion("Kept, better")));
    assert!(browse(&lib, true).contains(&kept), "listed with the drafts");
    assert!(browse(&lib, false).contains(&kept), "and still an ordinary card");
    assert_eq!(lib.drafts().unwrap().suggestions, 1);
}

#[test]
fn keeping_a_suggestion_applies_only_the_fields_it_names() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("Kept, better")).unwrap();
    assert_eq!(lib.keep_drafts(&[kept]).unwrap(), KeepCounts { suggestions: 1, ..KeepCounts::default() });
    let detail = lib.card(kept).unwrap().unwrap();
    assert_eq!((detail.front.as_str(), detail.back.as_str()), ("Kept, better", "A"));
    assert_eq!(detail.tags, ["new"]);
    assert_eq!(detail.suggestion, None);
    lib.suggest(kept, suggestion("Again")).unwrap();
    assert_eq!(lib.discard_drafts(&[kept]).unwrap().suggestions, 1);
    let detail = lib.card(kept).unwrap().unwrap();
    assert_eq!((detail.front.as_str(), detail.suggestion), ("Kept, better", None));
    assert!(
        lib.recently_deleted(T0 + HOUR_MS).unwrap().is_empty(),
        "discarding a suggestion deletes nothing"
    );
}

#[test]
fn a_suggestion_for_a_card_deleted_meanwhile_is_counted_gone() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("Kept, better")).unwrap();
    lib.delete(EntityRef::Card(kept)).unwrap();
    assert_eq!(lib.keep_drafts(&[kept]).unwrap(), KeepCounts { gone: 1, ..KeepCounts::default() });
    assert!(matches!(lib.suggest(kept, suggestion("x")), Err(CoreError::NotFound(_))));
}

#[test]
fn a_long_passage_is_refused() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let long = DraftNote { passage: Some("x".repeat(4_001)), ..note() };
    assert!(matches!(lib.add_cards_as(deck, cards(&["Q"]), Some(&long)), Err(CoreError::InvalidInput(_))));
    let by = DraftNote { by: "x".repeat(121), ..note() };
    assert!(matches!(lib.add_cards_as(deck, cards(&["Q"]), Some(&by)), Err(CoreError::InvalidInput(_))));
    let source = DraftNote { source: Some("x".repeat(301)), ..note() };
    assert!(matches!(lib.add_cards_as(deck, cards(&["Q"]), Some(&source)), Err(CoreError::InvalidInput(_))));
    let fits = DraftNote { passage: Some("é".repeat(4_000)), ..note() };
    assert!(lib.add_cards_as(deck, cards(&["Q"]), Some(&fits)).is_ok(), "counted in characters");
}

#[test]
fn api_ids_are_the_same_on_every_device_and_never_zero() {
    let ids: Vec<i64> = (0..10u128).map(|n| api_id(&Uuid::from_u128(n * 0x0123_4567_89ab_cdef))).collect();
    assert_eq!(
        ids,
        (0..10u128).map(|n| api_id(&Uuid::from_u128(n * 0x0123_4567_89ab_cdef))).collect::<Vec<_>>()
    );
    let id = Uuid::from_u128(0x0123_4567_89ab_cdef);
    let hash = <sha2::Sha256 as sha2::Digest>::digest(id.as_bytes());
    let first = u64::from_be_bytes(hash[..8].try_into().unwrap());
    assert_eq!(
        api_id(&id),
        i64::try_from(first >> 11).unwrap() + 1,
        "SHA-256's first 8 bytes, kept to 53 bits"
    );
    for id in &ids {
        assert!(*id >= 1 && *id <= 1 << 53, "{id}");
    }
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    exchange(&mut a, &mut b);
    let number = api_id(&id.as_uuid());
    assert_eq!(b.by_api_id(ApiTable::Cards, number).unwrap(), [id.as_uuid()]);
    assert_eq!(a.by_api_id(ApiTable::Decks, api_id(&deck.as_uuid())).unwrap(), [deck.as_uuid()]);
    assert_eq!(a.by_api_id(ApiTable::Cards, 7).unwrap(), Vec::<Uuid>::new());
}

#[test]
fn v10_libraries_gain_api_ids() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let (deck, id) = {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let deck = lib.create_deck("D", None).unwrap();
        (deck, lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap())
    };
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(&format!(
        "{} {} {} {} PRAGMA user_version = 10;",
        common::UNDO_V14,
        common::UNDO_V13,
        common::UNDO_V12,
        common::UNDO_V11
    ))
    .unwrap();
    drop(conn);
    let lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    assert_eq!(lib.by_api_id(ApiTable::Cards, api_id(&id.as_uuid())).unwrap(), [id.as_uuid()]);
    assert_eq!(lib.by_api_id(ApiTable::Decks, api_id(&deck.as_uuid())).unwrap(), [deck.as_uuid()]);
    assert_eq!(lib.card(id).unwrap().unwrap().draft, None);
}

#[derive(Clone, Debug)]
enum Step {
    Suggest(usize, u8, bool),
    Keep(usize, bool),
    Discard(usize, bool),
    Edit(usize, u8, bool),
    Exchange,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0..4usize, any::<u8>(), any::<bool>()).prop_map(|(c, n, d)| Step::Suggest(c, n, d)),
        (0..4usize, any::<bool>()).prop_map(|(c, d)| Step::Keep(c, d)),
        (0..4usize, any::<bool>()).prop_map(|(c, d)| Step::Discard(c, d)),
        (0..4usize, any::<u8>(), any::<bool>()).prop_map(|(c, n, d)| Step::Edit(c, n, d)),
        Just(Step::Exchange),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn drafts_and_suggestions_converge(steps in prop::collection::vec(step(), 1..24)) {
        let (mut a, clock_a) = device_at(T0);
        let (mut b, clock_b) = device_at(T0);
        let deck = a.create_deck("D", None).unwrap();
        let mut ids = a.add_cards_as(deck, cards(&["D1", "D2"]), Some(&note())).unwrap();
        ids.extend(a.add_cards(deck, vec![card(CardKind::Basic, "K1"), card(CardKind::Basic, "K2")]).unwrap());
        exchange(&mut a, &mut b);
        for (n, step) in steps.into_iter().enumerate() {
            let at = T0 + 1_000 * (i64::try_from(n).unwrap() + 1);
            clock_a.set(at);
            clock_b.set(at);
            match step {
                Step::Suggest(c, v, on_b) => {
                    let lib = if on_b { &mut b } else { &mut a };
                    let _ = lib.suggest(ids[c], suggestion(&format!("S{v}")));
                }
                Step::Keep(c, on_b) => {
                    let lib = if on_b { &mut b } else { &mut a };
                    lib.keep_drafts(&ids[c..=c]).unwrap();
                }
                Step::Discard(c, on_b) => {
                    let lib = if on_b { &mut b } else { &mut a };
                    lib.discard_drafts(&ids[c..=c]).unwrap();
                }
                Step::Edit(c, v, on_b) => {
                    let lib = if on_b { &mut b } else { &mut a };
                    let _ = lib.edit_card(ids[c], vec![CardField::Front(format!("E{v}"))]);
                }
                Step::Exchange => exchange(&mut a, &mut b),
            }
        }
        exchange(&mut a, &mut b);
        prop_assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
    }
}

#[test]
#[ignore = "times Recently deleted after a large discard; run in release at the phase gate"]
fn recently_deleted_lists_2000_discarded_drafts_quickly() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Biology", None).unwrap();
    let fronts: Vec<String> = (0..2_000).map(|i| format!("Draft {i}")).collect();
    let fronts: Vec<&str> = fronts.iter().map(String::as_str).collect();
    let drafts = lib.add_cards_as(deck, cards(&fronts), Some(&note())).unwrap();
    lib.discard_drafts(&drafts).unwrap();
    let started = std::time::Instant::now();
    let deleted = lib.recently_deleted(T0 + HOUR_MS).unwrap();
    let took = started.elapsed();
    println!("Recently deleted, 2,000 drafts discarded together: {took:?}");
    assert_eq!((deleted.len(), deleted[0].cards), (1, 2_000));
    assert!(took.as_millis() < 200, "{took:?}");
}

#[test]
fn a_change_to_a_draft_changes_the_draft_itself() {
    let (mut lib, _, _, drafts) = with_drafts();
    lib.suggest(drafts[0], suggestion("D1, spelt right")).unwrap();
    let card = lib.card(drafts[0]).unwrap().unwrap();
    assert_eq!(card.front, "D1, spelt right", "what the person reviews is what Keep keeps");
    assert_eq!(card.tags, ["new"]);
    assert_eq!(card.draft, Some(note()), "still waiting to be kept");
    assert_eq!(card.suggestion, None);
}

#[test]
fn suggestions_merged_from_two_assistants_name_both_and_stay_within_size() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("Kept, better")).unwrap();
    let other = |back: String| Suggestion {
        front: None,
        back: Some(back),
        extra: None,
        tags: None,
        note: DraftNote { by: "Another Assistant".into(), source: None, passage: None },
    };
    lib.suggest(kept, other("A clearer back".into())).unwrap();
    let waiting = lib.card(kept).unwrap().unwrap().suggestion.unwrap();
    assert_eq!(waiting.note.by, "Claude Desktop and Another Assistant");
    // Each fits alone; together they would pass the size of one field.
    let half = "x".repeat(150 * 1024);
    lib.suggest(kept, suggestion(&half)).unwrap();
    let refused = lib.suggest(kept, other(half.clone())).unwrap_err();
    let CoreError::InvalidInput(message) = refused else { panic!("{refused:?}") };
    assert!(message.contains("already waiting"), "{message}");
    // Nothing changed: the waiting one is as it was.
    let waiting = lib.card(kept).unwrap().unwrap().suggestion.unwrap();
    assert_eq!(waiting.back.as_deref(), Some("A clearer back"));
}

#[test]
fn a_second_suggestion_keeps_what_the_first_changed() {
    let (mut lib, _, kept, _) = with_drafts();
    lib.suggest(kept, suggestion("Kept, better")).unwrap();
    let later = Suggestion {
        front: None,
        back: Some("A clearer back".into()),
        extra: None,
        tags: None,
        note: note(),
    };
    lib.suggest(kept, later).unwrap();
    let waiting = lib.card(kept).unwrap().unwrap().suggestion.unwrap();
    assert_eq!(waiting.front.as_deref(), Some("Kept, better"));
    assert_eq!(waiting.back.as_deref(), Some("A clearer back"));
    assert_eq!(waiting.tags, Some(vec!["new".to_owned()]));
    // A field named again takes the later text.
    lib.suggest(kept, suggestion("Kept, best")).unwrap();
    let waiting = lib.card(kept).unwrap().unwrap().suggestion.unwrap();
    assert_eq!(waiting.front.as_deref(), Some("Kept, best"));
    assert_eq!(waiting.back.as_deref(), Some("A clearer back"));
}

#[test]
fn the_same_draft_twice_is_kept_or_discarded_once() {
    let (mut lib, _, _, drafts) = with_drafts();
    let kept = lib.keep_drafts(&[drafts[0], drafts[0]]).unwrap();
    assert_eq!(kept, KeepCounts { drafts: 1, ..KeepCounts::default() });
    let gone = lib.discard_drafts(&[drafts[1], drafts[1]]).unwrap();
    assert_eq!(gone, KeepCounts { drafts: 1, ..KeepCounts::default() });
}
