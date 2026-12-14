// SPDX-License-Identifier: AGPL-3.0-or-later
//! Decks inside decks: each deck's worked-out parent, collection and
//! hiding (decisions 115, 116 and 118), however the changes arrive.

mod common;

use common::{T0, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13, UNDO_V14, device_at, exchange};
use kata_core::event::{CollectionField, DeckField, EntityRef};
use kata_core::ids::DeckId;
use kata_core::model::CardKind;
use kata_core::store::{Cell, Library};

/// A deck's stored column, from the library's full snapshot.
fn deck_column(lib: &Library, deck: DeckId, name: &str) -> Cell {
    let snapshot = lib.snapshot().unwrap();
    let table = snapshot.tables.into_iter().find(|t| t.name == "decks").unwrap();
    let id = table.columns.iter().position(|c| c == "id").unwrap();
    let at = table.columns.iter().position(|c| c == name).unwrap_or_else(|| panic!("no column {name}"));
    let row = table
        .rows
        .iter()
        .find(|r| r[id] == Cell::Blob(deck.as_uuid().as_bytes().to_vec()))
        .expect("the deck's row");
    row[at].clone()
}

fn blob(id: uuid::Uuid) -> Cell {
    Cell::Blob(id.as_bytes().to_vec())
}

fn tree_parent(lib: &Library, deck: DeckId) -> Cell {
    deck_column(lib, deck, "tree_parent")
}

fn hidden(lib: &Library, deck: DeckId) -> bool {
    deck_column(lib, deck, "hidden") == Cell::Integer(1)
}

/// Whether any of the deck's prompts can be studied now.
fn studyable(lib: &Library, deck: DeckId) -> bool {
    let snapshot = lib.snapshot().unwrap();
    let table = snapshot.tables.into_iter().find(|t| t.name == "prompts").unwrap();
    let of = table.columns.iter().position(|c| c == "deck").unwrap();
    let ok = table.columns.iter().position(|c| c == "studyable").unwrap();
    let rows: Vec<_> = table.rows.iter().filter(|r| r[of] == blob(deck.as_uuid())).collect();
    assert!(!rows.is_empty(), "the deck has prompts");
    rows.iter().any(|r| r[ok] == Cell::Integer(1))
}

fn inside(lib: &mut Library, deck: DeckId, parent: DeckId) {
    lib.set_deck(deck, vec![DeckField::Parent(Some(parent))]).unwrap();
}

#[test]
fn a_deck_takes_its_top_deck_s_collection() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let work = lib.create_collection("Work").unwrap();
    let biology = lib.create_deck("Biology", Some(uni)).unwrap();
    let week = lib.create_deck("Week 1", Some(work)).unwrap();
    let cells = lib.create_deck("Cells", None).unwrap();
    inside(&mut lib, week, biology);
    inside(&mut lib, cells, week);
    for deck in [biology, week, cells] {
        assert_eq!(deck_column(&lib, deck, "tree_collection"), blob(uni.as_uuid()));
    }
    assert_eq!(tree_parent(&lib, cells), blob(week.as_uuid()));
    // Its own collection field stays as written, for when it's at the top again.
    assert_eq!(deck_column(&lib, week, "collection"), blob(work.as_uuid()));
    // Moving the top deck takes everything inside along.
    lib.set_deck(biology, vec![DeckField::Collection(Some(work))]).unwrap();
    assert_eq!(deck_column(&lib, cells, "tree_collection"), blob(work.as_uuid()));
}

