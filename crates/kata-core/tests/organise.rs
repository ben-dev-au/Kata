// SPDX-License-Identifier: AGPL-3.0-or-later
//! Organising decks: moving, archiving, deleting a whole tree, and
//! Recently deleted (decisions 115 to 118 and 122).

mod common;

use common::{
    HOUR_MS, T0, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13, UNDO_V14, card, device_at, exchange,
};
use kata_core::CoreError;
use kata_core::clock::WallClock as _;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef, Op};
use kata_core::ids::DeckId;
use kata_core::model::CardKind;
use kata_core::scheduler::DAY_MS;
use kata_core::store::{DeleteCounts, Library};
use kata_core::version_vector::VersionVector;

fn listed(lib: &Library) -> Vec<String> {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().map(|d| d.name).collect()
}

fn summary(lib: &Library, deck: DeckId) -> kata_core::store::DeckSummary {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).expect("listed")
}

#[test]
fn a_deck_cannot_move_inside_itself() {
    let (mut lib, _) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    for into in [course, topic] {
        let refused = lib.move_deck(course, Some(into), None).unwrap_err();
        assert!(
            matches!(&refused, CoreError::InvalidInput(m) if m == "A deck can't go inside itself."),
            "{refused:?}"
        );
    }
    assert_eq!(summary(&lib, course).parent, None);
}

#[test]
fn moving_to_another_collection_takes_everything_inside() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let work = lib.create_collection("Work").unwrap();
    let course = lib.create_deck("Course", Some(uni)).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    assert_eq!(summary(&lib, topic).collection, Some(uni));
    lib.move_deck(course, None, Some(work)).unwrap();
    assert_eq!(summary(&lib, course).collection, Some(work));
    assert_eq!(summary(&lib, topic).collection, Some(work));
    // Out to the top of no collection.
    lib.move_deck(topic, None, None).unwrap();
    assert_eq!((summary(&lib, topic).parent, summary(&lib, topic).collection), (None, None));
}

#[test]
fn restore_clears_only_its_own_flag() {
    let (mut lib, _) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    lib.set_archived(EntityRef::Deck(topic), true).unwrap();
    lib.set_archived(EntityRef::Deck(course), true).unwrap();
    assert_eq!(listed(&lib), Vec::<String>::new());
    lib.set_archived(EntityRef::Deck(course), false).unwrap();
    assert_eq!(listed(&lib), ["Course"], "the topic was archived on its own, so it stays archived");
    lib.set_archived(EntityRef::Deck(topic), false).unwrap();
    assert_eq!(listed(&lib), ["Course", "Topic"]);
}

