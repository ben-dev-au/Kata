// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading Anki packages: the made-up fixtures, modern and legacy, and
//! hostile files that must be refused or contained.

mod common;

use std::collections::BTreeMap;

use common::{
    Entry, LEGACY_SCHEMA, basic_package, entries, fixture, legacy_with, numbered, read, read_bytes,
    with_media_list, write, zeros_zstd, zip,
};
use kata_import::{ImportError, Limits, Package, PackageFiles, SourceState, anki};

fn grades(p: &Package, only_review_kinds: bool) -> BTreeMap<u8, usize> {
    let mut out = BTreeMap::new();
    for r in p.reviews.iter().filter(|r| !only_review_kinds || r.kind == 1 || r.kind == 2) {
        *out.entry(r.grade).or_insert(0) += 1;
    }
    out
}

fn check_the_fixture(p: &Package) {
    assert_eq!((p.notes.len(), p.cards.len(), p.reviews.len()), (281, 487, 1_774));
    let sizes: BTreeMap<&str, u64> = p.media.iter().map(|(name, m)| (name.as_str(), m.size)).collect();
    assert_eq!(
        sizes,
        BTreeMap::from([
            ("gracias.mp3", 383),
            ("heart-diagram.png", 2_935),
            ("hola.mp3", 403),
            ("paste-cell-wall.png", 3_159)
        ])
    );
    let mut paths: Vec<Vec<String>> = p.decks.values().cloned().collect();
    paths.sort();
    let want: Vec<Vec<String>> = [
        &["Default"][..],
        &["Medicine"],
        &["Medicine", "Anatomy"],
        &["Medicine", "Pharmacology"],
        &["Medicine", "Pharmacology", "Antibiotics"],
        &["Programming"],
        &["Programming", "Python"],
        &["Programming", "Rust"],
        &["Programming", "SQL"],
        &["Spanish"],
    ]
    .iter()
    .map(|p| p.iter().map(ToString::to_string).collect())
    .collect();
    assert_eq!(paths, want);
    let suspended = p.cards.iter().filter(|c| c.suspended).count();
    let review = p.cards.iter().filter(|c| !c.suspended && c.state == SourceState::Review).count();
    let new = p.cards.iter().filter(|c| !c.suspended && c.state == SourceState::New).count();
    assert_eq!((review, new, suspended), (336, 137, 14));
    assert_eq!(grades(p, false), BTreeMap::from([(1, 215), (2, 176), (3, 1_243), (4, 140)]));
    assert_eq!(grades(p, true), BTreeMap::from([(1, 176), (2, 136), (3, 1_001), (4, 111)]));
    // Every card's note and deck is one the package has, and every note's type.
    let notes: std::collections::HashSet<i64> = p.notes.iter().map(|n| n.id).collect();
    assert!(p.cards.iter().all(|c| notes.contains(&c.note) && p.decks.contains_key(&c.deck)));
    assert!(p.notes.iter().all(|n| p.types.contains_key(&n.mid)));
    assert_eq!(p.skipped, vec![]);
}

#[test]
fn the_modern_fixture_reads() {
    let p = read("sample-modern.apkg");
    check_the_fixture(&p);
    assert_eq!(p.name, "sample-modern");
}

#[test]
fn the_legacy_fixture_reads_the_same() {
    let modern = read("sample-modern.apkg");
    let legacy = read("sample-legacy.apkg");
    check_the_fixture(&legacy);
    let types = |p: &Package| -> Vec<(String, Vec<String>, bool, usize)> {
        p.types.values().map(|t| (t.name.clone(), t.fields.clone(), t.cloze, t.templates.len())).collect()
    };
    assert_eq!(types(&legacy), types(&modern));
    let first = |p: &Package| p.notes.iter().min_by_key(|n| n.id).map(|n| (n.fields.clone(), n.tags.clone()));
    assert_eq!(first(&legacy), first(&modern));
}

#[test]
fn media_is_read_by_its_entry_and_unpacked() {
    let p = read("sample-modern.apkg");
    let mut files = PackageFiles::open(&fixture("sample-modern.apkg"), &Limits::DEFAULT).unwrap();
    let png = files.media(&p.media["heart-diagram.png"].entry, 20 * 1024 * 1024).unwrap().unwrap();
    assert_eq!(png.len(), 2_935);
    assert!(png.starts_with(b"\x89PNG"));
}

