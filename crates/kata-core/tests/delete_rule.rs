// SPDX-License-Identifier: AGPL-3.0-or-later
//! Deleting, and the rule that a later change brings an entity back.

mod common;

use common::{device_at, exchange};
use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef, Op};
use kata_core::ids::DeckId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{DeckSummary, Library};
use kata_core::version_vector::VersionVector;

const T0: i64 = 1_764_800_000_000;

fn library() -> Library {
    Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap()
}

fn basic(front: &str) -> NewCard {
    NewCard {
        kind: CardKind::Basic,
        front: front.into(),
        back: "A".into(),
        extra: String::new(),
        tags: vec![],
    }
}

/// The live deck with this id, from `decks()`.
fn deck_summary(lib: &Library, id: DeckId) -> Option<DeckSummary> {
    lib.decks(&Day::utc(0)).unwrap().into_iter().find(|d| d.id == id)
}

#[test]
fn deleted_card_is_not_live() {
    let mut lib = library();
    let deck = lib.create_deck("D", None).unwrap();
    let card = lib.add_card(deck, basic("Q")).unwrap();
    assert!(lib.is_live(EntityRef::Card(card)).unwrap());
    lib.delete(EntityRef::Card(card)).unwrap();
    assert!(!lib.is_live(EntityRef::Card(card)).unwrap());
    assert_eq!(lib.card(card).unwrap(), None);
    assert!(lib.is_live(EntityRef::Deck(deck)).unwrap());
}

#[test]
fn deck_delete_deletes_its_cards() {
    let mut lib = library();
    let deck = lib.create_deck("D", None).unwrap();
    let other = lib.create_deck("Other", None).unwrap();
    let cards = lib.add_cards(deck, vec![basic("1"), basic("2")]).unwrap();
    let kept = lib.add_card(other, basic("3")).unwrap();
    let before = lib.events_since(&VersionVector::default()).unwrap().len();
    lib.delete(EntityRef::Deck(deck)).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(events.len(), before + 3, "one delete per card plus the deck");
    assert!(events[before..].iter().all(|e| matches!(e.op, Op::Delete { .. })));
    assert!(!lib.is_live(EntityRef::Deck(deck)).unwrap());
    for card in cards {
        assert!(!lib.is_live(EntityRef::Card(card)).unwrap());
    }
    assert!(lib.is_live(EntityRef::Card(kept)).unwrap());
    assert_eq!(deck_summary(&lib, deck).map(|d| d.name), None);
}

#[test]
fn deleted_collection_ungroups_decks() {
    let mut lib = library();
    let uni = lib.create_collection("Uni").unwrap();
    let deck = lib.create_deck("Maths", Some(uni)).unwrap();
    lib.delete(EntityRef::Collection(uni)).unwrap();
    assert!(!lib.is_live(EntityRef::Collection(uni)).unwrap());
    assert!(lib.is_live(EntityRef::Deck(deck)).unwrap());
    assert_eq!(deck_summary(&lib, deck).and_then(|d| d.collection), None);
}

#[test]
fn deleting_what_is_not_there_is_not_found() {
    let mut lib = library();
    let deck = lib.create_deck("D", None).unwrap();
    lib.delete(EntityRef::Deck(deck)).unwrap();
    let before = lib.events_since(&VersionVector::default()).unwrap().len();
    assert!(matches!(lib.delete(EntityRef::Deck(deck)), Err(CoreError::NotFound(_))));
    assert!(matches!(lib.add_card(deck, basic("Q")), Err(CoreError::NotFound(_))));
    assert!(matches!(
        lib.delete(EntityRef::Card(kata_core::ids::CardId::new())),
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(lib.events_since(&VersionVector::default()).unwrap().len(), before);
}

#[test]
fn unknown_entities_are_not_live() {
    let lib = library();
    assert!(!lib.is_live(EntityRef::Deck(kata_core::ids::DeckId::new())).unwrap());
}

#[test]
fn edit_after_delete_revives() {
    let (mut mac, mac_clock) = device_at(T0);
    let (mut phone, phone_clock) = device_at(T0);
    let deck = mac.create_deck("D", None).unwrap();
    let card = mac.add_card(deck, basic("Q")).unwrap();
    exchange(&mut mac, &mut phone);
    mac_clock.set(T0 + 10 * 60_000);
    mac.delete(EntityRef::Card(card)).unwrap();
    phone_clock.set(T0 + 15 * 60_000);
    phone.edit_card(card, vec![CardField::Back("edited".into())]).unwrap();
    exchange(&mut mac, &mut phone);
    for lib in [&mac, &phone] {
        assert_eq!(lib.card(card).unwrap().unwrap().back, "edited");
    }
}

#[test]
fn edit_before_delete_does_not_revive() {
    let (mut mac, mac_clock) = device_at(T0);
    let (mut phone, phone_clock) = device_at(T0);
    let deck = mac.create_deck("D", None).unwrap();
    let card = mac.add_card(deck, basic("Q")).unwrap();
    exchange(&mut mac, &mut phone);
    phone_clock.set(T0 + 10 * 60_000);
    phone.edit_card(card, vec![CardField::Back("edited".into())]).unwrap();
    mac_clock.set(T0 + 15 * 60_000);
    mac.delete(EntityRef::Card(card)).unwrap();
    exchange(&mut mac, &mut phone);
    for lib in [&mac, &phone] {
        assert!(!lib.is_live(EntityRef::Card(card)).unwrap());
    }
}

#[test]
fn card_added_elsewhere_revives_deleted_deck() {
    let (mut mac, mac_clock) = device_at(T0);
    let (mut phone, phone_clock) = device_at(T0);
    let deck = mac.create_deck("D", None).unwrap();
    let old = mac.add_card(deck, basic("old")).unwrap();
    exchange(&mut mac, &mut phone);
    phone_clock.set(T0 + 5 * 60_000);
    let new = phone.add_card(deck, basic("new")).unwrap();
    mac_clock.set(T0 + 10 * 60_000);
    mac.delete(EntityRef::Deck(deck)).unwrap();
    exchange(&mut mac, &mut phone);
    for lib in [&mac, &phone] {
        assert_eq!(deck_summary(lib, deck).map(|d| d.total), Some(1));
        assert!(lib.is_live(EntityRef::Card(new)).unwrap());
        assert!(!lib.is_live(EntityRef::Card(old)).unwrap());
    }
}