#[test]
fn deleting_a_parent_deletes_everything_inside_and_says_how_much() {
    let (mut lib, _) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    let deeper = lib.create_deck("Deeper", None).unwrap();
    let other = lib.create_deck("Other", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    lib.move_deck(deeper, Some(topic), None).unwrap();
    for deck in [course, topic, deeper, deeper, other] {
        lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    }
    assert_eq!(lib.delete_tree(course).unwrap(), DeleteCounts { decks: 3, cards: 4 });
    assert_eq!(listed(&lib), ["Other"]);
}

/// The question before deleting counts what Delete takes, archived decks
/// inside included, and changes nothing.
#[test]
fn delete_counts_say_what_delete_would_take_without_taking_it() {
    let (mut lib, _) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let old = lib.create_deck("Old topic", None).unwrap();
    lib.move_deck(old, Some(course), None).unwrap();
    lib.add_card(course, card(CardKind::Basic, "Q")).unwrap();
    lib.add_card(old, card(CardKind::Basic, "Q")).unwrap();
    lib.set_deck(old, vec![kata_core::event::DeckField::Archived(true)]).unwrap();
    let counts = lib.delete_counts(course).unwrap();
    assert_eq!(counts, DeleteCounts { decks: 2, cards: 2 });
    assert_eq!(listed(&lib), ["Course"]);
    assert_eq!(lib.delete_tree(course).unwrap(), counts);
}

#[test]
fn restoring_a_delete_brings_back_all_it_took() {
    let (mut lib, clock) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    let kept = lib.add_card(topic, card(CardKind::Basic, "kept")).unwrap();
    let gone = lib.add_card(topic, card(CardKind::Basic, "deleted before")).unwrap();
    lib.delete(EntityRef::Card(gone)).unwrap();
    clock.advance(HOUR_MS);
    lib.delete_tree(course).unwrap();
    let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
    assert_eq!(deleted.len(), 2, "the tree, and the card deleted on its own");
    let tree = deleted.iter().find(|d| d.what == EntityRef::Deck(course)).expect("the tree's delete");
    assert_eq!((tree.name.as_str(), tree.decks, tree.cards), ("Course", 2, 1));
    lib.restore_deleted(tree.what).unwrap();
    assert_eq!(listed(&lib), ["Course", "Topic"]);
    assert!(lib.is_live(EntityRef::Card(kept)).unwrap());
    assert!(!lib.is_live(EntityRef::Card(gone)).unwrap(), "deleted apart, so not brought back");
    assert_eq!(summary(&lib, topic).parent, Some(course));
    assert_eq!(lib.recently_deleted(clock.now_ms()).unwrap().len(), 1);
}

#[test]
fn a_deleted_cloze_card_is_named_without_its_answers() {
    let (mut lib, clock) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    for (kind, front, named) in [
        (CardKind::Cloze, "{{c1::secret\nsecret}} over lines\nsecond", "[\u{2026}] over lines"),
        (CardKind::Basic, "{{c1::plain}}", "{{c1::plain}}"),
    ] {
        let id = lib.add_card(deck, card(kind, front)).unwrap();
        lib.delete(EntityRef::Card(id)).unwrap();
        let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
        assert_eq!(deleted.iter().find(|d| d.what == EntityRef::Card(id)).unwrap().name, named);
    }
}

#[test]
fn a_deleted_card_says_which_deck_it_was_in() {
    // Two cloze cards can both be listed as a blank alone: the deck tells them apart.
    let (mut lib, clock) = device_at(T0);
    let mut cards = Vec::new();
    for name in ["One", "Two"] {
        let deck = lib.create_deck(name, None).unwrap();
        let id = lib.add_card(deck, card(CardKind::Cloze, "{{c1::secret}}")).unwrap();
        lib.delete(EntityRef::Card(id)).unwrap();
        cards.push((EntityRef::Card(id), name));
        lib.delete_tree(deck).unwrap();
    }
    let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
    for (id, name) in cards {
        let listed = deleted.iter().find(|d| d.what == id).unwrap();
        assert_eq!((listed.name.as_str(), listed.deck.as_deref()), ("[\u{2026}]", Some(name)));
    }
    assert!(deleted.iter().filter(|d| matches!(d.what, EntityRef::Deck(_))).all(|d| d.deck.is_none()));
}

#[test]
fn cards_deleted_together_name_a_deck_only_when_they_shared_it() {
    let (mut lib, clock) = device_at(T0);
    let one = lib.create_deck("One", None).unwrap();
    let two = lib.create_deck("Two", None).unwrap();
    let mut add = |deck, front: &str| lib.add_card(deck, card(CardKind::Basic, front)).unwrap();
    let (a, b, c, d) = (add(one, "a"), add(one, "b"), add(one, "c"), add(two, "d"));
    lib.delete_cards(&[a, b]).unwrap();
    clock.advance(1);
    lib.delete_cards(&[c, d]).unwrap();
    let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
    let said: Vec<_> = deleted.iter().map(|d| (d.cards, d.deck.as_deref())).collect();
    assert_eq!(said, [(2, None), (2, Some("One"))]);
}

#[test]
fn a_deleted_card_known_only_in_part_is_named_without_its_answers() {
    // Its kind hasn't synced yet, so it may be a cloze card.
    let (mut from, clock) = device_at(T0);
    let deck = from.create_deck("D", None).unwrap();
    let id = from.add_card(deck, card(CardKind::Cloze, "{{c1::first}} answer")).unwrap();
    clock.advance(1);
    from.edit_card(id, vec![CardField::Front("{{c1::secret}} answer".into())]).unwrap();
    from.delete(EntityRef::Card(id)).unwrap();
    let mut events = from.events_since(&VersionVector::default()).unwrap();
    events.retain(|e| !matches!(&e.op, Op::SetCard { fields, .. } if fields.iter().any(|f| matches!(f, CardField::Kind(_)))));
    let (mut to, _) = device_at(T0 + 2);
    to.apply_remote(&events).unwrap();
    let deleted = to.recently_deleted(clock.now_ms()).unwrap();
    let listed = deleted.iter().find(|d| d.what == EntityRef::Card(id)).unwrap();
    assert_eq!((listed.name.as_str(), listed.deck.as_deref()), ("[\u{2026}] answer", None));
}

#[test]
fn a_delete_leaves_the_list_after_30_days() {
    let (mut lib, clock) = device_at(T0);
    let deck = lib.create_deck("Old", None).unwrap();
    lib.delete_tree(deck).unwrap();
    assert_eq!(lib.recently_deleted(T0 + 30 * DAY_MS - 1).unwrap().len(), 1);
    assert_eq!(lib.recently_deleted(T0 + 30 * DAY_MS).unwrap().len(), 0);
    drop(clock);
}

#[test]
fn restoring_a_deck_whose_collection_is_gone_puts_it_in_no_collection() {
    let (mut lib, clock) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let deck = lib.create_deck("Course", Some(uni)).unwrap();
    lib.delete_tree(deck).unwrap();
    lib.delete(EntityRef::Collection(uni)).unwrap();
    let id = lib
        .recently_deleted(clock.now_ms())
        .unwrap()
        .iter()
        .find(|d| d.what == EntityRef::Deck(deck))
        .unwrap()
        .what;
    lib.restore_deleted(id).unwrap();
    assert_eq!(summary(&lib, deck).collection, None);
}

/// Two deletes stay two, even made in one millisecond.
#[test]
fn two_deletes_in_one_millisecond_stay_two() {
    let (mut lib, clock) = device_at(T0);
    let deck = lib.create_deck("Course", None).unwrap();
    let apart = lib.add_card(deck, card(CardKind::Basic, "deleted first")).unwrap();
    lib.add_card(deck, card(CardKind::Basic, "deleted with the deck")).unwrap();
    lib.delete(EntityRef::Card(apart)).unwrap();
    lib.delete_tree(deck).unwrap();
    let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
    assert_eq!(deleted.len(), 2, "{deleted:?}");
    let tree = deleted.iter().find(|d| d.what == EntityRef::Deck(deck)).expect("the tree's delete");
    assert_eq!((tree.decks, tree.cards), (1, 1));
    lib.restore_deleted(tree.what).unwrap();
    assert!(!lib.is_live(EntityRef::Card(apart)).unwrap(), "deleted apart, so not brought back");
}

/// A card last changed on a device whose clock is far ahead is deleted at a
/// reading after that change, later than the rest of the delete: it is still
/// the same delete, and restoring brings it back.
#[test]
fn a_delete_over_a_change_from_a_clock_far_ahead_stays_whole() {
    let (mut phone, clock) = device_at(T0);
    let (mut ahead, _) = device_at(T0 + 3 * HOUR_MS);
    let deck = phone.create_deck("Course", None).unwrap();
    let ids = phone.add_cards(deck, vec![card(CardKind::Basic, "Q1"), card(CardKind::Basic, "Q2")]).unwrap();
    exchange(&mut phone, &mut ahead);
    ahead.edit_card(ids[0], vec![CardField::Back("changed ahead".into())]).unwrap();
    exchange(&mut phone, &mut ahead);
    phone.delete_tree(deck).unwrap();
    let deleted = phone.recently_deleted(clock.now_ms()).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!(deleted[0].cards, 2);
    phone.restore_deleted(deleted[0].what).unwrap();
    for id in ids {
        assert!(phone.is_live(EntityRef::Card(id)).unwrap());
    }
}

/// A delete made before deletes carried their batch is still told apart by
/// its device and time, after the file gains the column.
#[test]
fn a_version_8_files_deletes_still_list_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let (course, kept) = {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let course = lib.create_deck("Course", None).unwrap();
        let kept = lib.add_card(course, card(CardKind::Basic, "Q")).unwrap();
        lib.delete_tree(course).unwrap();
        (course, kept)
    };
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} PRAGMA user_version = 8;"
        ))
        .unwrap();
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let deleted = lib.recently_deleted(T0).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!((deleted[0].decks, deleted[0].cards), (1, 1));
    lib.restore_deleted(EntityRef::Deck(course)).unwrap();
    assert!(lib.is_live(EntityRef::Card(kept)).unwrap());
}