#[test]
fn a_header_that_lies_is_refused() {
    // The zip header says 1 KB; the collection unpacks to 20 MB.
    let mut lying = Entry::deflated("collection.anki2", vec![0; 20 * 1024 * 1024]);
    lying.says = Some(1024);
    let err = read_bytes(&zip(&[lying]), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. } | ImportError::Damaged(_)), "{err:?}");
    // A zstd frame that says 1 KB and holds 20 MB, in a stored entry: the
    // stated size is never trusted, so the ratio cap stops it.
    let frame = zeros_zstd(20 * 1024 * 1024, Some(1024));
    let err = read_bytes(&zip(&[Entry::stored("collection.anki21b", frame)]), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
}

#[test]
fn a_file_that_isnt_a_package_says_so() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    assert!(matches!(read_bytes(&png, &Limits::DEFAULT), Err(ImportError::NotAPackage)));
    let no_collection = zip(&[Entry::stored("notes.txt", b"hello".to_vec())]);
    assert!(matches!(read_bytes(&no_collection, &Limits::DEFAULT), Err(ImportError::NotAPackage)));
    assert_eq!(ImportError::NotAPackage.to_string(), "This file isn't an Anki package.");
}

#[test]
fn a_damaged_collection_is_refused() {
    let mut files = entries(&fixture("sample-legacy.apkg"));
    let (_, db) = files.iter_mut().find(|(name, _)| name == "collection.anki21").unwrap();
    // Past the 100-byte header: scramble the second page, where tables start.
    for b in &mut db[4096..8192] {
        *b = !*b;
    }
    let rebuilt: Vec<Entry> = files.into_iter().map(|(name, data)| Entry::stored(&name, data)).collect();
    let err = read_bytes(&zip(&rebuilt), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::Damaged(_)), "{err:?}");
    // Bytes that aren't SQLite at all.
    let junk = zip(&[Entry::stored("collection.anki2", vec![7; 10_000])]);
    assert!(matches!(read_bytes(&junk, &Limits::DEFAULT), Err(ImportError::Damaged(_))));
}

#[test]
fn a_media_name_never_names_a_place() {
    let mut files = entries(&fixture("sample-legacy.apkg"));
    let (_, media) = files.iter_mut().find(|(name, _)| name == "media").unwrap();
    *media = br#"{"0": "../../x", "../../y": "z.png", "1": "/etc/passwd"}"#.to_vec();
    let rebuilt: Vec<Entry> = files.into_iter().map(|(name, data)| Entry::stored(&name, data)).collect();
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "made-up.apkg", &zip(&rebuilt));
    let scratch = dir.path().join("a/b/scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let p = anki::read(&path, &Limits::DEFAULT, &scratch).unwrap();
    // Names are only names: each is found by its numbered entry.
    assert_eq!(p.media["../../x"].entry, "0");
    assert_eq!(p.media["/etc/passwd"].entry, "1");
    // An entry that isn't a number is never looked up.
    assert!(!p.media.contains_key("z.png"));
    // Nothing was written but the scratch collection.
    let written: Vec<String> = walk(dir.path());
    assert_eq!(written, vec!["a/b/scratch/collection.sqlite".to_string(), "made-up.apkg".to_string()]);
}

fn walk(root: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                out.push(e.path().strip_prefix(root).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    out.sort();
    out
}

#[test]
fn too_many_notes_is_refused() {
    let scratch = tempfile::tempdir().unwrap();
    let limits = Limits { notes: 100, ..Limits::DEFAULT };
    let err = anki::read(&fixture("sample-modern.apkg"), &limits, scratch.path()).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { what: "too many notes" }), "{err:?}");
    assert_eq!(err.to_string(), "This file is bigger than Kata can import (too many notes).");
}

#[test]
fn too_many_answers_is_refused() {
    let scratch = tempfile::tempdir().unwrap();
    let limits = Limits { reviews: 1_000, ..Limits::DEFAULT };
    let err = anki::read(&fixture("sample-legacy.apkg"), &limits, scratch.path()).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { what: "too many answers" }), "{err:?}");
}

#[test]
fn a_view_in_place_of_a_table_is_refused() {
    let bytes = legacy_with(|c| {
        c.execute_batch(&LEGACY_SCHEMA.replace(
            "CREATE TABLE notes (id integer primary key, guid text, mid integer, mod integer, tags text, flds text);",
            "CREATE VIEW notes AS SELECT 1 AS id, 'g' AS guid, 7 AS mid, 0 AS mod, '' AS tags, 'a' AS flds;",
        ))
        .unwrap();
    });
    let err = read_bytes(&bytes, &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::Damaged(_)), "{err:?}");
}

