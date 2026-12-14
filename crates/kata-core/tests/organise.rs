// SPDX-License-Identifier: AGPL-3.0-or-later
//! Organising decks: moving, archiving, deleting a whole tree, and
//! Recently deleted (decisions 115 to 118 and 122).

mod common;

use common::{HOUR_MS, T0, UNDO_V9, card, device_at, exchange};
use kata_core::CoreError;
use kata_core::clock::WallClock as _;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::DeckId;
use kata_core::model::CardKind;
use kata_core::scheduler::DAY_MS;
use kata_core::store::{DeleteCounts, Library};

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
        .execute_batch(&format!("{UNDO_V9} PRAGMA user_version = 8;"))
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
