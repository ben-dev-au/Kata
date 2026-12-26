// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading a card to edit it, and saving it without losing a change made
//! elsewhere meanwhile.

mod common;

use common::{
    HOUR_MS, T0, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13, UNDO_V14,
    device_at, exchange,
};
use kata_core::CoreError;
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, EntityRef, MAX_FIELD_BYTES};
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{Ask, EditOutcome, EditStamp, Library};
use kata_core::version_vector::VersionVector;

fn add(lib: &mut Library) -> kata_core::ids::CardId {
    let deck = lib.create_deck("Rust", None).unwrap();
    lib.add_card(
        deck,
        NewCard {
            kind: CardKind::Basic,
            front: "What does `?` do?".into(),
            back: "Returns early on an error".into(),
            extra: "See the book".into(),
            tags: vec!["errors".into()],
        },
    )
    .unwrap()
}

#[test]
fn a_card_added_reads_back_for_editing() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let card = lib.card_for_edit(id).unwrap().unwrap();
    assert_eq!(card.id, id);
    assert_eq!(card.kind, CardKind::Basic);
    assert_eq!(card.front, "What does `?` do?");
    assert_eq!(card.back, "Returns early on an error");
    assert_eq!(card.extra, "See the book");
    assert_eq!(card.choices, Vec::<String>::new());
    assert_eq!(lib.card(id).unwrap().unwrap().deck, card.deck);
    // Saved from that read: kept, with a newer stamp to save from next.
    let outcome =
        lib.edit_card_if(id, &card.seen, vec![CardField::Back("Propagates the error".into())]).unwrap();
    let EditOutcome::Saved { seen } = outcome else { panic!("{outcome:?}") };
    assert_ne!(seen, card.seen);
    let again = lib.card_for_edit(id).unwrap().unwrap();
    assert_eq!(again.back, "Propagates the error");
    assert_eq!(again.seen, seen);
    // Saving again from the new stamp, as the editor does as you type.
    let outcome = lib.edit_card_if(id, &seen, vec![CardField::Back("Propagates it".into())]).unwrap();
    assert!(matches!(outcome, EditOutcome::Saved { .. }), "{outcome:?}");
    // Nothing changed: saved, with the stamp as it was.
    let stamp = lib.card_for_edit(id).unwrap().unwrap().seen;
    let outcome = lib.edit_card_if(id, &stamp, vec![CardField::Back("Propagates it".into())]).unwrap();
    assert_eq!(outcome, EditOutcome::Saved { seen: stamp });
}

#[test]
fn an_edit_from_an_older_read_is_not_saved() {
    let (mut lib, clock) = device_at(T0);
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    clock.advance(1_000);
    // Another window changes the front meanwhile; this one changes it too.
    lib.edit_card(id, vec![CardField::Front("What does the `?` operator do?".into())]).unwrap();
    let outcome = lib
        .edit_card_if(id, &mine.seen, vec![CardField::Front("Mine".into()), CardField::Back("Mine".into())])
        .unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("{outcome:?}") };
    assert_eq!(newer.front, "What does the `?` operator do?");
    assert_eq!(newer.back, "Returns early on an error", "nothing of mine was written");
    assert_eq!(lib.card_for_edit(id).unwrap().unwrap(), newer);
    // Keeping mine: saved from the newer read.
    let outcome = lib.edit_card_if(id, &newer.seen, vec![CardField::Front("Mine".into())]).unwrap();
    assert!(matches!(outcome, EditOutcome::Saved { .. }), "{outcome:?}");
    // Suspending isn't editing the card's text: it doesn't count.
    let now = lib.card_for_edit(id).unwrap().unwrap();
    lib.edit_card(id, vec![CardField::Suspended(true)]).unwrap();
    let outcome = lib.edit_card_if(id, &now.seen, vec![CardField::Extra("More".into())]).unwrap();
    assert!(matches!(outcome, EditOutcome::Saved { .. }), "{outcome:?}");
}

