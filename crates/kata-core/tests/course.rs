// SPDX-License-Identifier: AGPL-3.0-or-later
//! Course data: a deck's assessment dates, nice-to-learn marks on decks and
//! cards, and the time each card was added.

mod common;

use common::{
    HOUR_MS, T0, UNDO_V5, UNDO_V6, UNDO_V7, UNDO_V8, UNDO_V9, UNDO_V10, UNDO_V11, UNDO_V12, UNDO_V13,
    UNDO_V14, card, device_at, exchange,
};
use kata_core::CoreError;
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField};
use kata_core::ids::{CardId, DeckId};
use kata_core::model::CardKind;
use kata_core::store::{Cell, Library};

fn dates(list: &[&str]) -> DeckField {
    DeckField::Assessments(list.iter().map(|d| (*d).to_owned()).collect())
}

fn assessments(lib: &Library, deck: DeckId) -> Vec<String> {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap().assessments
}

fn deck_nice(lib: &Library, deck: DeckId) -> bool {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap().nice
}

fn card_nice(lib: &Library, id: CardId) -> bool {
    lib.card_for_edit(id).unwrap().unwrap().nice
}

/// A column of one table's row, from the library's full snapshot.
fn column(lib: &Library, table: &str, name: &str, row: usize) -> Cell {
    let snapshot = lib.snapshot().unwrap();
    let table = snapshot.tables.into_iter().find(|t| t.name == table).unwrap();
    let at = table.columns.iter().position(|c| c == name).unwrap_or_else(|| panic!("no column {name}"));
    table.rows[row][at].clone()
}

/// Every prompt row's `nice` and `added`, in key order.
fn prompt_course(lib: &Library) -> Vec<(Cell, Cell)> {
    let snapshot = lib.snapshot().unwrap();
    let table = snapshot.tables.into_iter().find(|t| t.name == "prompts").unwrap();
    let nice = table.columns.iter().position(|c| c == "nice").unwrap();
    let added = table.columns.iter().position(|c| c == "added").unwrap();
    table.rows.iter().map(|r| (r[nice].clone(), r[added].clone())).collect()
}

#[test]
fn assessment_dates_are_kept_sorted() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Course", None).unwrap();
    assert!(assessments(&lib, deck).is_empty(), "none to begin with");
    lib.set_deck(deck, vec![dates(&["2027-03-01", "2026-12-20", "2027-03-01", "2028-02-29"])]).unwrap();
    assert_eq!(assessments(&lib, deck), ["2026-12-20", "2027-03-01", "2028-02-29"]);
    lib.set_deck(deck, vec![dates(&[])]).unwrap();
    assert!(assessments(&lib, deck).is_empty(), "cleared");
}

#[test]
fn a_bad_date_is_refused() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Course", None).unwrap();
    lib.set_deck(deck, vec![dates(&["2026-12-20"])]).unwrap();
    for bad in [
        "2026-02-30",
        "26-1-1",
        "",
        "2027-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-1-01",
        " 2026-12-20",
        "2026-12-20T00",
        "２０２６-12-20",
    ] {
        let refused = lib.set_deck(deck, vec![dates(&["2027-01-01", bad])]);
        assert!(matches!(refused, Err(CoreError::InvalidInput(_))), "{bad:?}: {refused:?}");
    }
    assert_eq!(assessments(&lib, deck), ["2026-12-20"], "nothing was written");
}

/// A date list from elsewhere, sync or import, is kept sorted as one made
/// here is, so the next date is always the first to come. A date that isn't
/// one is dropped rather than refused: refusing would stop the whole batch,
/// and the file it came from, for good.
#[test]
fn assessment_dates_from_elsewhere_are_kept_sorted() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    let mut events = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let device = kata_core::ids::DeviceId::from_uuid(uuid::Uuid::from_u128(0xfeed));
    let from_elsewhere = |seq, list: &[&str]| kata_core::event::Event {
        id: kata_core::ids::EventId { device, seq },
        hlc: kata_core::clock::Hlc {
            wall_ms: T0 + i64::try_from(seq).unwrap() * HOUR_MS,
            counter: 0,
            device,
        },
        op: kata_core::event::Op::SetDeck { id: deck, fields: vec![dates(list)] },
    };
    let (mut b, _) = device_at(T0);
    events.push(from_elsewhere(1, &["2027-03-01", "2026-12-20", "2027-03-01"]));
    b.apply_remote(&events).unwrap();
    assert_eq!(assessments(&b, deck), ["2026-12-20", "2027-03-01"]);
    b.apply_remote(&[from_elsewhere(2, &["2027-04-01", "2027-02-30", "2027-01-05"])]).unwrap();
    assert_eq!(assessments(&b, deck), ["2027-01-05", "2027-04-01"], "the bad date is dropped");
}