/// Two devices that each moved one deck inside the other leave a loop as
/// written. Deleting it lists one entry, and restoring it brings both back.
#[test]
fn a_deleted_loop_of_decks_is_listed_once() {
    let (mut phone, clock) = device_at(T0);
    let (mut mac, _) = device_at(T0);
    let a = phone.create_deck("A", None).unwrap();
    let b = phone.create_deck("B", None).unwrap();
    exchange(&mut phone, &mut mac);
    phone.move_deck(a, Some(b), None).unwrap();
    mac.move_deck(b, Some(a), None).unwrap();
    exchange(&mut phone, &mut mac);
    let top = summary(&phone, a).parent.map_or(a, |_| b);
    assert_eq!(phone.delete_tree(top).unwrap(), DeleteCounts { decks: 2, cards: 0 });
    let deleted = phone.recently_deleted(clock.now_ms()).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!(deleted[0].decks, 2);
    phone.restore_deleted(deleted[0].what).unwrap();
    assert_eq!(listed(&phone).len(), 2);
}

/// A loop's top is the deck moved last, whichever is the smaller, so a
/// collection deleted with it is one entry that brings it back whole.
#[test]
fn a_collection_holding_a_loop_of_decks_is_deleted_and_restored_whole() {
    for smaller_in_uni in [true, false] {
        let (mut phone, clock) = device_at(T0);
        let (mut mac, mac_clock) = device_at(T0);
        let uni = phone.create_collection("Uni").unwrap();
        let mut decks = ["A", "B"].map(|name| phone.create_deck(name, None).unwrap());
        decks.sort_unstable();
        let [mut loose, mut held] = decks;
        if smaller_in_uni {
            std::mem::swap(&mut loose, &mut held);
        }
        phone.move_deck(held, None, Some(uni)).unwrap();
        exchange(&mut phone, &mut mac);
        phone.move_deck(loose, Some(held), None).unwrap();
        mac_clock.advance(HOUR_MS);
        mac.move_deck(held, Some(loose), None).unwrap();
        exchange(&mut phone, &mut mac);
        clock.advance(2 * HOUR_MS);
        assert_eq!([loose, held].map(|d| summary(&phone, d).collection), [Some(uni); 2]);
        let all = DeleteCounts { decks: 2, cards: 0 };
        assert_eq!(phone.delete_collection(uni).unwrap(), all);
        let deleted = phone.recently_deleted(clock.now_ms()).unwrap();
        assert_eq!(
            deleted.iter().map(|d| (d.what, d.decks)).collect::<Vec<_>>(),
            [(EntityRef::Collection(uni), 2)]
        );
        phone.restore_deleted(EntityRef::Collection(uni)).unwrap();
        assert_eq!([loose, held].map(|d| summary(&phone, d).collection), [Some(uni); 2]);
    }
}

