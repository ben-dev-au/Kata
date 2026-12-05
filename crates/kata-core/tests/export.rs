// SPDX-License-Identifier: AGPL-3.0-or-later
//! The open export format: every event, as JSON lines.

mod common;

use std::io::BufReader;

use common::{T0, card, device_at};
use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::event::CardField;
use kata_core::ids::{PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

fn library() -> Library {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Deck", None).unwrap();
    let ids =
        lib.add_cards(deck, (0..5).map(|i| card(CardKind::Basic, &format!("Q {i}"))).collect()).unwrap();
    lib.edit_card(ids[0], vec![CardField::Back("Changed\nover lines".into())]).unwrap();
    lib.review(PromptRef { card: ids[1], key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 800).unwrap();
    lib
}

fn export(lib: &Library) -> Vec<u8> {
    let mut out = Vec::new();
    let n = lib.export(&mut out).unwrap();
    assert_eq!(n, lib.events_since(&VersionVector::default()).unwrap().len() as u64);
    out
}

fn import(path: &std::path::Path, bytes: &[u8]) -> kata_core::Result<Library> {
    Library::import_export(path, Box::new(ManualClock::new(T0)), &mut BufReader::new(bytes))
}

#[test]
fn export_then_import_gives_the_same_library() {
    let lib = library();
    let bytes = export(&lib);
    let dir = tempfile::tempdir().unwrap();
    let copy = import(&dir.path().join("copy.kata"), &bytes).unwrap();
    assert!(copy.snapshot().unwrap() == lib.snapshot().unwrap(), "the import differs");
}

#[test]
fn an_export_is_a_header_then_one_event_a_line() {
    let lib = library();
    let text = String::from_utf8(export(&lib)).unwrap();
    let mut lines = text.lines();
    let header: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(header, serde_json::json!({"kata_export": 1, "events": events.len()}));
    let read: Vec<kata_core::event::Event> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(read, events);
    assert!(text.ends_with('\n'));
}

#[test]
fn import_refuses_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("there.kata");
    std::fs::write(&path, b"mine").unwrap();
    assert!(matches!(import(&path, &export(&library())), Err(CoreError::InvalidInput(_))));
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
}

/// An export cut short, or holding a line that isn't an event, makes no
/// library at all.
#[test]
fn a_damaged_export_is_refused_and_leaves_no_file() {
    let bytes = export(&library());
    let last_line = bytes[..bytes.len() - 1].iter().rposition(|&b| b == b'\n').unwrap() + 1;
    let mut junk = bytes.clone();
    junk.splice(last_line..last_line, b"{\"not\":\"an event\"}\n".iter().copied());
    for damaged in
        [&bytes[..last_line], &bytes[..bytes.len() - 3], &junk[..], b"", b"{\"kata_export\":1,\"events\":0}"]
    {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copy.kata");
        assert!(import(&path, damaged).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "a file was left");
    }
}

#[test]
fn a_newer_export_is_refused() {
    let text =
        String::from_utf8(export(&library())).unwrap().replacen("\"kata_export\":1", "\"kata_export\":2", 1);
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(import(&dir.path().join("x.kata"), text.as_bytes()), Err(CoreError::InvalidInput(_))));
}

#[test]
fn an_empty_library_exports_and_imports() {
    let (lib, _) = device_at(T0);
    let dir = tempfile::tempdir().unwrap();
    let copy = import(&dir.path().join("empty.kata"), &export(&lib)).unwrap();
    assert!(copy.snapshot().unwrap() == lib.snapshot().unwrap(), "the import differs");
}

/// A line holding millions of tiny values is refused before it is parsed,
/// so a planted file can't make an import take gigabytes (found by review:
/// 2 GB for a 64 MB header).
#[test]
fn an_export_with_too_many_values_is_refused_unparsed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lib.kata");
    let padded = format!("{{\"kata_export\":1,\"events\":0,\"pad\":[{}0]}}\n", "0,".repeat(2_000_000));
    let err = import(&path, padded.as_bytes()).err().expect("refused");
    assert!(err.to_string().contains("too many values"), "{err}");
    let long = format!("{{\"kata_export\":1,\"events\":1}}\n\"{}\"\n", "a".repeat(17 * 1024 * 1024));
    let err = import(&path, long.as_bytes()).err().expect("refused");
    assert!(err.to_string().contains("over 16 MB"), "{err}");
    assert!(!path.exists(), "no file is left");
}