/// A bad date list that loses last-write-wins anyway must not stop the
/// changes that come with it.
#[test]
fn a_bad_date_from_elsewhere_never_blocks_the_batch() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    a.set_deck(deck, vec![dates(&["2026-12-20"])]).unwrap();
    let events = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let device = kata_core::ids::DeviceId::from_uuid(uuid::Uuid::from_u128(0xfeed));
    let from_elsewhere = |seq, wall_ms, fields| kata_core::event::Event {
        id: kata_core::ids::EventId { device, seq },
        hlc: kata_core::clock::Hlc { wall_ms, counter: 0, device },
        op: kata_core::event::Op::SetDeck { id: deck, fields },
    };
    let (mut b, _) = device_at(T0);
    b.apply_remote(&events).unwrap();
    // Older than the list here, so it loses whatever it holds.
    let bad = from_elsewhere(1, 1, vec![dates(&["2026-13-01"])]);
    let rename = from_elsewhere(2, T0 + HOUR_MS, vec![DeckField::Name("Renamed".into())]);
    let report = b.apply_remote(&[bad, rename]).unwrap();
    assert_eq!(report.applied, 2);
    assert_eq!(assessments(&b, deck), ["2026-12-20"]);
    let name = b.decks(&Day::utc(T0)).unwrap().into_iter().find(|d| d.id == deck).unwrap().name;
    assert_eq!(name, "Renamed");
}

/// A bad date already stored, from a file written before dates were
/// checked, is dropped on a rebuild rather than failing it.
#[test]
fn a_stored_bad_date_does_not_stop_a_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let deck = {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let deck = lib.create_deck("Course", None).unwrap();
        lib.set_deck(deck, vec![dates(&["2027-01-10", "2026-12-20"])]).unwrap();
        deck
    };
    let changed = rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE events SET body = replace(body, '2026-12-20', '2026-13-01') WHERE instr(body, '2026-12-20')",
            [],
        )
        .unwrap();
    assert_eq!(changed, 1, "one stored list now holds a bad date");
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(assessments(&lib, deck), ["2027-01-10"]);
}

/// A date list from `device` (one change each), `hours` after `T0`.
fn dates_from(device: u128, hours: i64, list: &[&str], deck: DeckId) -> kata_core::event::Event {
    let device = kata_core::ids::DeviceId::from_uuid(uuid::Uuid::from_u128(device));
    kata_core::event::Event {
        id: kata_core::ids::EventId { device, seq: 1 },
        hlc: kata_core::clock::Hlc { wall_ms: T0 + hours * HOUR_MS, counter: 0, device },
        op: kata_core::event::Op::SetDeck { id: deck, fields: vec![dates(list)] },
    }
}

/// A list from elsewhere that names dates but holds no real one is ignored
/// whole, as if it never came: read as an empty list, it would clear the
/// deck's dates on every device. Devices, in either order, and a rebuild agree.
#[test]
fn a_date_list_from_elsewhere_with_no_real_date_is_ignored() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    a.set_deck(deck, vec![dates(&["2026-12-20"])]).unwrap();
    let ours = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let bad = dates_from(0xfeed, 3, &["2026-13-01", "soon"], deck);
    // Older than the bad list, so it would lose to it were that taken in.
    let between = dates_from(0xbeef, 2, &["2027-01-05"], deck);
    let (mut b, _) = device_at(T0);
    b.apply_remote(&ours).unwrap();
    b.apply_remote(std::slice::from_ref(&bad)).unwrap();
    assert_eq!(assessments(&b, deck), ["2026-12-20"], "the dates are left alone");
    b.apply_remote(std::slice::from_ref(&between)).unwrap();
    assert_eq!(assessments(&b, deck), ["2027-01-05"]);
    let (mut c, _) = device_at(T0);
    c.apply_remote(&ours).unwrap();
    c.apply_remote(&[between, bad]).unwrap();
    assert_eq!(assessments(&c, deck), ["2027-01-05"]);
    b.rebuild_projection().unwrap();
    assert_eq!(assessments(&b, deck), ["2027-01-05"], "a rebuild agrees");
}