#[test]
fn a_note_over_the_field_limit_is_skipped_and_listed() {
    let scratch = tempfile::tempdir().unwrap();
    let limits = Limits { field_bytes: 500, ..Limits::DEFAULT };
    let p = anki::read(&fixture("sample-modern.apkg"), &limits, scratch.path()).unwrap();
    assert_eq!(p.notes.len(), 280);
    assert_eq!(p.skipped.len(), 1);
    assert!(p.skipped[0].bytes > 500);
    assert!(!p.notes.iter().any(|n| n.id == p.skipped[0].id));
}

#[test]
fn a_small_made_up_collection_reads() {
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute_batch(
            "INSERT INTO notes VALUES (100, 'g1', 7, 5, ' maths  algebra ', 'two plus two' || char(31) || 'four');
             INSERT INTO cards VALUES (200, 100, 1, 0, 2, -1);
             INSERT INTO revlog VALUES (1700000000000, 200, 3, 5000000000, 1);
             INSERT INTO revlog VALUES (1700000001000, 200, 0, 0, 4);",
        )
        .unwrap();
    });
    let p = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    let n = &p.notes[0];
    assert_eq!((n.id, n.guid.as_str(), n.mid, n.modified_s), (100, "g1", 7, 5));
    assert_eq!(n.fields, vec!["two plus two", "four"]);
    assert_eq!(n.tags, vec!["maths", "algebra"]);
    let c = &p.cards[0];
    assert_eq!(
        (c.id, c.note, c.deck, c.ord, c.state, c.suspended),
        (200, 100, 1, 0, SourceState::Review, true)
    );
    // The manual reschedule (no grade) is left out; a long time is clamped.
    assert_eq!(p.reviews.len(), 1);
    let r = &p.reviews[0];
    assert_eq!((r.card, r.at_ms, r.grade, r.duration_ms, r.kind), (200, 1_700_000_000_000, 3, u32::MAX, 1));
    assert_eq!(p.types[&7].fields, vec!["Front", "Back"]);
    assert_eq!(p.types[&7].templates[0].front, "{{Front}}");
    assert_eq!(p.decks[&1], vec!["Default"]);
}

#[test]
fn a_package_holding_only_ankis_update_note_says_so() {
    // Newer Anki writes this stand-in for older versions; the cards are elsewhere.
    let stub = entries(&fixture("sample-modern.apkg"))
        .into_iter()
        .find(|(name, _)| name == "collection.anki2")
        .unwrap()
        .1;
    let err = read_bytes(&zip(&[Entry::stored("collection.anki2", stub)]), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::Unsupported(_)), "{err:?}");
    assert!(err.to_string().contains("export it again"), "{err}");
}

#[test]
fn a_legacy_media_list_with_leading_whitespace_reads() {
    let list = b" \r\n\t{\"0\": \"cat.png\"}".to_vec();
    let bytes = with_media_list(&basic_package(&numbered(1)), list, vec![Entry::stored("0", vec![1, 2, 3])]);
    let p = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    assert_eq!(p.media["cat.png"].entry, "0");
}

#[test]
fn a_truncated_media_record_is_damage() {
    // The outer record is whole; the name inside it claims 16 bytes and has 3.
    let list = [&[0x0a, 5, 0x0a, 0x10][..], b"cat"].concat();
    let bytes = with_media_list(&basic_package(&numbered(1)), list, vec![Entry::stored("0", vec![1])]);
    let err = read_bytes(&bytes, &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::Damaged(_)), "{err:?}");
}

#[test]
fn a_truncated_template_setting_is_damage() {
    // The modern fixture's collection, unpacked, stands in for its own zstd entry.
    let dir = tempfile::tempdir().unwrap();
    anki::read(&fixture("sample-modern.apkg"), &Limits::DEFAULT, dir.path()).unwrap();
    let db = dir.path().join("collection.sqlite");
    let package =
        |db: &std::path::Path| zip(&[Entry::stored("collection.anki21b", std::fs::read(db).unwrap())]);
    assert!(read_bytes(&package(&db), &Limits::DEFAULT).is_ok());
    let c = rusqlite::Connection::open(&db).unwrap();
    c.create_collation("unicase", |a: &str, b: &str| a.to_lowercase().cmp(&b.to_lowercase())).unwrap();
    // A front of 5 bytes, cut off after 1.
    c.execute("UPDATE templates SET config = x'0a0561'", []).unwrap();
    drop(c);
    let err = read_bytes(&package(&db), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::Damaged(_)), "{err:?}");
}

