// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local commands: each is one transaction that writes one event and applies it.

use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, Op};
use kata_core::ids::{CardId, DeckId};
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{DeckSummary, Library, SCHEMA_VERSION};
use kata_core::version_vector::VersionVector;

const T0: i64 = 1_764_800_000_000;

fn library() -> (Library, ManualClock) {
    let clock = ManualClock::new(T0);
    (Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock)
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

/// The live deck with this id, from `decks()`.
fn deck_summary(lib: &Library, id: DeckId) -> Option<DeckSummary> {
    lib.decks(&Day::utc(0)).unwrap().into_iter().find(|d| d.id == id)
}

#[test]
fn create_and_read_back_deck() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("Rust", None).unwrap();
    assert_eq!(deck_summary(&lib, deck).map(|d| d.name).as_deref(), Some("Rust"));
    lib.set_deck(deck, vec![DeckField::Name("Rust basics".into())]).unwrap();
    assert_eq!(deck_summary(&lib, deck).map(|d| d.name).as_deref(), Some("Rust basics"));
    assert_eq!(deck_summary(&lib, DeckId::new()).map(|d| d.name), None);
}

#[test]
fn add_and_edit_card() {
    let (mut lib, clock) = library();
    let deck = lib.create_deck("Rust", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    clock.advance(1_000);
    lib.edit_card(card, vec![CardField::Back("A2".into()), CardField::Tags(vec!["t".into()])]).unwrap();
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
    assert_eq!(deck_summary(&lib, deck).and_then(|d| d.collection), Some(uni));
    lib.set_deck(deck, vec![DeckField::Collection(None)]).unwrap();
    assert_eq!(deck_summary(&lib, deck).and_then(|d| d.collection), None);
}

#[test]
fn reopen_file_keeps_data_and_writes_under_a_new_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(T0);
    let (device, deck) = {
        let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        (lib.device(), lib.create_deck("Kept", None).unwrap())
    };
    let lib = Library::open(&path, Box::new(clock)).unwrap();
    assert_ne!(lib.device(), device, "each opening writes under its own id");
    assert_eq!(deck_summary(&lib, deck).map(|d| d.name).as_deref(), Some("Kept"));
}

#[test]
fn each_command_writes_one_event_with_increasing_seq() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    lib.edit_card(card, vec![CardField::Front("Q2".into())]).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events.iter().map(|e| e.id.seq).collect::<Vec<_>>(), [1, 2, 3]);
    assert!(events.iter().all(|e| e.id.device == lib.device()));
    assert!(events.windows(2).all(|w| w[0].hlc < w[1].hlc));
    assert!(matches!(events[1].op, Op::SetCard { .. }));
}

#[test]
fn add_cards_is_one_event_per_card() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, (0..5).map(|i| basic(&format!("Q{i}"), "A")).collect()).unwrap();
    assert_eq!(ids.len(), 5);
    assert_eq!(event_count(&lib), 6);
    assert_eq!(lib.card(ids[4]).unwrap().unwrap().front, "Q4");
}

#[test]
fn failed_command_writes_nothing() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let before = event_count(&lib);
    assert!(matches!(lib.add_card(DeckId::new(), basic("Q", "A")), Err(CoreError::NotFound(_))));
    assert!(matches!(lib.edit_card(CardId::new(), vec![]), Err(CoreError::NotFound(_))));
    assert!(matches!(lib.set_deck(DeckId::new(), vec![]), Err(CoreError::NotFound(_))));
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    let mid = event_count(&lib);
    assert!(matches!(lib.edit_card(card, vec![CardField::Deck(DeckId::new())]), Err(CoreError::NotFound(_))));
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
    // As long as a field may be, in two-byte letters.
    let long = "é".repeat(kata_core::event::MAX_FIELD_BYTES / 2);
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
    assert_eq!(deck_summary(&lib, deck).map(|d| d.name).as_deref(), Some(""));
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(ManualClock::new(T0))).unwrap());
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "journal_mode", "DELETE").unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let result = Library::open(&path, Box::new(ManualClock::new(T0)));
    assert!(matches!(
        result,
        Err(CoreError::NewerSchema { found, supported }) if found == SCHEMA_VERSION + 1 && supported == SCHEMA_VERSION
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
    let second = events.iter().find(|e| e.id.device == lib.device()).unwrap();
    assert!(second.hlc > first, "the clock carries over though the writer id is new");
    assert_eq!(second.id.seq, 1);
}

#[test]
fn unchanged_edits_write_nothing() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    let before = event_count(&lib);
    lib.edit_card(card, vec![]).unwrap();
    lib.edit_card(card, vec![CardField::Front("Q".into()), CardField::Tags(vec![]), CardField::Deck(deck)])
        .unwrap();
    lib.set_deck(deck, vec![DeckField::Name("D".into()), DeckField::Collection(None)]).unwrap();
    assert_eq!(event_count(&lib), before);
    lib.edit_card(card, vec![CardField::Front("Q".into()), CardField::Back("B".into())]).unwrap();
    let last = lib.events_since(&VersionVector::default()).unwrap().pop().unwrap();
    assert!(matches!(last.op, Op::SetCard { fields, .. } if fields == [CardField::Back("B".into())]));
}