/// A deleted deck whose parent loop runs back to it through a deck brought
/// back since by an edit is still listed: the walk stops at the deck itself.
#[test]
fn a_deleted_deck_in_a_loop_through_a_deck_brought_back_stays_listed() {
    let (mut phone, clock) = device_at(T0);
    let (mut mac, mac_clock) = device_at(T0);
    let a = phone.create_deck("A", None).unwrap();
    let b = phone.create_deck("B", None).unwrap();
    exchange(&mut phone, &mut mac);
    phone.move_deck(a, Some(b), None).unwrap();
    mac.move_deck(b, Some(a), None).unwrap();
    exchange(&mut phone, &mut mac);
    let (top, other) = if summary(&phone, a).parent.is_none() { (a, b) } else { (b, a) };
    phone.delete_tree(top).unwrap();
    mac_clock.advance(HOUR_MS);
    mac.set_deck(other, vec![kata_core::event::DeckField::Name("Brought back".into())]).unwrap();
    exchange(&mut phone, &mut mac);
    assert!(phone.is_live(EntityRef::Deck(other)).unwrap(), "brought back by the edit");
    assert!(!phone.is_live(EntityRef::Deck(top)).unwrap());
    let deleted = phone.recently_deleted(clock.now_ms() + HOUR_MS).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!(deleted[0].what, EntityRef::Deck(top));
}

/// Recently deleted is worked out from what synced, so another device lists
/// the same delete and can restore it.
#[test]
fn a_delete_made_elsewhere_lists_and_restores_the_same() {
    let (mut phone, clock) = device_at(T0);
    let (mut mac, _) = device_at(T0);
    let course = phone.create_deck("Course", None).unwrap();
    let topic = phone.create_deck("Topic", None).unwrap();
    phone.move_deck(topic, Some(course), None).unwrap();
    phone.add_card(topic, card(CardKind::Basic, "Q")).unwrap();
    phone.delete_tree(course).unwrap();
    exchange(&mut phone, &mut mac);
    let now = clock.now_ms();
    assert_eq!(mac.recently_deleted(now).unwrap(), phone.recently_deleted(now).unwrap());
    let id = mac.recently_deleted(now).unwrap()[0].what;
    mac.restore_deleted(id).unwrap();
    exchange(&mut phone, &mut mac);
    assert_eq!(listed(&phone), ["Course", "Topic"]);
    assert_eq!(phone.recently_deleted(now).unwrap(), []);
}

/// A card added elsewhere to a deck deleted here keeps the deck on Home;
/// the deck's other cards stay restorable from Recently deleted.
#[test]
fn a_deck_kept_by_a_card_added_elsewhere_still_offers_the_rest_of_its_delete() {
    let (mut phone, clock) = device_at(T0);
    let (mut mac, mac_clock) = device_at(T0);
    let deck = phone.create_deck("Verbs", None).unwrap();
    let first = phone.add_card(deck, card(CardKind::Basic, "one")).unwrap();
    let second = phone.add_card(deck, card(CardKind::Basic, "two")).unwrap();
    exchange(&mut phone, &mut mac);
    phone.delete_tree(deck).unwrap();
    mac_clock.advance(HOUR_MS);
    mac.add_card(deck, card(CardKind::Basic, "three")).unwrap();
    exchange(&mut phone, &mut mac);
    assert_eq!(listed(&phone), ["Verbs"], "kept by the card added elsewhere");
    let deleted = phone.recently_deleted(clock.now_ms() + HOUR_MS).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!((deleted[0].what, deleted[0].cards), (EntityRef::Deck(deck), 2));
    phone.restore_deleted(deleted[0].what).unwrap();
    assert!(
        phone.is_live(EntityRef::Card(first)).unwrap() && phone.is_live(EntityRef::Card(second)).unwrap()
    );
}

