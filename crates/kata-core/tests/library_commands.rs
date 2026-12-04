// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local commands: each is one transaction that writes one event and applies it.

use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, DeckField, Op};
use kata_core::ids::{CardId, DeckId};
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

const T0: i64 = 1_764_800_000_000;

fn library() -> (Library, ManualClock) {
    let clock = ManualClock::new(T0);
    (
        Library::open_in_memory(Box::new(clock.clone())).unwrap(),
        clock,
    )
}

fn basic(front: &str, back: &str) -> NewCard {
    NewCard {
        kind: CardKind::Basic,
        front: front.into(),
        back: back.into(),
        extra: String::new(),
        tags: vec![],
    }
}

fn event_count(lib: &Library) -> usize {
    lib.events_since(&VersionVector::default()).unwrap().len()
}

#[test]
fn create_and_read_back_deck() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("Rust", None).unwrap();
    assert_eq!(lib.deck_name(deck).unwrap().as_deref(), Some("Rust"));
    lib.set_deck(deck, vec![DeckField::Name("Rust basics".into())])
        .unwrap();
    assert_eq!(lib.deck_name(deck).unwrap().as_deref(), Some("Rust basics"));
    assert_eq!(lib.deck_name(DeckId::new()).unwrap(), None);
}

#[test]
fn add_and_edit_card() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("Rust", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    clock.advance(1_000);
    lib.edit_card(
        card,
        vec![
            CardField::Back("A2".into()),
            CardField::Tags(vec!["t".into()]),
        ],
    )
    .unwrap();
    let detail = lib.card(card).unwrap().unwrap();
    assert_eq!((detail.front.as_str(), detail.back.as_str()), ("Q", "A2"));
    assert_eq!(detail.tags, ["t"]);
    assert_eq!(detail.deck, deck);
    assert_eq!(detail.kind, CardKind::Basic);
}

#[test]
fn collections_group_decks() {
    let (mut lib, _) = library();
    let uni = lib.create_collection("Uni").unwrap();
    let deck = lib.create_deck("Maths", Some(uni)).unwrap();
    assert_eq!(lib.deck_collection(deck).unwrap(), Some(uni));
    lib.set_deck(deck, vec![DeckField::Collection(None)])
        .unwrap();
    assert_eq!(lib.deck_collection(deck).unwrap(), None);
}

#[test]
fn reopen_file_keeps_data_and_device() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let (device, deck) = {
        let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        (lib.device(), lib.create_deck("Kept", None).unwrap())
    };
    let lib = Library::open(&path, Box::new(clock)).unwrap();
    assert_eq!(lib.device(), device);
    assert_eq!(lib.deck_name(deck).unwrap().as_deref(), Some("Kept"));
}

#[test]
fn each_command_writes_one_event_with_increasing_seq() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    lib.edit_card(card, vec![CardField::Front("Q2".into())])
        .unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(
        events.iter().map(|e| e.id.seq).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(events.iter().all(|e| e.id.device == lib.device()));
    assert!(events.windows(2).all(|w| w[0].hlc < w[1].hlc));
    assert!(matches!(events[1].op, Op::SetCard { .. }));
}

#[test]
fn add_cards_is_one_event_per_card() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib
        .add_cards(deck, (0..5).map(|i| basic(&format!("Q{i}"), "A")).collect())
        .unwrap();
    assert_eq!(ids.len(), 5);
    assert_eq!(event_count(&lib), 6);
    assert_eq!(lib.card(ids[4]).unwrap().unwrap().front, "Q4");
}

#[test]
fn failed_command_writes_nothing() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let before = event_count(&lib);
    assert!(matches!(
        lib.add_card(DeckId::new(), basic("Q", "A")),
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        lib.edit_card(CardId::new(), vec![]),
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        lib.set_deck(DeckId::new(), vec![]),
        Err(CoreError::NotFound(_))
    ));
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    let mid = event_count(&lib);
    assert!(matches!(
        lib.edit_card(card, vec![CardField::Deck(DeckId::new())]),
        Err(CoreError::NotFound(_))
    ));
    assert!(matches!(
        lib.add_cards(deck, vec![basic("ok", ""), basic("ok", "")])
            .and_then(|_| lib.add_card(DeckId::new(), basic("", ""))),
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(event_count(&lib), mid + 2);
    assert_eq!(mid, before + 1);
    let next = lib.add_card(deck, basic("Q", "A")).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(
        events.last().unwrap().id.seq,
        u64::try_from(events.len()).unwrap(),
        "no gap in seq after failures"
    );
    assert!(lib.card(next).unwrap().is_some());
}

#[test]
fn odd_content_round_trips() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("", None).unwrap();
    let long = "é".repeat(500_000);
    let odd = "emoji 🙂, right to left: مرحبا, nul: \0 end".to_string();
    let card = lib
        .add_card(
            deck,
            NewCard {
                kind: CardKind::Basic,
                front: String::new(),
                back: long.clone(),
                extra: odd.clone(),
                tags: vec![odd.clone()],
            },
        )
        .unwrap();
    let detail = lib.card(card).unwrap().unwrap();
    assert_eq!(detail.front, "");
    assert_eq!(detail.back, long);
    assert_eq!(detail.extra, odd);
    assert_eq!(detail.tags, [odd]);
    assert_eq!(lib.deck_name(deck).unwrap().as_deref(), Some(""));
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(ManualClock::new(T0))).unwrap());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "journal_mode", "DELETE").unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let result = Library::open(&path, Box::new(ManualClock::new(T0)));
    assert!(matches!(
        result,
        Err(CoreError::NewerSchema {
            found: 2,
            supported: 1
        })
    ));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn hlc_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let first = {
        let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        lib.create_deck("A", None).unwrap();
        lib.events_since(&VersionVector::default()).unwrap()[0].hlc
    };
    clock.set(T0 - 3_600_000);
    let mut lib = Library::open(&path, Box::new(clock)).unwrap();
    lib.create_deck("B", None).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(events.len(), 2);
    assert!(events[1].hlc > first);
    assert_eq!(events[1].id.seq, 2);
}
