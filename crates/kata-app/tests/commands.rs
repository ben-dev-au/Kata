// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands and the library opening, without Tauri: pure functions
//! over a `Library`, and the open step's verdict on a file.

use kata_app::commands::{self, CommandError};
use kata_app::state::{OpenFailure, open_library};
use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;

const T0: i64 = 1_764_800_000_000;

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
    assert_eq!(commands::decks(&lib).unwrap(), lib.decks(0).unwrap());
    assert_eq!(commands::collections(&lib).unwrap(), lib.collections().unwrap());
    let json = serde_json::to_value(commands::decks(&lib).unwrap()).unwrap();
    assert!(json[0]["id"].is_string(), "ids cross as strings: {json}");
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