#[test]
fn failed_media_reads_count_towards_the_package_total() {
    // Five entries that each unpack past their cap, then a good one.
    let mut all: Vec<Entry> =
        (0..5).map(|i| Entry::stored(&i.to_string(), zeros_zstd(2 << 20, None))).collect();
    all.push(Entry::stored("9", vec![7; 2 << 20]));
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "bombs.apkg", &zip(&all));
    let limits = Limits { unpacked_bytes: 3 << 20, ..Limits::DEFAULT };
    let mut files = PackageFiles::open(&path, &limits).unwrap();
    for i in 0..5 {
        let err = files.media(&i.to_string(), 20 << 20).unwrap_err();
        assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
    }
    // More than 5 MB has been unpacked, past the 3 MB the package may.
    let err = files.media("9", 20 << 20).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
}

#[test]
fn a_deck_whose_only_note_quotes_the_update_message_imports() {
    let quoted =
        [("Anki says: please update to the latest Anki".to_string(), "The export is newer".to_string())];
    assert_eq!(read_bytes(&basic_package(&quoted), &Limits::DEFAULT).unwrap().notes.len(), 1);
    let answered =
        [("Please update to the latest Anki version".to_string(), "Then export again".to_string())];
    assert_eq!(read_bytes(&basic_package(&answered), &Limits::DEFAULT).unwrap().notes.len(), 1);
}

#[test]
fn a_card_in_a_filtered_deck_comes_from_its_home_deck() {
    let bytes = legacy_with(|c| {
        c.execute_batch(&LEGACY_SCHEMA.replace(
            "CREATE TABLE cards (id integer primary key, nid integer, did integer, ord integer, type integer, queue integer);",
            "CREATE TABLE cards (id integer primary key, nid integer, did integer, ord integer, type integer, queue integer, odid integer);",
        ))
        .unwrap();
        // Card 200 is in a filtered deck (5) for now; its home is deck 1.
        c.execute_batch(
            "INSERT INTO notes VALUES (100, 'g1', 7, 5, '', 'a' || char(31) || 'b');
             INSERT INTO notes VALUES (101, 'g2', 7, 5, '', 'c' || char(31) || 'd');
             INSERT INTO cards VALUES (200, 100, 5, 0, 2, 2, 1);
             INSERT INTO cards VALUES (201, 101, 1, 0, 2, 2, 0);",
        )
        .unwrap();
    });
    let p = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    let decks: Vec<(i64, i64)> = p.cards.iter().map(|c| (c.id, c.deck)).collect();
    assert_eq!(decks, vec![(200, 1), (201, 1)]);
}

#[test]
fn tags_count_towards_the_text_limit() {
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        for i in 0..30 {
            c.execute(
                "INSERT INTO notes VALUES (?1, ?2, 7, 5, ?3, 'a' || char(31) || 'b')",
                rusqlite::params![100 + i, format!("g{i}"), "t".repeat(400_000)],
            )
            .unwrap();
        }
    });
    let limits = Limits { text_bytes: 5_000_000, ..Limits::DEFAULT };
    let err = read_bytes(&bytes, &limits).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
    // A note whose tags alone pass the field limit is skipped and listed.
    let limits = Limits { field_bytes: 100_000, ..Limits::DEFAULT };
    let p = read_bytes(&bytes, &limits).unwrap();
    assert_eq!((p.notes.len(), p.skipped.len()), (0, 30));
}

#[test]
fn a_deck_nested_too_deep_sits_at_the_deepest_level() {
    let levels: Vec<String> = (1..=40).map(|i| format!("l{i}")).collect();
    let name = levels.join("::");
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute("UPDATE col SET decks = ?1", [format!("{{\"1\": {{\"id\": 1, \"name\": \"{name}\"}}}}")])
            .unwrap();
    });
    let p = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    let path = &p.decks[&1];
    let max = kata_core::MAX_DECK_LEVELS;
    assert_eq!(path.len(), max);
    assert_eq!(path[..max - 1], levels[..max - 1]);
    assert_eq!(path[max - 1], "l40");
}

#[test]
fn a_note_with_no_tags_or_guid_written_is_still_read() {
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute_batch(
            "INSERT INTO notes VALUES (10, 'g1', 7, 5, NULL, 'front' || char(31) || 'back');
             INSERT INTO notes VALUES (11, NULL, 7, 5, '', 'two' || char(31) || 'sides');
             INSERT INTO cards VALUES (20, 10, 1, 0, 0, 0);
             INSERT INTO cards VALUES (21, 11, 1, 0, 0, 0);",
        )
        .unwrap();
    });
    let package = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    // Each note is read, or else listed as skipped: never lost unsaid.
    assert_eq!(package.notes.len() + package.skipped.len(), 2, "{:?}", package.skipped);
    assert_eq!(package.notes[0].fields, ["front", "back"]);
}