#[test]
fn an_edit_of_one_field_is_saved_over_a_change_to_another_and_still_meets_that_change() {
    let (mut lib, clock) = device_at(T0);
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    clock.advance(1_000);
    // Another window changes the front meanwhile; this one changes the back.
    lib.edit_card(id, vec![CardField::Front("Theirs".into())]).unwrap();
    let outcome = lib.edit_card_if(id, &mine.seen, vec![CardField::Back("Mine".into())]).unwrap();
    let EditOutcome::Saved { seen } = outcome else { panic!("{outcome:?}") };
    let now = lib.card_for_edit(id).unwrap().unwrap();
    assert_eq!((now.front.as_str(), now.back.as_str()), ("Theirs", "Mine"), "both kept");
    // This window never saw their front: changing it from here meets it.
    let outcome = lib.edit_card_if(id, &seen, vec![CardField::Front("Mine too".into())]).unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("saved over it: {outcome:?}") };
    assert_eq!(newer.front, "Theirs");
    // Its own field goes on from the stamp its save gave.
    let outcome = lib.edit_card_if(id, &seen, vec![CardField::Back("Mine again".into())]).unwrap();
    assert!(matches!(outcome, EditOutcome::Saved { .. }), "{outcome:?}");
}

#[test]
fn a_nice_mark_set_elsewhere_is_not_overwritten() {
    let (mut lib, clock) = device_at(T0);
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    clock.advance(1_000);
    // Another window marks it nice to learn meanwhile; this one, which
    // never saw that, saves it unmarked.
    lib.edit_card(id, vec![CardField::Nice(true)]).unwrap();
    let outcome = lib.edit_card_if(id, &mine.seen, vec![CardField::Nice(false)]).unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("{outcome:?}") };
    assert!(newer.nice);
    assert!(lib.card_for_edit(id).unwrap().unwrap().nice, "nothing of mine was written");
}

#[test]
fn a_change_from_another_device_counts_too() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0 + HOUR_MS);
    let id = add(&mut a);
    exchange(&mut a, &mut b);
    let mine = a.card_for_edit(id).unwrap().unwrap();
    b.edit_card(id, vec![CardField::Kind(CardKind::Reversed)]).unwrap();
    exchange(&mut a, &mut b);
    let outcome = a.edit_card_if(id, &mine.seen, vec![CardField::Front("Mine".into())]).unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("{outcome:?}") };
    assert_eq!(newer.kind, CardKind::Reversed);
}

#[test]
fn a_synced_change_to_another_field_lets_an_edit_through_and_one_to_its_own_field_does_not() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0 + HOUR_MS);
    let id = add(&mut a);
    exchange(&mut a, &mut b);
    let mine = a.card_for_edit(id).unwrap().unwrap();
    b.edit_card(id, vec![CardField::Back("The other device's".into())]).unwrap();
    exchange(&mut a, &mut b);
    let outcome = a.edit_card_if(id, &mine.seen, vec![CardField::Front("Mine".into())]).unwrap();
    let EditOutcome::Saved { seen } = outcome else { panic!("refused: {outcome:?}") };
    let now = a.card_for_edit(id).unwrap().unwrap();
    assert_eq!((now.front.as_str(), now.back.as_str()), ("Mine", "The other device's"));
    exchange(&mut a, &mut b);
    b.edit_card(id, vec![CardField::Front("The other device's too".into())]).unwrap();
    exchange(&mut a, &mut b);
    let outcome = a.edit_card_if(id, &seen, vec![CardField::Front("Mine again".into())]).unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("saved over it: {outcome:?}") };
    assert_eq!(newer.front, "The other device's too");
}

#[test]
fn a_change_of_kind_meets_an_edit_of_the_text_and_the_text_a_change_of_kind() {
    let (mut lib, clock) = device_at(T0);
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    clock.advance(1_000);
    // The front changes elsewhere: a change of kind from the older read
    // would read it differently, so it is refused.
    lib.edit_card(id, vec![CardField::Front("Theirs".into())]).unwrap();
    let outcome = lib.edit_card_if(id, &mine.seen, vec![CardField::Kind(CardKind::Reversed)]).unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("saved over it: {outcome:?}") };
    assert_eq!(newer.kind, CardKind::Basic);
    // The deck and the nice mark stand apart from the text and the kind.
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    lib.edit_card(id, vec![CardField::Nice(true)]).unwrap();
    let outcome = lib.edit_card_if(id, &mine.seen, vec![CardField::Kind(CardKind::Reversed)]).unwrap();
    assert!(matches!(outcome, EditOutcome::Saved { .. }), "{outcome:?}");
}

#[test]
fn a_deleted_card_is_gone() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    lib.delete(EntityRef::Card(id)).unwrap();
    assert_eq!(lib.card_for_edit(id).unwrap(), None);
    let before = lib.events_since(&VersionVector::default()).unwrap().len();
    let outcome = lib.edit_card_if(id, &mine.seen, vec![CardField::Back("Mine".into())]).unwrap();
    assert_eq!(outcome, EditOutcome::Gone);
    assert_eq!(lib.events_since(&VersionVector::default()).unwrap().len(), before, "nothing written");
    assert_eq!(lib.card_for_edit(kata_core::ids::CardId::new()).unwrap(), None, "never was");
}