#[test]
fn a_loop_puts_the_last_moved_deck_at_the_top() {
    let (mut phone, phone_clock) = device_at(T0);
    let (mut mac, mac_clock) = device_at(T0);
    let biology = phone.create_deck("Biology", None).unwrap();
    let statistics = phone.create_deck("Statistics", None).unwrap();
    exchange(&mut phone, &mut mac);
    // Offline, each puts one inside the other; the Mac moves later.
    phone_clock.advance(1_000);
    inside(&mut phone, biology, statistics);
    mac_clock.advance(2_000);
    inside(&mut mac, statistics, biology);
    exchange(&mut phone, &mut mac);
    for lib in [&phone, &mac] {
        assert_eq!(tree_parent(lib, statistics), Cell::Null, "the deck moved last sits at the top");
        assert_eq!(tree_parent(lib, biology), blob(statistics.as_uuid()));
        // Its parent field keeps what was written.
        assert_eq!(deck_column(lib, statistics, "parent"), blob(biology.as_uuid()));
    }
    for column in ["tree_parent", "tree_collection", "path_key", "hidden"] {
        for deck in [biology, statistics] {
            assert_eq!(deck_column(&phone, deck, column), deck_column(&mac, deck, column), "{column}");
        }
    }
}

#[test]
fn archiving_a_parent_hides_everything_under_it() {
    let (mut lib, _) = device_at(T0);
    let biology = lib.create_deck("Biology", None).unwrap();
    let week = lib.create_deck("Week 1", None).unwrap();
    let cells = lib.create_deck("Cells", None).unwrap();
    inside(&mut lib, week, biology);
    inside(&mut lib, cells, week);
    lib.add_card(cells, common::card(CardKind::Basic, "Q")).unwrap();
    assert!(studyable(&lib, cells));
    lib.set_deck(biology, vec![DeckField::Archived(true)]).unwrap();
    for deck in [biology, week, cells] {
        assert!(hidden(&lib, deck));
    }
    assert!(!studyable(&lib, cells), "a hidden deck's prompts aren't offered");
    // Only the archived deck carries the flag.
    assert_eq!(deck_column(&lib, cells, "archived"), Cell::Integer(0));
    lib.set_deck(biology, vec![DeckField::Archived(false)]).unwrap();
    assert!(!hidden(&lib, cells));
    assert!(studyable(&lib, cells));
}

#[test]
fn archiving_a_collection_hides_its_decks() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let biology = lib.create_deck("Biology", Some(uni)).unwrap();
    let week = lib.create_deck("Week 1", None).unwrap();
    inside(&mut lib, week, biology);
    lib.add_card(week, common::card(CardKind::Basic, "Q")).unwrap();
    lib.set_collection(uni, vec![CollectionField::Archived(true)]).unwrap();
    assert!(hidden(&lib, biology) && hidden(&lib, week));
    assert!(!studyable(&lib, week));
    lib.set_collection(uni, vec![CollectionField::Archived(false)]).unwrap();
    assert!(!hidden(&lib, week));
    assert!(studyable(&lib, week));
}

#[test]
fn moving_out_of_an_archived_parent_shows_the_deck_again() {
    let (mut lib, _) = device_at(T0);
    let old = lib.create_deck("Old", None).unwrap();
    let topic = lib.create_deck("Topic", None).unwrap();
    lib.add_card(topic, common::card(CardKind::Basic, "Q")).unwrap();
    lib.set_deck(old, vec![DeckField::Archived(true)]).unwrap();
    inside(&mut lib, topic, old);
    assert!(hidden(&lib, topic), "moving into an archived deck hides it");
    lib.set_deck(topic, vec![DeckField::Parent(None)]).unwrap();
    assert!(!hidden(&lib, topic));
    assert!(studyable(&lib, topic));
}

#[test]
fn a_deck_whose_parent_is_gone_sits_at_the_top() {
    let (mut lib, _) = device_at(T0);
    let uni = lib.create_collection("Uni").unwrap();
    let biology = lib.create_deck("Biology", Some(uni)).unwrap();
    let week = lib.create_deck("Week 1", None).unwrap();
    inside(&mut lib, week, biology);
    lib.delete(EntityRef::Deck(biology)).unwrap();
    assert_eq!(tree_parent(&lib, week), Cell::Null);
    // At the top, its own collection field counts.
    assert_eq!(deck_column(&lib, week, "tree_collection"), Cell::Null);
}