/// A deck deleted with its parent but changed meanwhile on another device
/// comes back at the top; its cards, deleted with the tree, stay one delete
/// to restore, not a list of single cards.
#[test]
fn a_deck_brought_back_by_an_edit_lists_its_cards_with_the_delete() {
    let (mut phone, clock) = device_at(T0);
    let (mut mac, mac_clock) = device_at(T0);
    let course = phone.create_deck("Course", None).unwrap();
    let topic = phone.create_deck("Topic", None).unwrap();
    phone.move_deck(topic, Some(course), None).unwrap();
    let cards: Vec<_> =
        ["one", "two"].iter().map(|f| phone.add_card(topic, card(CardKind::Basic, f)).unwrap()).collect();
    exchange(&mut phone, &mut mac);
    phone.delete_tree(course).unwrap();
    mac_clock.advance(HOUR_MS);
    mac.set_deck(topic, vec![kata_core::event::DeckField::Name("Topic 1".into())]).unwrap();
    exchange(&mut phone, &mut mac);
    assert_eq!(listed(&phone), ["Topic 1"], "at the top, its parent gone");
    let now = clock.now_ms() + HOUR_MS;
    let deleted = phone.recently_deleted(now).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!((deleted[0].what, deleted[0].cards), (EntityRef::Deck(course), 2));
    assert_eq!(mac.recently_deleted(now).unwrap(), deleted);
    phone.restore_deleted(deleted[0].what).unwrap();
    assert!(cards.iter().all(|c| phone.is_live(EntityRef::Card(*c)).unwrap()));
}

/// The Archived view lists what was archived itself, by name, with how much
/// each holds; a deck hidden only by its parent isn't listed on its own.
#[test]
fn archived_lists_what_was_archived_and_how_much_it_holds() {
    let (mut lib, _) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    lib.add_card(topic, card(CardKind::Basic, "Q")).unwrap();
    let uni = lib.create_collection("Uni").unwrap();
    lib.create_deck("Maths", Some(uni)).unwrap();
    assert_eq!(lib.archived().unwrap(), []);
    lib.set_archived(EntityRef::Deck(course), true).unwrap();
    lib.set_archived(EntityRef::Collection(uni), true).unwrap();
    let rows: Vec<_> = lib.archived().unwrap().into_iter().map(|a| (a.name, a.decks, a.cards)).collect();
    assert_eq!(rows, [("Course".to_owned(), 2, 1), ("Uni".to_owned(), 1, 0)]);
    lib.set_archived(EntityRef::Deck(course), false).unwrap();
    assert_eq!(lib.archived().unwrap().len(), 1);
}

/// A deck's card list can show everything inside it or its own cards only
/// (decision 126 e).
#[test]
fn browse_lists_a_decks_own_cards_or_everything_inside() {
    let (mut lib, _) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    lib.add_card(course, card(CardKind::Basic, "own")).unwrap();
    lib.add_card(topic, card(CardKind::Basic, "inside")).unwrap();
    let fronts = |own: bool| -> Vec<String> {
        let query = kata_core::store::BrowseQuery { deck: Some(course), own, ..Default::default() };
        let mut rows: Vec<String> =
            lib.browse(&query, None, 50).unwrap().rows.into_iter().map(|r| r.front).collect();
        rows.sort();
        rows
    };
    assert_eq!(fronts(false), ["inside", "own"]);
    assert_eq!(fronts(true), ["own"]);
}

/// The decks Home leaves out, for a deck page and Browse to name them.
#[test]
fn hidden_decks_are_the_ones_home_leaves_out() {
    let (mut lib, _) = device_at(T0);
    let shown = lib.create_deck("Shown", None).unwrap();
    let old = lib.create_deck("Old", None).unwrap();
    let under = lib.create_deck("Under", None).unwrap();
    lib.move_deck(under, Some(old), None).unwrap();
    lib.set_deck(old, vec![kata_core::event::DeckField::Archived(true)]).unwrap();
    let hidden = lib.hidden_decks(&Day::utc(T0)).unwrap();
    let names: Vec<(&str, bool, bool)> =
        hidden.iter().map(|d| (d.name.as_str(), d.archived, d.hidden)).collect();
    assert_eq!(names, [("Old", true, true), ("Under", false, true)]);
    assert!(lib.decks(&Day::utc(T0)).unwrap().iter().all(|d| d.id == shown));
}