#[test]
fn command_failing_part_way_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = Library::open(&path, Box::new(ManualClock::new(T0))).unwrap();
    let deck = lib.create_deck("D", None).unwrap();
    let sabotage = rusqlite::Connection::open(&path).unwrap();
    sabotage
        .execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON events WHEN NEW.seq = 3
             BEGIN SELECT RAISE(ABORT, 'injected'); END;",
        )
        .unwrap();
    let cards = vec![basic("1", "A"), basic("2", "A"), basic("3", "A")];
    assert!(lib.add_cards(deck, cards.clone()).is_err());
    assert_eq!(event_count(&lib), 1);
    assert_eq!(deck_summary(&lib, deck).map(|d| (d.total, d.new)), Some((0, 0)));
    sabotage.execute_batch("DROP TRIGGER fail").unwrap();
    lib.add_cards(deck, cards).unwrap();
    let seqs: Vec<u64> =
        lib.events_since(&VersionVector::default()).unwrap().iter().map(|e| e.id.seq).collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
}

#[test]
fn resending_a_deleted_collection_unchanged_is_not_an_error() {
    let (mut lib, _) = library();
    let uni = lib.create_collection("Uni").unwrap();
    let deck = lib.create_deck("D", Some(uni)).unwrap();
    lib.delete(kata_core::event::EntityRef::Collection(uni)).unwrap();
    let before = event_count(&lib);
    lib.set_deck(deck, vec![DeckField::Name("D".into()), DeckField::Collection(Some(uni))]).unwrap();
    assert_eq!(event_count(&lib), before);
}

/// Found by the final review: a second handle on the same file (a command
/// line tool beside the app) kept a stale sequence number and failed for good.
#[test]
fn two_handles_on_one_file_can_both_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut app = Library::open(&path, Box::new(ManualClock::new(T0))).unwrap();
    let mut tool = Library::open(&path, Box::new(ManualClock::new(T0))).unwrap();
    app.create_deck("A", None).unwrap();
    tool.create_deck("B", None).unwrap();
    app.create_deck("C", None).unwrap();
    let names: Vec<String> = app.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.name).collect();
    assert_eq!(names, ["A", "B", "C"]);
    let events = app.events_since(&VersionVector::default()).unwrap();
    assert_eq!(events.len(), 3);
    for (writer, expected) in [(app.device(), vec![1, 2]), (tool.device(), vec![1])] {
        let seqs: Vec<u64> = events.iter().filter(|e| e.id.device == writer).map(|e| e.id.seq).collect();
        assert_eq!(seqs, expected);
    }
}

/// A field too big for any sync file is refused when made, so it never
/// becomes an event that can't sync. The editor and importers keep fields
/// well under this; the refusal is only a backstop.
#[test]
fn a_field_over_the_limit_is_refused() {
    use kata_core::event::MAX_FIELD_BYTES;
    assert_eq!(MAX_FIELD_BYTES, 256 * 1024, "the owner's limit");
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let before = lib.events_since(&VersionVector::default()).unwrap().len();
    let big = "x".repeat(MAX_FIELD_BYTES + 1);
    let refused = lib.add_card(deck, basic(&big, "A"));
    assert!(matches!(refused, Err(CoreError::FieldTooLarge { limit: MAX_FIELD_BYTES })), "{refused:?}");
    assert!(matches!(lib.create_deck(&big, None), Err(CoreError::FieldTooLarge { .. })));
    let card = lib.add_card(deck, basic(&"x".repeat(MAX_FIELD_BYTES), "A")).unwrap();
    // Lists count whole.
    let tags = vec!["y".repeat(MAX_FIELD_BYTES / 2); 3];
    assert!(matches!(lib.edit_card(card, vec![CardField::Tags(tags)]), Err(CoreError::FieldTooLarge { .. })));
    assert_eq!(
        lib.events_since(&VersionVector::default()).unwrap().len(),
        before + 1,
        "only the card at the limit"
    );
}