#[test]
fn a_chain_ten_thousand_deep_settles() {
    let (mut lib, _) = device_at(T0);
    let decks: Vec<DeckId> = (0..10_000).map(|i| lib.create_deck(&format!("D{i}"), None).unwrap()).collect();
    for pair in decks.windows(2) {
        inside(&mut lib, pair[1], pair[0]);
    }
    let last = *decks.last().unwrap();
    lib.add_card(last, common::card(CardKind::Basic, "Q")).unwrap();
    lib.set_deck(decks[0], vec![DeckField::Archived(true)]).unwrap();
    assert!(hidden(&lib, last));
    assert!(!studyable(&lib, last));
    // A loop through the whole chain settles too.
    inside(&mut lib, decks[0], last);
    assert_eq!(tree_parent(&lib, decks[0]), Cell::Null, "the deck moved last sits at the top");
    assert_eq!(tree_parent(&lib, last), blob(decks[9_998].as_uuid()));
}

#[test]
fn tree_order_puts_a_deck_before_what_is_inside_it_then_its_next_sibling() {
    let (mut lib, _) = device_at(T0);
    let a = lib.create_deck("anatomy", None).unwrap();
    let a_kid = lib.create_deck("zoo", None).unwrap();
    let ab = lib.create_deck("Anatomy B", None).unwrap();
    let b = lib.create_deck("Biology", None).unwrap();
    inside(&mut lib, a_kid, a);
    let key = |d| match deck_column(&lib, d, "path_key") {
        Cell::Blob(bytes) => bytes,
        other => panic!("{other:?}"),
    };
    // Names compare without case; what's inside comes before the next name.
    assert!(key(a) < key(a_kid));
    assert!(key(a_kid) < key(ab));
    assert!(key(ab) < key(b));
}

/// A file from before decks went inside decks gets each deck's place worked
/// out on opening, exactly as a rebuild works it out.
#[test]
fn a_version_7_file_works_out_its_tree() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let (biology, anatomy) = {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let biology = lib.create_deck("Biology", None).unwrap();
        let anatomy = lib.create_deck("anatomy", None).unwrap();
        lib.add_card(biology, common::card(CardKind::Basic, "Q")).unwrap();
        (biology, anatomy)
    };
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} PRAGMA user_version = 7;"
        ))
        .unwrap();
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let key = |deck| match deck_column(&lib, deck, "path_key") {
        Cell::Blob(b) => b,
        other => panic!("a key, not {other:?}"),
    };
    assert!(key(anatomy) < key(biology), "tree order, case ignored");
    assert_eq!(tree_parent(&lib, biology), Cell::Null);
    let before = lib.snapshot().unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), before, "as a rebuild works it out");
}

/// Tree order folds names as the deck list always has: marks dropped and
/// case ignored, so `Ébène` sorts by `e`, not after `Zoo`.
#[test]
fn tree_order_folds_marks_and_case_as_the_deck_list_did() {
    let (mut lib, _) = device_at(T0);
    let decks = ["Zoo", "Ébène", "eau"].map(|name| lib.create_deck(name, None).unwrap());
    let key = |deck| match deck_column(&lib, deck, "path_key") {
        Cell::Blob(b) => b,
        other => panic!("a key, not {other:?}"),
    };
    let [zoo, ebene, eau] = decks;
    assert!(key(eau) < key(ebene) && key(ebene) < key(zoo));
}

/// Past the depth where tree-order keys reach their size limit, each deck
/// still comes before the decks inside it, whatever their ids.
#[test]
fn very_deep_decks_still_come_before_what_they_hold() {
    let (mut lib, _) = device_at(T0);
    // Made deepest first, so each deck's id sorts before its parent's.
    let mut chain: Vec<DeckId> = (0..15)
        .rev()
        .map(|level| lib.create_deck(&format!("{level:02}{}", "n".repeat(62)), None).unwrap())
        .collect();
    chain.reverse();
    for pair in chain.windows(2) {
        lib.move_deck(pair[1], Some(pair[0]), None).unwrap();
    }
    let listed: Vec<DeckId> =
        lib.decks(&kata_core::day::Day::utc(T0)).unwrap().into_iter().map(|d| d.id).collect();
    assert_eq!(listed, chain);
}