#[test]
fn a_field_past_256_kb_is_too_large() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let seen = lib.card_for_edit(id).unwrap().unwrap().seen;
    let full = "x".repeat(MAX_FIELD_BYTES);
    let outcome = lib.edit_card_if(id, &seen, vec![CardField::Back(full.clone())]).unwrap();
    let EditOutcome::Saved { seen } = outcome else { panic!("{outcome:?}") };
    let over = format!("{full}y");
    let refused = lib.edit_card_if(id, &seen, vec![CardField::Front(over)]);
    assert!(matches!(refused, Err(CoreError::FieldTooLarge { limit }) if limit == MAX_FIELD_BYTES));
    assert_eq!(lib.card_for_edit(id).unwrap().unwrap().seen, seen, "nothing written");
}

#[test]
fn a_seen_stamp_round_trips_as_text() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let stamp = lib.card_for_edit(id).unwrap().unwrap().seen;
    let token = stamp.token();
    assert_eq!(EditStamp::from_token(&token).unwrap(), stamp);
    let unset = "0".repeat(2 * 29);
    let other = format!("{}{}", &token[..token.len() - 2 * 29], "02".repeat(29));
    for bad in ["", "zz", &token[1..], &format!("{token}00"), &token.to_uppercase(), &unset, &other] {
        assert!(EditStamp::from_token(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_stamp_kept_before_tags_were_edited_still_saves() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let token = lib.card_for_edit(id).unwrap().unwrap().seen.token();
    // An edit kept on disk by an older app holds a clock fewer, its last.
    let old = EditStamp::from_token(&token[..token.len() - 2 * 29]).unwrap();
    let outcome = lib.edit_card_if(id, &old, vec![CardField::Back("Kept".into())]).unwrap();
    let EditOutcome::Saved { seen } = outcome else { panic!("{outcome:?}") };
    assert_eq!(lib.card_for_edit(id).unwrap().unwrap().back, "Kept");
    // It never read the tags, so it can't set them unseen.
    let tags = lib.edit_card_if(id, &seen, vec![CardField::Tags(vec!["mine".into()])]).unwrap();
    assert!(matches!(tags, EditOutcome::ChangedElsewhere(_)), "{tags:?}");
}

#[test]
fn the_decks_language_round_trips_and_syncs() {
    let (mut a, clock_a) = device_at(T0);
    let (mut b, clock_b) = device_at(T0);
    let deck = a.create_deck("Code", None).unwrap();
    let language = |lib: &Library| {
        lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap().code_language
    };
    assert_eq!(language(&a), "", "none to begin with");
    a.set_deck(deck, vec![DeckField::CodeLanguage("rust".into())]).unwrap();
    assert_eq!(language(&a), "rust");
    exchange(&mut a, &mut b);
    assert_eq!(language(&b), "rust");
    // Both change it before they next sync: the later change wins on both.
    clock_a.advance(1_000);
    a.set_deck(deck, vec![DeckField::CodeLanguage("python".into())]).unwrap();
    clock_b.advance(2_000);
    b.set_deck(deck, vec![DeckField::CodeLanguage("go".into())]).unwrap();
    exchange(&mut a, &mut b);
    assert_eq!(language(&a), "go");
    assert_eq!(language(&b), "go");
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
    // Back to none.
    a.set_deck(deck, vec![DeckField::CodeLanguage(String::new())]).unwrap();
    assert_eq!(language(&a), "");
}

#[test]
fn a_version_5_file_gains_an_empty_language() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let deck = {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        lib.create_deck("Old", None).unwrap()
    };
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} PRAGMA user_version = 5;"
        ))
        .unwrap();
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let decks = lib.decks(&Day::utc(T0)).unwrap();
    assert_eq!((decks[0].name.as_str(), decks[0].code_language.as_str()), ("Old", ""));
    lib.set_deck(deck, vec![DeckField::CodeLanguage("sql".into())]).unwrap();
    assert_eq!(lib.decks(&Day::utc(T0)).unwrap()[0].code_language, "sql");
}

/// Before version 6 a card that synced before its deck could be studied.
/// The upgrade applies today's rule to cards already stored that way.
#[test]
fn a_version_5_file_stops_offering_a_card_whose_deck_has_not_arrived() {
    use kata_core::store::Scope;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let deck = lib.create_deck("Old", None).unwrap();
        lib.add_card(
            deck,
            NewCard {
                kind: CardKind::Basic,
                front: "Q".into(),
                back: "A".into(),
                extra: String::new(),
                tags: vec![],
            },
        )
        .unwrap();
    }
    // As a version 5 file holds it: the deck not yet arrived, the card studyable.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} DELETE FROM decks; UPDATE prompts SET studyable = 1; PRAGMA user_version = 5;"
        ))
        .unwrap();
    let lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    assert_eq!(lib.next_prompt(Scope::All).unwrap(), None);
}