/// An archived collection leaves the collection list, so nothing offers it
/// as a place for a deck; Archived still lists it to restore (decision 113).
#[test]
fn an_archived_collection_leaves_the_collection_list() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    lib.create_collection("Work").unwrap();
    lib.set_archived(EntityRef::Collection(uni), true).unwrap();
    let names: Vec<String> = lib.collections().unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["Work"]);
    assert_eq!(lib.archived().unwrap().len(), 1);
}

/// Restoring a card deleted on its own brings its deleted deck back to Home;
/// the rest of the deck's delete (its other cards, a deck inside) stays
/// listed and can still be restored.
#[test]
fn restoring_a_card_leaves_the_rest_of_its_decks_delete_listed() {
    let (mut lib, clock) = device_at(T0);
    let course = lib.create_deck("Course", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    let apart = lib.add_card(course, card(CardKind::Basic, "apart")).unwrap();
    let with_deck = lib.add_card(course, card(CardKind::Basic, "with the deck")).unwrap();
    lib.add_card(topic, card(CardKind::Basic, "inside")).unwrap();
    lib.delete(EntityRef::Card(apart)).unwrap();
    clock.advance(HOUR_MS);
    lib.delete_tree(course).unwrap();
    lib.restore_deleted(EntityRef::Card(apart)).unwrap();
    assert!(listed(&lib).contains(&"Course".to_owned()), "the card brings its deck back");
    let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!(deleted[0].what, EntityRef::Deck(course));
    assert_eq!(deleted[0].cards, 2, "the deck's other card and the one inside");
    lib.restore_deleted(deleted[0].what).unwrap();
    assert!(lib.is_live(EntityRef::Card(with_deck)).unwrap());
    assert_eq!(listed(&lib), ["Course", "Topic"]);
}

#[test]
fn several_decks_move_together_or_not_at_all() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let work = lib.create_collection("Work").unwrap();
    let [a, b, inside, into] =
        ["A", "B", "Inside", "Into"].map(|name| lib.create_deck(name, Some(uni)).unwrap());
    lib.move_deck(inside, Some(a), None).unwrap();
    // One already inside another that moves stays in it.
    lib.move_decks(&[inside, a, b, a], None, Some(work)).unwrap();
    assert_eq!([a, b, inside].map(|d| summary(&lib, d).collection), [Some(work); 3]);
    assert_eq!([a, b, inside].map(|d| summary(&lib, d).parent), [None, None, Some(a)]);
    // Into a deck, all in one change.
    let writes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let told = std::sync::Arc::clone(&writes);
    lib.on_write(Box::new(move || {
        told.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }));
    lib.move_decks(&[a, b], Some(into), None).unwrap();
    assert_eq!([a, b].map(|d| summary(&lib, d).parent), [Some(into); 2]);
    assert_eq!(writes.load(std::sync::atomic::Ordering::Relaxed), 1);
    // The first could move, but not the second, so neither does.
    let c = lib.create_deck("C", Some(uni)).unwrap();
    let refused = lib.move_decks(&[c, into], Some(a), None).unwrap_err();
    assert!(matches!(refused, CoreError::InvalidInput(_)), "{refused:?}");
    assert_eq!(summary(&lib, c).parent, None);
    lib.delete_tree(b).unwrap();
    assert!(matches!(lib.move_decks(&[a, b], None, None), Err(CoreError::NotFound(_))));
    assert_eq!(summary(&lib, a).parent, Some(into));
}

#[test]
fn several_decks_are_archived_together() {
    let (mut lib, _) = device_at(T0);
    let [a, b, _] = ["A", "B", "C"].map(|name| lib.create_deck(name, None).unwrap());
    lib.archive_decks(&[a, b]).unwrap();
    assert_eq!(listed(&lib), ["C"]);
    lib.delete_tree(b).unwrap();
    lib.set_archived(EntityRef::Deck(a), false).unwrap();
    assert!(matches!(lib.archive_decks(&[a, b]), Err(CoreError::NotFound(_))));
    assert_eq!(listed(&lib), ["A", "C"], "none, as one was gone");
}