/// A change too big for any sync file is refused, though each field is
/// within its limit (found by review: 70 copies of one field made a 73 MB
/// event, and empty tags counted as nothing).
#[test]
fn a_change_over_the_limit_is_refused() {
    use kata_core::event::{MAX_CHANGE_BYTES, MAX_FIELD_BYTES};
    let (mut lib, _) = library();
    let deck = lib.create_deck("D", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    let before = event_count(&lib);
    let copies = MAX_CHANGE_BYTES / MAX_FIELD_BYTES + 1;
    // Repeating one field is now refused before its size is weighed.
    let fields = vec![CardField::Front("x".repeat(MAX_FIELD_BYTES)); copies];
    assert!(matches!(lib.edit_card(card, fields), Err(CoreError::InvalidInput(_))));
    assert_eq!(event_count(&lib), before);
    let empties = vec![String::new(); MAX_CHANGE_BYTES / 2];
    assert!(matches!(
        lib.edit_card(card, vec![CardField::Tags(empties)]),
        Err(CoreError::ChangeTooLarge { .. })
    ));
    // Under the byte limit, yet more values than any reader takes (found by
    // review: written, then refused by every other device).
    let many = vec![String::new(); kata_core::untrusted::MAX_VALUES + 1];
    assert!(matches!(
        lib.edit_card(card, vec![CardField::Tags(many)]),
        Err(CoreError::TooManyValues { limit: kata_core::untrusted::MAX_VALUES })
    ));
    assert_eq!(event_count(&lib), before, "an event was written");
    // Nor did the refusals use up a sequence number.
    lib.edit_card(card, vec![CardField::Front("Q2".into())]).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    assert_eq!(events.last().unwrap().id.seq, u64::try_from(before).unwrap() + 1);
}

#[test]
fn collections_sort_by_name_ignoring_case() {
    let (mut lib, _) = library();
    lib.create_collection("Zebra").unwrap();
    lib.create_collection("apple").unwrap();
    let names: Vec<_> = lib.collections().unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["apple", "Zebra"]);
}

/// Accents and capitals are ignored beyond A to Z, so a name sorts with its
/// letters: `Ébène` by `e`, not after `z`.
#[test]
fn names_sort_with_accents_and_capitals_ignored() {
    let (mut lib, _) = library();
    for name in ["zebra", "Ébène", "apple", "Öl"] {
        lib.create_collection(name).unwrap();
        lib.create_deck(name, None).unwrap();
    }
    let collections: Vec<_> = lib.collections().unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(collections, ["apple", "Ébène", "Öl", "zebra"]);
    let decks: Vec<_> = lib.decks(&Day::utc(T0)).unwrap().into_iter().map(|d| d.name).collect();
    assert_eq!(decks, ["apple", "Ébène", "Öl", "zebra"]);
}

#[test]
fn naming_one_field_twice_in_one_edit_is_refused() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("Maths", None).unwrap();
    let card = lib.add_card(deck, basic("Q", "A")).unwrap();
    let err =
        lib.edit_card(card, vec![CardField::Front("a".into()), CardField::Front("b".into())]).unwrap_err();
    assert!(matches!(err, CoreError::InvalidInput(_)), "{err:?}");
    assert_eq!(lib.card(card).unwrap().unwrap().front, "Q");
    let err = lib.set_deck(deck, vec![DeckField::Name("a".into()), DeckField::Name("b".into())]).unwrap_err();
    assert!(matches!(err, CoreError::InvalidInput(_)), "{err:?}");
}