/// One card reads as a session would show it, in every mode: the editor
/// refreshes the card on screen with it after an edit.
#[test]
fn one_card_reads_as_a_session_shows_it() {
    use kata_core::model::StudyMode;
    use kata_core::store::{Scope, StudyQuery};
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Capitals", None).unwrap();
    let new = |kind, front: &str, back: &str| NewCard {
        kind,
        front: front.into(),
        back: back.into(),
        extra: String::new(),
        tags: vec![],
    };
    let cards = lib
        .add_cards(
            deck,
            vec![
                new(CardKind::Reversed, "France", "Paris"),
                new(CardKind::Basic, "Spain", "Madrid"),
                new(CardKind::Basic, "Italy", "Rome"),
                new(CardKind::Basic, "Japan", "Tokyo"),
                new(CardKind::Cloze, "{{c1::Ottawa}} is in {{c2::Canada}}", ""),
            ],
        )
        .unwrap();
    for mode in
        [StudyMode::Flip, StudyMode::Cram, StudyMode::Typed, StudyMode::MultipleChoice, StudyMode::Match]
    {
        let query =
            StudyQuery { scope: Scope::Deck(deck), mode, day: Day::utc(T0), cards: None, ask: Ask::Today };
        let page = lib.study(&query, None, 100).unwrap();
        for &card in &cards {
            let session: Vec<_> =
                page.prompts.iter().filter(|p| p.view.prompt.card == card).cloned().collect();
            assert_eq!(lib.study_card(card, mode).unwrap(), session, "{mode:?} {card}");
        }
    }
    lib.edit_card(cards[1], vec![CardField::Suspended(true)]).unwrap();
    assert_eq!(lib.study_card(cards[1], StudyMode::Flip).unwrap(), vec![], "suspended");
    lib.delete(EntityRef::Card(cards[2])).unwrap();
    assert_eq!(lib.study_card(cards[2], StudyMode::Flip).unwrap(), vec![], "deleted");
}

#[test]
fn a_card_added_with_its_options_reads_back_in_one_change() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Capitals", None).unwrap();
    let before = lib.events_since(&VersionVector::default()).unwrap().len();
    let card = NewCard {
        kind: CardKind::MultipleChoice,
        front: "Capital of Peru?".into(),
        back: "Lima".into(),
        extra: String::new(),
        tags: vec![],
    };
    let options = vec!["Quito".to_owned(), "Bogotá".to_owned(), "La Paz".to_owned()];
    let ids = lib.add_cards_with_choices(deck, vec![(card, options.clone())]).unwrap();
    assert_eq!(lib.events_since(&VersionVector::default()).unwrap().len(), before + 1, "one event");
    assert_eq!(lib.card_for_edit(ids[0]).unwrap().unwrap().choices, options);
}

#[test]
fn a_preview_renders_as_the_stored_card_and_writes_nothing() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Capitals", None).unwrap();
    let front = "{{c1::Canberra::city}} sits on the **{{c2::Molonglo}}**";
    let id = lib
        .add_card(
            deck,
            NewCard {
                kind: CardKind::Cloze,
                front: front.into(),
                back: "`ACT`".into(),
                extra: "$x^2$".into(),
                tags: vec![],
            },
        )
        .unwrap();
    let stored = lib.card(id).unwrap().unwrap();
    let before = lib.events_since(&VersionVector::default()).unwrap().len();
    let preview = lib.preview_card(CardKind::Cloze, front, "`ACT`", "$x^2$", &["**no**".into()]);
    assert_eq!(preview.front, stored.front_html);
    assert_eq!(preview.back, stored.back_html);
    assert_eq!(preview.extra, stored.extra_html);
    assert_eq!(preview.choices, ["<p><strong>no</strong></p>\n"]);
    assert!(preview.front.contains(r#"data-cloze="2""#), "{}", preview.front);
    // Clozes are marked only on a cloze card's front.
    let basic = lib.preview_card(CardKind::Basic, front, "", "", &[]);
    assert!(!basic.front.contains("kata-cloze"), "{}", basic.front);
    assert_eq!(lib.events_since(&VersionVector::default()).unwrap().len(), before);
}

#[test]
fn a_card_saved_with_a_check_is_rendered_at_once() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    let outcome = lib.edit_card_if(id, &mine.seen, vec![CardField::Front("**Mine**".into())]).unwrap();
    assert!(matches!(outcome, EditOutcome::Saved { .. }), "{outcome:?}");
    assert_eq!(lib.stale_renders().unwrap(), 0, "rendered on saving, not left for later");
}

