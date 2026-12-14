// SPDX-License-Identifier: AGPL-3.0-or-later
//! Counts sync keeps between sessions, held in the library.

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::{
    UNDO_V4, UNDO_V5, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13, UNDO_V14,
};
use kata_core::clock::ManualClock;
use kata_core::store::{Library, SCHEMA_VERSION};
use kata_core::version_vector::VersionVector;
use rusqlite::Connection;

const T0: i64 = 1_764_800_000_000;

fn open(path: &Path) -> Library {
    Library::open(path, Box::new(ManualClock::new(T0))).unwrap()
}

fn counts(pairs: &[(&str, u32)]) -> HashMap<String, u32> {
    pairs.iter().map(|&(k, v)| (k.to_owned(), v)).collect()
}

#[test]
fn counts_change_only_where_told_and_are_kept_across_opening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    {
        let mut lib = open(&path);
        assert!(lib.sync_counts().unwrap().is_empty());
        lib.update_sync_counts(&counts(&[("a", 3), ("b", 7), ("d", 2)]), &[]).unwrap();
        lib.update_sync_counts(&counts(&[("b", 8), ("c", 1)]), &["a".to_owned()]).unwrap();
    }
    // `d`, named in neither change, is kept.
    assert_eq!(open(&path).sync_counts().unwrap(), counts(&[("b", 8), ("c", 1), ("d", 2)]));
}

#[test]
fn counts_are_no_events() {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    lib.update_sync_counts(&counts(&[("a", 1)]), &[]).unwrap();
    assert!(lib.events_since(&VersionVector::default()).unwrap().is_empty(), "nothing to sync");
}

#[test]
fn a_version_two_file_gains_the_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(open(&path));
    // What a Phase 2 build left: no counts table, schema version 2.
    Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} {UNDO_V4} DROP TABLE sync_counts; PRAGMA user_version = 2;"
        ))
        .unwrap();
    let mut lib = open(&path);
    lib.update_sync_counts(&counts(&[("a", 2)]), &[]).unwrap();
    assert_eq!(lib.sync_counts().unwrap(), counts(&[("a", 2)]));
    let version: u32 =
        Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
    assert_eq!(version, SCHEMA_VERSION);
}
