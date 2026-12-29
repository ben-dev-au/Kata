// SPDX-License-Identifier: AGPL-3.0-or-later
//! A library first made by an early build of schema version 4, which kept no
//! counts on its cards: it says it is up to date, and still has to be mended.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::{AS_EARLY_V4, HOUR_MS, T0, UNDO_V13, UNDO_V14, card};
use kata_core::clock::ManualClock;
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::{BrowseQuery, CardSort, Library, SCHEMA_VERSION, SortKey};
use rusqlite::Connection;

fn open(path: &Path) -> Library {
    Library::open(path, Box::new(ManualClock::new(T0 + HOUR_MS))).unwrap()
}

/// A library of a new card and one answered, then turned into the early
/// layout by `undo`.
fn early(path: &Path, undo: &str) -> (DeckId, CardId) {
    let mut lib = open(path);
    let deck = lib.create_deck("Made up", None).unwrap();
    lib.add_card(deck, card(CardKind::Basic, "new")).unwrap();
    let answered = lib.add_card(deck, card(CardKind::Basic, "answered")).unwrap();
    let prompt = PromptRef { card: answered, key: PromptKey::Front };
    lib.review(prompt, Grade::Good, StudyMode::Flip, 1_000).unwrap();
    drop(lib);
    Connection::open(path).unwrap().execute_batch(undo).unwrap();
    (deck, answered)
}

/// Every table's columns, and every index and trigger as written.
fn layout(path: &Path) -> BTreeSet<String> {
    let conn = Connection::open(path).unwrap();
    let mut read = conn
        .prepare(
            "SELECT m.type || ' ' || m.name || ' ' || IFNULL(c.name || ' ' || c.type || ' ' || IFNULL(c.dflt_value, ''), m.sql)
             FROM sqlite_master m LEFT JOIN pragma_table_info(m.name) c ON m.type = 'table'
             WHERE m.sql IS NOT NULL",
        )
        .unwrap();
    let rows = read.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(|row| row.unwrap().split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}

fn counts(path: &Path) -> Vec<(i64, i64, i64, String)> {
    let conn = Connection::open(path).unwrap();
    let mut read =
        conn.prepare("SELECT asked, reviewed, strong, progress FROM cards ORDER BY front DESC").unwrap();
    let rows = read.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn an_early_library_lists_its_cards_however_sorted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let (deck, answered) = early(&path, AS_EARLY_V4);
    let lib = open(&path);
    let sorts = [SortKey::Added, SortKey::Due, SortKey::Studied, SortKey::Known, SortKey::Question];
    for sort in std::iter::once(None).chain(sorts.map(Some)) {
        let sort = sort.map(|key| CardSort { key, reversed: false });
        let query = BrowseQuery { deck: Some(deck), sort, ..BrowseQuery::default() };
        let page = lib.browse(&query, None, 100).unwrap();
        assert_eq!(page.rows.len(), 2, "{sort:?}");
        let known: Vec<_> = page.rows.iter().filter(|r| r.known.is_some()).map(|r| r.id).collect();
        assert_eq!(known, [answered], "{sort:?}");
    }
}

#[test]
fn an_early_library_ends_laid_out_as_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let new = dir.path().join("new.kata");
    drop(open(&new));
    let before_v13 = format!("{AS_EARLY_V4} {UNDO_V14} {UNDO_V13} PRAGMA user_version = 12;");
    for (name, undo) in [("current.kata", AS_EARLY_V4), ("older.kata", before_v13.as_str())] {
        let path = dir.path().join(name);
        early(&path, undo);
        drop(open(&path));
        assert_eq!(layout(&path), layout(&new), "{name}");
        assert_eq!(counts(&path), [(1, 0, 0, "new".into()), (1, 1, 0, "learning".into())], "{name}");
        let version: u32 =
            Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION, "{name}");
    }
}

#[test]
fn a_mended_library_keeps_its_counts_as_cards_are_studied() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let (deck, answered) = early(&path, AS_EARLY_V4);
    let mut lib = open(&path);
    let third = lib.add_card(deck, card(CardKind::Basic, "a third")).unwrap();
    for id in [answered, third] {
        let prompt = PromptRef { card: id, key: PromptKey::Front };
        lib.review(prompt, Grade::Good, StudyMode::Flip, 1_000).unwrap();
    }
    drop(lib);
    let learning = (1, 1, 0, "learning".to_owned());
    assert_eq!(counts(&path), [(1, 0, 0, "new".into()), learning.clone(), learning]);
}