/// A file from a newer Kata with changes still in its write-ahead log (the
/// newer app stopped without folding them in) is refused, and what the newer
/// app wrote is all still there afterwards.
#[test]
fn refusing_a_newer_file_loses_nothing_in_its_log() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.kata");
    let left = dir.path().join("left.kata");
    let newer = rusqlite::Connection::open(&live).unwrap();
    newer.pragma_update(None, "journal_mode", "WAL").unwrap();
    newer.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    newer.execute_batch("CREATE TABLE future (v TEXT); INSERT INTO future VALUES ('kept');").unwrap();
    newer.pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
    // Copied while the newer app holds it open: a file and a log not yet folded in.
    for (from, to) in [("live.kata", "left.kata"), ("live.kata-wal", "left.kata-wal")] {
        std::fs::copy(dir.path().join(from), dir.path().join(to)).unwrap();
    }
    assert!(std::fs::metadata(dir.path().join("left.kata-wal")).unwrap().len() > 0);
    let refused = Library::open(&left, Box::new(ManualClock::new(0)));
    assert!(matches!(refused, Err(CoreError::NewerSchema { .. })), "{:?}", refused.err());
    let after = rusqlite::Connection::open(&left).unwrap();
    let version: u32 = after.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
    assert_eq!(version, SCHEMA_VERSION + 1);
    let kept: String = after.query_row("SELECT v FROM future", [], |r| r.get(0)).unwrap();
    assert_eq!(kept, "kept");
}

#[test]
fn a_cards_last_front_is_read_deleted_or_not() {
    let (mut lib, _) = library();
    let deck = lib.create_deck("Capitals", None).unwrap();
    let card = lib.add_card(deck, basic("France", "Paris")).unwrap();
    assert_eq!(lib.last_front(card).unwrap().as_deref(), Some("France"));
    lib.delete(kata_core::event::EntityRef::Card(card)).unwrap();
    assert!(lib.card_for_edit(card).unwrap().is_none());
    assert_eq!(lib.last_front(card).unwrap().as_deref(), Some("France"), "named still, once deleted");
    assert_eq!(lib.last_front(CardId::new()).unwrap(), None, "never known here");
}

#[test]
fn written_by_counts_a_writers_own_changes_only() {
    let (mut lib, _) = library();
    let device = lib.device();
    assert_eq!(lib.written_by(device).unwrap(), 0);
    let deck = lib.create_deck("Capitals", None).unwrap();
    lib.set_deck(deck, vec![DeckField::Name("Cities".into())]).unwrap();
    assert_eq!(lib.written_by(device).unwrap(), 2);
    // Another session's writer has written nothing here.
    let other = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap().device();
    assert_eq!(lib.written_by(other).unwrap(), 0);
}

#[test]
fn a_new_writer_leaves_the_old_ones_count_where_it_was() {
    let (mut lib, _) = library();
    let old = lib.device();
    let deck = lib.create_deck("Capitals", None).unwrap();
    lib.new_writer();
    let new = lib.device();
    assert_ne!(new, old);
    lib.set_deck(deck, vec![DeckField::Name("Cities".into())]).unwrap();
    lib.add_card(deck, basic("France", "Paris")).unwrap();
    assert_eq!(lib.written_by(old).unwrap(), 1, "the old writer writes nothing more");
    assert_eq!(lib.written_by(new).unwrap(), 2, "the new one numbers from the start");
    // Both are whole in what the library says it holds, for sync to send.
    let held = lib.version_vector().unwrap();
    assert_eq!((held.get(old), held.get(new)), (1, 2));
}

/// Sync is told of each write that commits, and of nothing that fails or
/// only reads.
#[test]
fn each_committed_write_is_told() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut lib, _clock) = library();
    let told = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&told);
    lib.on_write(Box::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    let deck = lib.create_deck("Made-up deck", None).unwrap();
    let id = lib.add_card(deck, basic("Front", "Back")).unwrap();
    assert_eq!(told.load(Ordering::SeqCst), 2);
    // A write checked and made in one transaction is told once, on commit.
    let seen = lib.card_for_edit(id).unwrap().unwrap().seen;
    lib.edit_card_if(id, &seen, vec![CardField::Back("Changed".into())]).unwrap();
    assert_eq!(told.load(Ordering::SeqCst), 3);
    lib.decks(&Day::utc(T0)).unwrap();
    assert!(lib.add_card(DeckId::new(), basic("Q", "A")).is_err());
    assert_eq!(told.load(Ordering::SeqCst), 3, "reads and failures tell nothing");
}