/// The decks table, row for row, from the library's full snapshot.
fn decks_table(lib: &Library) -> Vec<Vec<Cell>> {
    lib.snapshot().unwrap().tables.into_iter().find(|t| t.name == "decks").unwrap().rows
}

fn deck_names(lib: &Library) -> Vec<String> {
    lib.decks(&Day::utc(T0)).unwrap().into_iter().map(|d| d.name).collect()
}

/// A change from elsewhere whose every field is ignored changes nothing: it
/// neither raises the deck's clock nor brings back a deck deleted before it,
/// on a live apply or a rebuild, and nor does it make a row for a deck never
/// seen.
#[test]
fn a_change_of_only_ignored_fields_brings_nothing_back() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    a.set_deck(deck, vec![dates(&["2026-12-20"])]).unwrap();
    a.delete(kata_core::event::EntityRef::Deck(deck)).unwrap();
    let ours = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    // Stamped after the delete: a real change there would bring the deck back.
    let bad = dates_from(0xfeed, 3, &["2026-13-01", "soon"], deck);
    let (mut b, _) = device_at(T0);
    b.apply_remote(&ours).unwrap();
    let before = decks_table(&b);
    b.apply_remote(std::slice::from_ref(&bad)).unwrap();
    assert_eq!(decks_table(&b), before, "the deck's row is untouched");
    assert!(deck_names(&b).is_empty(), "the deck stays deleted");
    b.rebuild_projection().unwrap();
    assert_eq!(decks_table(&b), before, "a rebuild agrees");
    let (mut fresh, _) = device_at(T0);
    fresh.apply_remote(&[bad]).unwrap();
    assert!(decks_table(&fresh).is_empty(), "no row for a deck never seen");
}

/// A change from elsewhere with some real fields applies those, the ignored
/// ones aside, and so brings back a deck deleted before it as ever.
#[test]
fn a_change_with_a_real_field_still_applies_it() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    a.set_deck(deck, vec![dates(&["2026-12-20"])]).unwrap();
    a.delete(kata_core::event::EntityRef::Deck(deck)).unwrap();
    let ours = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let mut mixed = dates_from(0xfeed, 3, &["soon"], deck);
    mixed.op = kata_core::event::Op::SetDeck {
        id: deck,
        fields: vec![dates(&["soon"]), DeckField::Name("Renamed".into())],
    };
    let (mut b, _) = device_at(T0);
    b.apply_remote(&ours).unwrap();
    b.apply_remote(std::slice::from_ref(&mixed)).unwrap();
    assert_eq!(deck_names(&b), ["Renamed"], "back, renamed");
    assert_eq!(assessments(&b, deck), ["2026-12-20"], "the dates are left alone");
    b.rebuild_projection().unwrap();
    assert_eq!(deck_names(&b), ["Renamed"], "a rebuild agrees");
    assert_eq!(assessments(&b, deck), ["2026-12-20"]);
}

/// An empty list from elsewhere is a real change: it clears the dates.
#[test]
fn an_empty_date_list_from_elsewhere_clears_the_dates() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    a.set_deck(deck, vec![dates(&["2026-12-20"])]).unwrap();
    let ours = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let (mut b, _) = device_at(T0);
    b.apply_remote(&ours).unwrap();
    b.apply_remote(&[dates_from(0xfeed, 1, &[], deck)]).unwrap();
    assert_eq!(assessments(&b, deck), Vec::<String>::new());
    b.rebuild_projection().unwrap();
    assert_eq!(assessments(&b, deck), Vec::<String>::new(), "a rebuild agrees");
}

#[test]
fn the_later_date_list_wins_on_every_device() {
    let (mut a, clock_a) = device_at(T0);
    let (mut b, clock_b) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    exchange(&mut a, &mut b);
    // Both change the dates before they next sync: the later list wins
    // whole, on both, rather than the two merging.
    clock_a.advance(1_000);
    a.set_deck(deck, vec![dates(&["2027-01-10", "2027-02-10"])]).unwrap();
    clock_b.advance(2_000);
    b.set_deck(deck, vec![dates(&["2027-03-10"])]).unwrap();
    exchange(&mut a, &mut b);
    assert_eq!(assessments(&a, deck), ["2027-03-10"]);
    assert_eq!(assessments(&b, deck), ["2027-03-10"]);
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}