#[test]
fn decks_deleted_together_can_come_back_one_at_a_time() {
    let (mut lib, _) = device_at(T0);
    let [a, b, inside] = ["A", "B", "Inside"].map(|name| lib.create_deck(name, None).unwrap());
    lib.move_deck(inside, Some(a), None).unwrap();
    for deck in [a, b, inside] {
        lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    }
    let all = DeleteCounts { decks: 3, cards: 3 };
    assert_eq!(lib.deck_counts(&[inside, b, a]).unwrap(), all, "each once");
    assert_eq!(lib.delete_decks(&[inside, b, a]).unwrap(), all);
    assert_eq!(listed(&lib), Vec::<String>::new());
    let deleted = lib.recently_deleted(T0).unwrap();
    let mut found: Vec<_> = deleted.iter().map(|d| (d.name.as_str(), d.decks, d.cards)).collect();
    found.sort_unstable();
    assert_eq!(found, [("A", 2, 2), ("B", 1, 1)]);
    lib.restore_deleted(EntityRef::Deck(a)).unwrap();
    assert_eq!(listed(&lib), ["A", "Inside"]);
    assert_eq!(lib.recently_deleted(T0).unwrap().len(), 1);
}

/// A clock that moves on a millisecond each time it is read.
struct Ticking(std::sync::atomic::AtomicI64);

impl kata_core::clock::WallClock for Ticking {
    fn now_ms(&self) -> i64 {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    }
}

#[test]
fn decks_deleted_together_share_one_time_and_are_listed_by_name() {
    let mut lib = Library::open_in_memory(Box::new(Ticking(T0.into()))).unwrap();
    let decks = ["Alpha", "Beta", "Gamma"].map(|name| lib.create_deck(name, None).unwrap());
    lib.delete_decks(&decks).unwrap();
    let deleted = lib.recently_deleted(T0).unwrap();
    assert_eq!(deleted.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Beta", "Gamma"]);
    assert!(deleted.iter().all(|d| d.at == deleted[0].at), "{deleted:?}");
}

#[test]
fn a_deck_out_of_one_deleted_before_comes_back_alone_from_a_delete_of_both() {
    let (mut lib, clock) = device_at(T0);
    let [top, middle, low] = ["Top", "Middle", "Low"].map(|name| lib.create_deck(name, None).unwrap());
    lib.move_deck(middle, Some(top), None).unwrap();
    lib.move_deck(low, Some(middle), None).unwrap();
    let q = lib.add_card(low, card(CardKind::Basic, "Q")).unwrap();
    lib.delete(EntityRef::Card(q)).unwrap();
    clock.advance(HOUR_MS);
    lib.delete_tree(middle).unwrap();
    // Brings its deck back with it, out of the one still deleted.
    lib.restore_deleted(EntityRef::Card(q)).unwrap();
    assert_eq!(listed(&lib), ["Low", "Top"]);
    assert_eq!(summary(&lib, low).parent, None);
    clock.advance(HOUR_MS);
    lib.delete_decks(&[top, low]).unwrap();
    let deleted = lib.recently_deleted(clock.now_ms()).unwrap();
    let mut found: Vec<_> = deleted.iter().map(|d| (d.name.as_str(), d.decks, d.cards)).collect();
    found.sort_unstable();
    assert_eq!(found, [("Low", 1, 1), ("Middle", 1, 0), ("Top", 1, 0)]);
    lib.restore_deleted(EntityRef::Deck(top)).unwrap();
    assert_eq!(listed(&lib), ["Top"]);
    lib.restore_deleted(EntityRef::Deck(low)).unwrap();
    assert_eq!(listed(&lib), ["Low", "Top"]);
}

#[test]
fn a_collection_deleted_with_its_decks_is_one_delete() {
    let (mut lib, clock) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let work = lib.create_collection("Work").unwrap();
    let [course, topic, old, other] =
        ["Course", "Topic", "Old", "Other"].map(|name| lib.create_deck(name, Some(uni)).unwrap());
    // The topic was made in one collection and is in another, by its parent.
    lib.move_deck(topic, None, Some(work)).unwrap();
    lib.move_deck(topic, Some(course), None).unwrap();
    lib.move_deck(other, None, Some(work)).unwrap();
    lib.set_archived(EntityRef::Deck(old), true).unwrap();
    for deck in [course, topic, old, other] {
        lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    }
    let all = DeleteCounts { decks: 3, cards: 3 };
    assert_eq!(lib.collection_counts(uni).unwrap(), all);
    assert_eq!(lib.delete_collection(uni).unwrap(), all);
    assert_eq!(listed(&lib), ["Other"]);
    let deleted = lib.recently_deleted(T0).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!((deleted[0].what, deleted[0].name.as_str()), (EntityRef::Collection(uni), "Uni"));
    assert_eq!((deleted[0].decks, deleted[0].cards), (3, 3));
    clock.advance(HOUR_MS);
    lib.restore_deleted(EntityRef::Collection(uni)).unwrap();
    assert_eq!(summary(&lib, course).collection, Some(uni));
    assert_eq!((summary(&lib, topic).parent, summary(&lib, topic).collection), (Some(course), Some(uni)));
    assert_eq!(lib.archived().unwrap().len(), 1, "what was archived still is");
    assert_eq!(lib.collection_counts(uni).unwrap(), all);
    assert_eq!(lib.recently_deleted(T0 + HOUR_MS).unwrap(), []);
    assert!(matches!(
        lib.delete_collection(kata_core::ids::CollectionId::new()),
        Err(CoreError::NotFound(_))
    ));
}

#[test]
fn a_deck_brought_back_from_its_collections_delete_leaves_the_rest_as_one() {
    let (mut lib, clock) = device_at(T0);
    let (mut other, other_clock) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let [a, b, inside] = ["A", "B", "Inside"].map(|name| lib.create_deck(name, Some(uni)).unwrap());
    lib.move_deck(inside, Some(a), None).unwrap();
    let kept = lib.add_card(a, card(CardKind::Basic, "Kept")).unwrap();
    lib.add_card(a, card(CardKind::Basic, "Gone")).unwrap();
    lib.add_card(b, card(CardKind::Basic, "Q")).unwrap();
    exchange(&mut lib, &mut other);
    lib.delete_collection(uni).unwrap();
    // A later edit elsewhere brings back a card and its deck.
    other_clock.advance(HOUR_MS);
    other.edit_card(kept, vec![CardField::Front("Kept, edited".into())]).unwrap();
    exchange(&mut lib, &mut other);
    clock.advance(HOUR_MS);
    assert_eq!(listed(&lib), ["A"]);
    let deleted = lib.recently_deleted(T0 + HOUR_MS).unwrap();
    assert_eq!(other.recently_deleted(T0 + HOUR_MS).unwrap(), deleted);
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    // The deck is counted still, as when it is deleted on its own.
    assert_eq!((deleted[0].decks, deleted[0].cards), (3, 2));
    lib.restore_deleted(EntityRef::Collection(uni)).unwrap();
    assert_eq!(listed(&lib), ["A", "Inside", "B"]);
    assert_eq!(lib.collection_counts(uni).unwrap(), DeleteCounts { decks: 3, cards: 3 });
}

#[test]
fn a_collection_deleted_alone_keeps_its_decks_and_takes_back_those_not_moved() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let [stays, moved] = ["Stays", "Moved"].map(|name| lib.create_deck(name, Some(uni)).unwrap());
    lib.delete(EntityRef::Collection(uni)).unwrap();
    assert_eq!(listed(&lib), ["Moved", "Stays"]);
    lib.move_deck(moved, None, None).unwrap();
    lib.restore_deleted(EntityRef::Collection(uni)).unwrap();
    assert_eq!(summary(&lib, stays).collection, Some(uni));
    assert_eq!(summary(&lib, moved).collection, None);
}