/// Another program on the same file (a command line tool beside the app)
/// commits a change while this save waits for the write lock. The check and
/// the write must be one step, so the save sees that change and asks first.
#[test]
fn a_change_committed_while_a_save_waits_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let id = add(&mut lib);
    let mine = lib.card_for_edit(id).unwrap().unwrap();
    // A second card's Front, changed by the other program, lends a real clock reading.
    let mut other = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0 + HOUR_MS))).unwrap();
    let deck = other.create_deck("Other", None).unwrap();
    let lender = other
        .add_card(
            deck,
            NewCard {
                kind: CardKind::Basic,
                front: "a".into(),
                back: "b".into(),
                extra: String::new(),
                tags: vec![],
            },
        )
        .unwrap();
    other.edit_card(lender, vec![CardField::Front("c".into())]).unwrap();
    drop(other);
    // The other program takes the write lock and changes this card's Front.
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap();
    raw.execute("UPDATE cards SET front = 'Theirs' WHERE id = ?1", [id.as_uuid()]).unwrap();
    raw.execute(
        "UPDATE field_clocks SET hlc = (SELECT hlc FROM field_clocks WHERE entity = ?2 AND field = 'front')
         WHERE entity = ?1 AND field = 'front'",
        [id.as_uuid(), lender.as_uuid()],
    )
    .unwrap();
    let save = std::thread::spawn(move || {
        lib.edit_card_if(id, &mine.seen, vec![CardField::Front("Mine".into())]).unwrap()
    });
    // Long enough for the save to start; well inside its 5 s wait for the lock.
    std::thread::sleep(std::time::Duration::from_millis(300));
    raw.execute_batch("COMMIT").unwrap();
    let outcome = save.join().unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("saved over it: {outcome:?}") };
    assert_eq!(newer.front, "Theirs");
}

#[test]
fn an_older_change_that_arrives_late_still_counts() {
    // The phone changes Front offline; the Mac then changes Back and opens
    // the card. When the phone's Front arrives, it is older than anything the
    // Mac read, yet the Mac never saw it: saving Front must ask first.
    let (mut mac, mac_clock) = device_at(T0);
    let (mut phone, phone_clock) = device_at(T0);
    let id = add(&mut mac);
    exchange(&mut mac, &mut phone);
    phone_clock.set(T0 + HOUR_MS);
    phone.edit_card(id, vec![CardField::Front("The phone's".into())]).unwrap();
    mac_clock.set(T0 + 2 * HOUR_MS);
    mac.edit_card(id, vec![CardField::Back("The Mac's".into())]).unwrap();
    let mine = mac.card_for_edit(id).unwrap().unwrap();
    exchange(&mut mac, &mut phone);
    assert_eq!(mac.card_for_edit(id).unwrap().unwrap().front, "The phone's", "the phone's Front won");
    let outcome = mac.edit_card_if(id, &mine.seen, vec![CardField::Front("Mine".into())]).unwrap();
    let EditOutcome::ChangedElsewhere(newer) = outcome else { panic!("{outcome:?}") };
    assert_eq!(newer.front, "The phone's");
}

#[test]
fn the_stamp_an_edit_left_reads_back_after_changes_made_since() {
    let (mut lib, _) = device_at(T0);
    let id = add(&mut lib);
    let read = lib.card_for_edit(id).unwrap().unwrap().seen;
    let writer = lib.device();
    let before = lib.written_by(writer).unwrap();
    let EditOutcome::Saved { seen: left } =
        lib.edit_card_if(id, &read, vec![CardField::Front("What does `?` return?".into())]).unwrap()
    else {
        panic!("not saved")
    };
    // A change made since, by another writer: the card's stamp moves on.
    lib.new_writer();
    lib.edit_card(id, vec![CardField::Back("The error".into())]).unwrap();
    assert_ne!(lib.card_for_edit(id).unwrap().unwrap().seen, left);
    // What the edit left, from the read and what its writer wrote after `before`.
    assert_eq!(lib.stamp_left_by(id, &read, writer, before).unwrap(), left);
    // A writer that wrote nothing after it left the read as it was.
    assert_eq!(lib.stamp_left_by(id, &read, writer, before + 1).unwrap(), read);
}
