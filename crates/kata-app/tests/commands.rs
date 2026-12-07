// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands and the library opening, without Tauri: pure functions
//! over a `Library`, and the open step's verdict on a file.

use kata_app::commands::{self, BrowseInput, CommandError, NameProblem};
use kata_app::state::{OpenFailure, open_library};
use kata_core::clock::ManualClock;
use kata_core::event::EntityRef;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{BrowseQuery, CardState, Library};

const T0: i64 = 1_764_800_000_000;
const HOUR_MS: i64 = 3_600_000;

fn library() -> Library {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let collection = lib.create_collection("Languages").unwrap();
    let deck = lib.create_deck("Spanish", Some(collection)).unwrap();
    lib.create_deck("Rust", None).unwrap();
    let cards = (0..3)
        .map(|i| NewCard {
            kind: CardKind::Basic,
            front: format!("Q {i}"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, cards).unwrap();
    lib
}

#[test]
fn decks_match_the_library() {
    let lib = library();
    assert_eq!(commands::decks(&lib, T0 - HOUR_MS).unwrap(), lib.decks(T0 - HOUR_MS).unwrap());
    assert_eq!(commands::collections(&lib).unwrap(), lib.collections().unwrap());
    let json = serde_json::to_value(commands::decks(&lib, T0).unwrap()).unwrap();
    assert!(json[0]["id"].is_string(), "ids cross as strings: {json}");
    assert!(json[0]["reviewedToday"].is_number(), "names cross in camelCase: {json}");
}

#[test]
fn a_bad_id_is_an_error() {
    for text in ["", "x", "not-a-uuid", "../../etc/passwd", "00000000-0000-0000-0000-00000000000g"] {
        assert!(matches!(commands::deck_id(text), Err(CommandError::BadId { .. })), "{text}");
    }
    let id = library().decks(0).unwrap()[0].id;
    assert_eq!(commands::deck_id(&id.to_string()).unwrap(), id);
    // One id has one spelling.
    for other in [id.to_string().to_uppercase(), format!("{{{id}}}"), id.to_string().replace('-', "")] {
        assert!(matches!(commands::deck_id(&other), Err(CommandError::BadId { .. })), "{other}");
    }
}

#[test]
fn app_info_names_the_versions() {
    let info = commands::app_info();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(info.render_version, kata_render::RENDER_VERSION);
    assert_eq!(info.schema_version, kata_core::store::SCHEMA_VERSION);
}

#[test]
fn a_newer_library_shows_the_error_and_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(ManualClock::new(T0))).unwrap());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", kata_core::store::SCHEMA_VERSION + 1).unwrap();
    conn.pragma_update(None, "journal_mode", "DELETE").unwrap();
    drop(conn);
    let before = std::fs::read(&path).unwrap();
    let failed = open_library(&path).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Newer);
    assert_eq!(failed.folder, dir.path().display().to_string());
    assert_eq!(std::fs::read(&path).unwrap(), before, "not rewritten");
}

#[test]
fn a_locked_library_shows_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(ManualClock::new(T0))).unwrap());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "locking_mode", "EXCLUSIVE").unwrap();
    conn.execute_batch("BEGIN EXCLUSIVE; CREATE TABLE held (x); ").unwrap();
    let failed = open_library(&path).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Locked);
    conn.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn a_damaged_library_shows_the_error_and_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    std::fs::write(&path, b"this is not a database, just some bytes that go on for a while").unwrap();
    let failed = open_library(&path).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Damaged);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"this is not a database, just some bytes that go on for a while"
    );
}

#[test]
fn a_missing_folder_is_a_disk_error() {
    let dir = tempfile::tempdir().unwrap();
    let failed = open_library(&dir.path().join("gone/library.kata")).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Disk);
}

fn deck_named(lib: &Library, name: &str) -> kata_core::store::DeckSummary {
    lib.decks(0).unwrap().into_iter().find(|d| d.name == name).unwrap()
}

fn all_cards() -> BrowseInput {
    BrowseInput { text: String::new(), state: None, deck: None }
}

#[test]
fn each_new_command_matches_the_library() {
    let mut lib = library();
    let query = BrowseInput { text: "q".into(), state: Some(CardState::New), deck: None };
    let page = commands::browse(&lib, query.clone(), None, 2).unwrap();
    let core = BrowseQuery { text: "q".into(), state: Some(CardState::New), deck: None };
    assert_eq!(page, lib.browse(&core, None, 2).unwrap());
    let rest = commands::browse(&lib, query.clone(), page.next.as_deref(), 2).unwrap();
    assert_eq!((rest.rows.len(), rest.next), (1, None));
    // The same page read by row number, with the count.
    let at = commands::browse_at(&lib, query, 2, 2).unwrap();
    assert_eq!(at, lib.browse_at(&core, 2, 2).unwrap());
    assert_eq!((at.rows, at.total), (rest.rows, page.total));
    let rust_deck = deck_named(&lib, "Rust").id;
    let other = NewCard {
        kind: CardKind::Basic,
        front: "Other".into(),
        back: "B".into(),
        extra: String::new(),
        tags: vec![],
    };
    lib.add_cards(rust_deck, vec![other]).unwrap();
    let spanish = deck_named(&lib, "Spanish").id;
    let in_deck = BrowseInput { deck: Some(spanish.to_string()), ..all_cards() };
    assert_eq!(commands::browse(&lib, in_deck, None, 10).unwrap().total, Some(3));

    let row = &page.rows[0];
    let view = commands::card(&lib, &row.id.to_string()).unwrap().unwrap();
    let detail = lib.card(row.id).unwrap().unwrap();
    assert_eq!(
        (&view.front_html, &view.back_html, &view.extra_html, view.kind, view.deck, view.state),
        (&detail.front_html, &detail.back_html, &detail.extra_html, detail.kind, detail.deck, CardState::New)
    );
    let json = serde_json::to_value(&view).unwrap();
    assert!(json["frontHtml"].is_string() && json["state"] == "new", "{json}");
    lib.delete(EntityRef::Card(row.id)).unwrap();
    assert_eq!(commands::card(&lib, &row.id.to_string()).unwrap(), None);

    let deck = commands::create_deck(&mut lib, "  Kanji  ", None).unwrap();
    assert_eq!(deck_named(&lib, "Kanji").id.to_string(), deck);
    let collection = commands::create_collection(&mut lib, "Japanese").unwrap();
    assert_eq!(lib.collections().unwrap().iter().filter(|c| c.id.to_string() == collection).count(), 1);
    commands::move_deck(&mut lib, &deck, Some(&collection)).unwrap();
    commands::rename_deck(&mut lib, &deck, "Kana").unwrap();
    let kana = deck_named(&lib, "Kana");
    assert_eq!(
        (kana.id.to_string(), kana.collection.map(|c| c.to_string())),
        (deck.clone(), Some(collection.clone()))
    );
    commands::move_deck(&mut lib, &deck, None).unwrap();
    assert_eq!(deck_named(&lib, "Kana").collection, None);
    let filed = commands::create_deck(&mut lib, "Kanji 2", Some(&collection)).unwrap();
    assert_eq!(deck_named(&lib, "Kanji 2").collection.map(|c| c.to_string()), Some(collection));
    assert_eq!(deck_named(&lib, "Kanji 2").id.to_string(), filed);
}