/// The phone changes one field offline; the Mac then changes another of the
/// same deck or card. The phone's change is older than the Mac's, yet it is
/// the only change to its field, so it wins that field when it arrives.
#[test]
fn an_older_change_that_arrives_late_still_counts() {
    let (mut mac, mac_clock) = device_at(T0);
    let (mut phone, phone_clock) = device_at(T0);
    let deck = mac.create_deck("Course", None).unwrap();
    let id = mac.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    exchange(&mut mac, &mut phone);
    phone_clock.set(T0 + HOUR_MS);
    phone.set_deck(deck, vec![dates(&["2027-01-10"]), DeckField::Nice(true)]).unwrap();
    phone.edit_card(id, vec![CardField::Nice(true)]).unwrap();
    mac_clock.set(T0 + 2 * HOUR_MS);
    mac.set_deck(deck, vec![DeckField::Name("Renamed".into())]).unwrap();
    mac.edit_card(id, vec![CardField::Back("The Mac's".into())]).unwrap();
    exchange(&mut mac, &mut phone);
    assert_eq!(assessments(&mac, deck), ["2027-01-10"]);
    assert!(deck_nice(&mac, deck), "the deck's mark");
    assert!(card_nice(&mac, id), "the card's mark");
    assert_eq!(mac.snapshot().unwrap(), phone.snapshot().unwrap());
}

#[test]
fn nice_to_learn_is_marked_on_a_deck_or_a_card() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Course", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    assert!(!deck_nice(&lib, deck) && !card_nice(&lib, id), "neither to begin with");
    lib.set_deck(deck, vec![DeckField::Nice(true)]).unwrap();
    assert!(deck_nice(&lib, deck));
    assert!(!card_nice(&lib, id), "the card's own mark stays its own");
    lib.edit_card(id, vec![CardField::Nice(true)]).unwrap();
    assert!(card_nice(&lib, id));
}

/// Today's reads find nice-to-learn prompts by an index on `prompts`, so
/// each prompt carries its card's mark or its deck's, kept in step.
#[test]
fn a_prompt_is_nice_when_its_card_or_its_deck_is() {
    let (mut lib, _) = device_at(T0);
    let marked = lib.create_deck("Marked", None).unwrap();
    let plain = lib.create_deck("Plain", None).unwrap();
    let id = lib.add_card(plain, card(CardKind::Reversed, "Q")).unwrap();
    let nice = |lib: &Library| prompt_course(lib).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
    assert_eq!(nice(&lib), [Cell::Integer(0), Cell::Integer(0)]);
    lib.set_deck(marked, vec![DeckField::Nice(true)]).unwrap();
    lib.edit_card(id, vec![CardField::Deck(marked)]).unwrap();
    assert_eq!(nice(&lib), [Cell::Integer(1), Cell::Integer(1)], "moved into a marked deck");
    lib.set_deck(marked, vec![DeckField::Nice(false)]).unwrap();
    assert_eq!(nice(&lib), [Cell::Integer(0), Cell::Integer(0)], "the deck's mark taken off");
    lib.edit_card(id, vec![CardField::Nice(true)]).unwrap();
    assert_eq!(nice(&lib), [Cell::Integer(1), Cell::Integer(1)], "the card's own mark");
    let before = lib.snapshot().unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), before);
}

#[test]
fn a_cards_added_time_is_its_first_event() {
    let (mut a, clock) = device_at(T0);
    let deck = a.create_deck("Course", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Reversed, "Q")).unwrap();
    clock.advance(HOUR_MS);
    a.edit_card(id, vec![CardField::Back("Later".into())]).unwrap();
    assert_eq!(column(&a, "cards", "added", 0), Cell::Integer(T0), "unchanged by an edit");
    assert_eq!(prompt_course(&a), vec![(Cell::Integer(0), Cell::Integer(T0)); 2], "its prompts carry it");
    let before = a.snapshot().unwrap();
    a.rebuild_projection().unwrap();
    assert_eq!(a.snapshot().unwrap(), before, "the same after a rebuild");
    // The edit can reach another device before the card's first event:
    // the smallest time seen wins whichever comes first.
    let (mut b, _) = device_at(T0);
    let mut events = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    events.reverse();
    for event in &events {
        b.apply_remote(std::slice::from_ref(event)).unwrap();
    }
    assert_eq!(column(&b, "cards", "added", 0), Cell::Integer(T0));
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}

