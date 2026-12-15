// SPDX-License-Identifier: AGPL-3.0-or-later
//! Changes to many cards at once, as other apps send them: edits and
//! deletes in one commit each, every tag in use, and the fronts a deck holds.

mod common;

use std::collections::HashSet;

use common::{HOUR_MS, T0, card, device_at};
use kata_core::CoreError;
use kata_core::event::{CardField, DraftNote, EntityRef};
use kata_core::ids::DeckId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;

fn tagged(front: &str, tags: &[&str]) -> NewCard {
    NewCard { tags: tags.iter().map(|&t| t.to_owned()).collect(), ..card(CardKind::Basic, front) }
}

fn events(lib: &Library) -> usize {
    lib.events_since(&kata_core::version_vector::VersionVector::default()).unwrap().len()
}

#[test]
fn editing_many_cards_is_one_commit() {
    let (mut lib, _) = device_at(T0);
    let from = lib.create_deck("From", None).unwrap();
    let to = lib.create_deck("To", None).unwrap();
    let ids =
        lib.add_cards(from, (0..300).map(|n| card(CardKind::Basic, &format!("Q{n}"))).collect()).unwrap();
    let before = lib.version_vector().unwrap();
    lib.edit_cards(ids.iter().map(|&id| (id, vec![CardField::Deck(to)])).collect()).unwrap();
    let written = lib.events_since(&before).unwrap();
    assert_eq!(written.len(), 300, "one event a card");
    assert!(ids.iter().all(|&id| lib.card(id).unwrap().unwrap().deck == to));
}

#[test]
fn editing_many_cards_writes_nothing_when_one_is_gone() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic, "A"), card(CardKind::Basic, "B")]).unwrap();
    lib.delete(EntityRef::Card(ids[1])).unwrap();
    let before = events(&lib);
    let edits = ids.iter().map(|&id| (id, vec![CardField::Tags(vec!["x".into()])])).collect();
    assert!(matches!(lib.edit_cards(edits), Err(CoreError::NotFound(_))));
    assert_eq!(events(&lib), before, "nothing written");
}

#[test]
fn deleting_many_cards_is_one_entry_that_restores_together() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, (0..3).map(|n| card(CardKind::Basic, &format!("Q{n}"))).collect()).unwrap();
    lib.delete_cards(&ids[..2]).unwrap();
    assert!(!lib.is_live(EntityRef::Card(ids[0])).unwrap());
    assert!(lib.is_live(EntityRef::Card(ids[2])).unwrap());
    let deleted = lib.recently_deleted(T0 + HOUR_MS).unwrap();
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!(deleted[0].cards, 2);
    lib.restore_deleted(deleted[0].what).unwrap();
    assert!(ids.iter().all(|&id| lib.is_live(EntityRef::Card(id)).unwrap()));
}

#[test]
fn deleting_a_card_already_gone_deletes_nothing() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic, "A"), card(CardKind::Basic, "B")]).unwrap();
    lib.delete(EntityRef::Card(ids[1])).unwrap();
    assert!(matches!(lib.delete_cards(&ids), Err(CoreError::NotFound(_))));
    assert!(lib.is_live(EntityRef::Card(ids[0])).unwrap());
}

#[test]
fn tags_lists_each_in_use_once() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib
        .add_cards(
            deck,
            vec![tagged("A", &["verbs", "week_1"]), tagged("B", &["verbs"]), tagged("C", &["gone"])],
        )
        .unwrap();
    lib.delete(EntityRef::Card(ids[2])).unwrap();
    assert_eq!(lib.tags().unwrap(), ["verbs", "week_1"]);
}

#[test]
fn fronts_in_a_deck_and_the_decks_inside_it() {
    let (mut lib, _) = device_at(T0);
    let top = lib.create_deck("Top", None).unwrap();
    let inner = lib.create_deck("Inner", None).unwrap();
    lib.move_deck(inner, Some(top), None).unwrap();
    let other = lib.create_deck("Other", None).unwrap();
    lib.add_cards(top, vec![card(CardKind::Basic, "top")]).unwrap();
    lib.add_cards(inner, vec![card(CardKind::Basic, "inner")]).unwrap();
    lib.add_cards(other, vec![card(CardKind::Basic, "other")]).unwrap();
    let note = DraftNote { by: "a tool".into(), source: None, passage: None };
    lib.add_cards_as(top, vec![(card(CardKind::Basic, "draft"), vec![])], Some(&note)).unwrap();
    let gone = lib.add_cards(other, vec![card(CardKind::Basic, "gone")]).unwrap();
    lib.delete(EntityRef::Card(gone[0])).unwrap();
    let set = |fronts: &[&str]| fronts.iter().map(|&f| f.to_owned()).collect::<HashSet<_>>();
    let asked: Vec<String> = ["top", "inner", "other", "draft", "gone", "absent"].map(str::to_owned).to_vec();
    assert_eq!(lib.fronts_taken(Some(top), false, &asked).unwrap(), set(&["top", "draft"]));
    assert_eq!(lib.fronts_taken(Some(top), true, &asked).unwrap(), set(&["top", "inner", "draft"]));
    assert_eq!(lib.fronts_taken(None, false, &asked).unwrap(), set(&["top", "inner", "other", "draft"]));
    assert_eq!(lib.fronts_taken(Some(DeckId::new()), true, &asked).unwrap(), set(&[]));
    assert_eq!(lib.fronts_taken(None, false, &[]).unwrap(), set(&[]));
}

#[test]
fn fronts_taken_answers_for_more_fronts_than_one_query_holds() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Many", None).unwrap();
    let fronts: Vec<String> = (0..1_200).map(|i| format!("front {i}")).collect();
    lib.add_cards(deck, fronts.iter().step_by(2).map(|f| card(CardKind::Basic, f)).collect()).unwrap();
    let taken = lib.fronts_taken(None, false, &fronts).unwrap();
    assert_eq!(taken.len(), 600);
    assert!(taken.contains("front 1198") && !taken.contains("front 1199"));
}