#[test]
fn bad_ids_cursors_and_days_are_errors() {
    let mut lib = library();
    let deck = deck_named(&lib, "Rust").id.to_string();
    let bad_id = |r: Result<_, CommandError>| matches!(r, Err(CommandError::BadId { .. }));
    assert!(bad_id(commands::card(&lib, "x").map(|_| ())));
    assert!(bad_id(commands::rename_deck(&mut lib, "x", "Name")));
    assert!(bad_id(commands::move_deck(&mut lib, "x", None)));
    assert!(bad_id(commands::move_deck(&mut lib, &deck, Some("x"))));
    assert!(bad_id(commands::create_deck(&mut lib, "Name", Some("x")).map(|_| ())));
    assert!(bad_id(
        commands::browse(&lib, BrowseInput { deck: Some("x".into()), ..all_cards() }, None, 10).map(|_| ())
    ));

    let bad_input = |r: Result<_, CommandError>| matches!(r, Err(CommandError::BadInput { .. }));
    assert!(bad_input(commands::browse(&lib, all_cards(), Some("garbage"), 10).map(|_| ())));
    for limit in [0, 501] {
        assert!(bad_input(commands::browse(&lib, all_cards(), None, limit).map(|_| ())), "{limit}");
        assert!(bad_input(commands::browse_at(&lib, all_cards(), 0, limit).map(|_| ())), "{limit}");
    }
    assert!(bad_id(
        commands::browse_at(&lib, BrowseInput { deck: Some("x".into()), ..all_cards() }, 0, 10).map(|_| ())
    ));
    for day in [T0 - 36 * HOUR_MS - 1, T0 + 36 * HOUR_MS + 1, i64::MIN, i64::MAX] {
        assert!(bad_input(commands::decks(&lib, day).map(|_| ())), "{day}");
    }
    for day in [T0 - 36 * HOUR_MS, T0 + 36 * HOUR_MS] {
        assert!(commands::decks(&lib, day).is_ok(), "{day}");
    }
    let json = serde_json::to_value(commands::decks(&lib, i64::MIN).unwrap_err()).unwrap();
    assert_eq!(json["kind"], "badInput", "{json}");
}

#[test]
fn names_are_checked() {
    let mut lib = library();
    let deck = deck_named(&lib, "Rust").id.to_string();
    let long = "x".repeat(121);
    let cases = [
        ("", NameProblem::Empty),
        ("   ", NameProblem::Empty),
        (long.as_str(), NameProblem::Long),
        ("a\tb", NameProblem::Control),
        ("a\nb", NameProblem::Control),
        ("a\u{202E}b", NameProblem::Control),
    ];
    for (name, reason) in cases {
        let refused = |r: Result<(), CommandError>| r == Err(CommandError::BadName { reason });
        assert!(refused(commands::create_deck(&mut lib, name, None).map(|_| ())), "{name:?}");
        assert!(refused(commands::create_collection(&mut lib, name).map(|_| ())), "{name:?}");
        assert!(refused(commands::rename_deck(&mut lib, &deck, name)), "{name:?}");
    }
    let json = serde_json::to_value(CommandError::BadName { reason: NameProblem::Long }).unwrap();
    assert_eq!(json, serde_json::json!({ "kind": "badName", "reason": "long" }));
    // At the limit, counted in characters, and trimmed first.
    let accented = "é".repeat(120);
    commands::create_deck(&mut lib, &format!(" {accented} "), None).unwrap();
    deck_named(&lib, &accented);
    commands::rename_deck(&mut lib, &deck, "  עברית ודברים  ").unwrap();
    deck_named(&lib, "עברית ודברים");
}

#[test]
fn two_decks_may_share_a_name() {
    let mut lib = library();
    let one = commands::create_deck(&mut lib, "Same", None).unwrap();
    let two = commands::create_deck(&mut lib, "Same", None).unwrap();
    assert_ne!(one, two);
    let same: Vec<String> =
        lib.decks(0).unwrap().into_iter().filter(|d| d.name == "Same").map(|d| d.id.to_string()).collect();
    assert_eq!(same.len(), 2);
}