/// A card made on a clock that reads 1970's first millisecond keeps that
/// time against a later edit, in whichever order the two arrive.
#[test]
fn a_card_added_at_wall_time_zero_keeps_its_time() {
    let (mut a, clock) = device_at(0);
    let deck = a.create_deck("Course", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    clock.advance(HOUR_MS);
    a.edit_card(id, vec![CardField::Back("Later".into())]).unwrap();
    let (mut b, _) = device_at(0);
    let mut events = a.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    events.reverse();
    for event in &events {
        b.apply_remote(std::slice::from_ref(event)).unwrap();
    }
    assert_eq!(column(&a, "cards", "added", 0), column(&b, "cards", "added", 0), "either order");
    assert_eq!(prompt_course(&a), prompt_course(&b));
    let Cell::Integer(added) = column(&a, "cards", "added", 0) else { panic!("a time") };
    assert!(added < HOUR_MS, "the card's first change, not its edit: {added}");
    let before = a.snapshot().unwrap();
    a.rebuild_projection().unwrap();
    assert_eq!(a.snapshot().unwrap(), before, "the same after a rebuild");
}

#[test]
fn a_version_6_file_gains_course_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let (deck, id) = {
        let clock = kata_core::clock::ManualClock::new(T0);
        let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        let deck = lib.create_deck("Old", None).unwrap();
        let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
        clock.advance(HOUR_MS);
        lib.edit_card(id, vec![CardField::Back("Later".into())]).unwrap();
        (deck, id)
    };
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} PRAGMA user_version = 6;"
        ))
        .unwrap();
    let mut lib =
        Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0 + 2 * HOUR_MS))).unwrap();
    assert!(assessments(&lib, deck).is_empty() && !deck_nice(&lib, deck) && !card_nice(&lib, id));
    assert_eq!(column(&lib, "cards", "added", 0), Cell::Integer(T0), "worked out from the card's events");
    assert_eq!(prompt_course(&lib), [(Cell::Integer(0), Cell::Integer(T0))]);
    let before = lib.snapshot().unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), before, "as a rebuild works it out");
    lib.set_deck(deck, vec![dates(&["2027-01-10"])]).unwrap();
    assert_eq!(assessments(&lib, deck), ["2027-01-10"]);
}

/// A file from before version 8 works out when each deck last changed as a
/// live apply would: a change from elsewhere of only ignored fields isn't one.
#[test]
fn upgrading_passes_over_a_change_of_only_ignored_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let deck = lib.create_deck("Course", None).unwrap();
        lib.apply_remote(&[dates_from(0xfeed, 3, &["soon"], deck)]).unwrap();
    }
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} PRAGMA user_version = 7;"
        ))
        .unwrap();
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let upgraded = lib.snapshot().unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), upgraded, "as a rebuild works it out");
}

/// A version 8 file whose deck times were stamped by a change of only
/// ignored fields, as builds before that was fixed did, is put right.
#[test]
fn upgrading_a_version_8_file_works_its_times_out_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        let deck = lib.create_deck("Course", None).unwrap();
        lib.apply_remote(&[dates_from(0xfeed, 3, &["soon"], deck)]).unwrap();
    }
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "UPDATE decks SET edited = {}; {UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} PRAGMA user_version = 8;",
            T0 + 3 * HOUR_MS
        ))
        .unwrap();
    let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    let upgraded = lib.snapshot().unwrap();
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), upgraded, "as a rebuild works it out");
}

/// The older files' undo steps still chain: version 7 back to 4.
#[test]
fn the_undo_steps_chain() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap());
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "{UNDO_V14} {UNDO_V13} {UNDO_V12} {UNDO_V11} {UNDO_V10} {UNDO_V9} {UNDO_V8} {UNDO_V7} {UNDO_V6} {UNDO_V5} PRAGMA user_version = 4;"
        ))
        .unwrap();
    drop(Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap());
}