#[test]
fn decks_move_to_a_collection_made_for_them_in_one_change() {
    let (mut lib, _) = device_at(T0);
    let a = lib.create_deck("A", None).unwrap();
    let made = lib.move_decks_to_new(&[a], "Languages").unwrap();
    assert_eq!(summary(&lib, a).collection, Some(made));
    assert_eq!(lib.collections().unwrap()[0].name, "Languages");
    let gone = lib.create_deck("Gone", None).unwrap();
    lib.delete_tree(gone).unwrap();
    assert!(matches!(lib.move_decks_to_new(&[a, gone], "Empty"), Err(CoreError::NotFound(_))));
    assert!(matches!(lib.move_decks_to_new(&[], "Empty"), Err(CoreError::InvalidInput(_))));
    assert_eq!(lib.collections().unwrap().len(), 1, "no collection is left behind");
}

#[test]
fn loose_decks_in_use_are_those_with_cards_in_no_collection() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let gone = lib.create_collection("Gone").unwrap();
    let [used, above, _, archived] =
        ["Used", "Above", "Empty", "Archived"].map(|name| lib.create_deck(name, None).unwrap());
    let inside = lib.create_deck("Inside", None).unwrap();
    lib.move_deck(inside, Some(above), None).unwrap();
    let [held, freed] = [("Held", uni), ("Freed", gone)].map(|(n, c)| lib.create_deck(n, Some(c)).unwrap());
    for deck in [used, inside, archived, held, freed] {
        lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    }
    lib.set_archived(EntityRef::Deck(archived), true).unwrap();
    lib.delete(EntityRef::Collection(gone)).unwrap();
    let want = ["Used", "Above", "Archived", "Freed"].map(String::from);
    assert_eq!(lib.loose_decks_in_use().unwrap(), want.into());
}
