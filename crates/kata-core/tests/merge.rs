// SPDX-License-Identifier: AGPL-3.0-or-later
//! Merging events from other devices.

mod common;

use common::{HOUR_MS, T0, card, device_at, exchange, send};
use kata_core::CoreError;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{DeviceId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::{ApplyReport, Library};
use kata_core::version_vector::VersionVector;

fn all_events(lib: &Library) -> Vec<kata_core::event::Event> {
    lib.events_since(&VersionVector::default()).unwrap()
}

#[test]
fn two_devices_converge_after_exchange() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0 + 7);
    let deck = a.create_deck("Shared", None).unwrap();
    let ids = a.add_cards(deck, vec![card(CardKind::Basic, "1"), card(CardKind::Reversed, "2")]).unwrap();
    a.review(PromptRef { card: ids[1], key: PromptKey::Back }, Grade::Hard, StudyMode::Flip, 900).unwrap();
    let uni = b.create_collection("Uni").unwrap();
    let other = b.create_deck("Other", Some(uni)).unwrap();
    b.add_card(other, card(CardKind::Cloze, "{{c1::x}} {{c2::y}}")).unwrap();
    exchange(&mut a, &mut b);
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
    assert_eq!(a.decks(&Day::utc(0)).unwrap().len(), 2);
    assert_eq!(a.version_vector().unwrap(), b.version_vector().unwrap());
}

#[test]
fn duplicate_delivery_changes_nothing() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    a.review(PromptRef { card: id, key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 0).unwrap();
    let batch = all_events(&a);
    assert_eq!(b.apply_remote(&batch).unwrap(), ApplyReport { applied: 3, duplicates: 0 });
    let before = b.snapshot().unwrap();
    assert_eq!(b.apply_remote(&batch).unwrap(), ApplyReport { applied: 0, duplicates: 3 });
    assert_eq!(b.snapshot().unwrap(), before);
    let doubled: Vec<_> = batch.iter().chain(&batch).cloned().collect();
    let (mut c, _) = device_at(T0);
    assert_eq!(c.apply_remote(&doubled).unwrap(), ApplyReport { applied: 3, duplicates: 3 });
    assert_eq!(c.snapshot().unwrap(), before);
}

#[test]
fn own_events_echoed_back_change_nothing() {
    let (mut a, _) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let before = a.snapshot().unwrap();
    let echo = all_events(&a);
    assert_eq!(a.apply_remote(&echo).unwrap(), ApplyReport { applied: 0, duplicates: 2 });
    assert_eq!(a.snapshot().unwrap(), before);
    let next = a.create_deck("E", None).unwrap();
    assert!(a.is_live(EntityRef::Deck(next)).unwrap());
    assert_eq!(all_events(&a).len(), 3);
}

#[test]
fn out_of_order_delivery_converges() {
    let (mut a, clock) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    clock.advance(1_000);
    a.edit_card(id, vec![CardField::Front("Q2".into())]).unwrap();
    let events = all_events(&a);
    let (mut b, _) = device_at(T0);
    for i in [2, 0, 1] {
        b.apply_remote(&events[i..=i]).unwrap();
        if i == 2 {
            assert_eq!(b.card(id).unwrap(), None, "an edit alone is not a complete card");
            assert!(!b.is_live(EntityRef::Card(id)).unwrap(), "nor a live one");
        }
    }
    assert_eq!(b.snapshot().unwrap(), a.snapshot().unwrap());
    assert_eq!(b.card(id).unwrap().unwrap().front, "Q2");
}

#[test]
fn version_vector_stops_at_gap() {
    let (mut a, _) = device_at(T0);
    for name in ["1", "2", "3"] {
        a.create_deck(name, None).unwrap();
    }
    let events = all_events(&a);
    let (mut b, _) = device_at(T0);
    b.apply_remote(&[events[0].clone(), events[2].clone()]).unwrap();
    let seen = b.version_vector().unwrap();
    assert_eq!(seen.get(a.device()), 1);
    let missing = a.events_since(&seen).unwrap();
    assert_eq!(missing.iter().map(|e| e.id.seq).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(b.apply_remote(&missing).unwrap(), ApplyReport { applied: 1, duplicates: 1 });
    assert_eq!(b.version_vector().unwrap().get(a.device()), 3);
}

#[test]
fn concurrent_edits_to_same_field_pick_higher_hlc() {
    let (mut a, clock_a) = device_at(T0);
    let (mut b, clock_b) = device_at(T0 - HOUR_MS);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    send(&a, &mut b);
    clock_a.advance(60_000);
    clock_b.advance(120_000);
    a.edit_card(id, vec![CardField::Front("from a".into())]).unwrap();
    b.edit_card(id, vec![CardField::Front("from b".into())]).unwrap();
    let last =
        |lib: &Library| all_events(lib).into_iter().filter(|e| e.id.device == lib.device()).last().unwrap();
    let (edit_a, edit_b) = (last(&a), last(&b));
    // B's wall clock is an hour behind, but it saw A's clock when it synced, so
    // its edit is still ordered after A's create. A's edit is a minute later still.
    assert!(edit_b.hlc.wall_ms == T0 && edit_a.hlc > edit_b.hlc);
    exchange(&mut a, &mut b);
    assert_eq!(a.card(id).unwrap().unwrap().front, "from a");
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}

#[test]
fn rebuild_matches_incremental() {
    let (mut a, clock) = device_at(T0);
    let (mut b, _) = device_at(T0);
    let uni = a.create_collection("Uni").unwrap();
    let deck = a.create_deck("D", Some(uni)).unwrap();
    let ids = a
        .add_cards(deck, vec![card(CardKind::Cloze, "{{c1::a}} {{c2::b}}"), card(CardKind::Basic, "gone")])
        .unwrap();
    a.review(
        PromptRef { card: ids[0], key: PromptKey::cloze(2).unwrap() },
        Grade::Again,
        StudyMode::Typed,
        0,
    )
    .unwrap();
    clock.advance(1_000);
    a.edit_card(ids[0], vec![CardField::Front("{{c1::a}}".into()), CardField::Suspended(true)]).unwrap();
    a.delete(EntityRef::Card(ids[1])).unwrap();
    let elsewhere = b.create_deck("B's", None).unwrap();
    b.add_card(elsewhere, card(CardKind::Reversed, "r")).unwrap();
    b.delete(EntityRef::Deck(elsewhere)).unwrap();
    send(&b, &mut a);
    a.delete(EntityRef::Collection(uni)).unwrap();
    let before = a.snapshot().unwrap();
    a.rebuild_projection().unwrap();
    assert_eq!(a.snapshot().unwrap(), before);
}

#[test]
fn failed_batch_leaves_nothing() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0 + HOUR_MS);
    a.create_deck("D", None).unwrap();
    b.create_deck("E", None).unwrap();
    let mut forged = all_events(&b)[0].clone();
    forged.id.seq = 2;
    forged.hlc.device = a.device();
    let before = a.snapshot().unwrap();
    let batch = vec![all_events(&b)[0].clone(), forged];
    assert!(matches!(a.apply_remote(&batch), Err(CoreError::InvalidInput(_))));
    assert_eq!(a.snapshot().unwrap(), before);
    assert_eq!(a.version_vector().unwrap().get(b.device()), 0);
    // The rejected batch moved nothing, including the clock: the next local
    // event is still timed by this device's own wall clock.
    a.create_deck("F", None).unwrap();
    assert_eq!(all_events(&a).last().unwrap().hlc.wall_ms, T0);
}

#[test]
fn far_future_event_is_applied_but_does_not_drag_the_clock() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0 + 365 * 24 * HOUR_MS);
    let future = b.create_deck("From a clock a year ahead", None).unwrap();
    send(&b, &mut a);
    assert!(a.is_live(EntityRef::Deck(future)).unwrap());
    a.create_deck("Now", None).unwrap();
    let mine = all_events(&a).into_iter().filter(|e| e.id.device == a.device()).last().unwrap();
    assert_eq!(mine.hlc.wall_ms, T0);
}

/// Found by the convergence property test: a device that saw an older cloze
/// front kept an inactive, never-reviewed prompt that a device receiving the
/// newer front first never made.
#[test]
fn superseded_cloze_leaves_no_prompt_behind() {
    let (mut a, clock) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    let id = a.add_card(deck, card(CardKind::Cloze, "{{c1::x}}")).unwrap();
    clock.advance(1_000);
    a.edit_card(id, vec![CardField::Front("plain".into())]).unwrap();
    let mut reversed = all_events(&a);
    reversed.reverse();
    let (mut b, _) = device_at(T0);
    for event in reversed {
        b.apply_remote(&[event]).unwrap();
    }
    assert_eq!(b.snapshot().unwrap(), a.snapshot().unwrap());
}

/// Found by review: a device more than an hour slow ignored what it synced
/// for its own clock, so its later edits lost to the edits it had seen.
#[test]
fn slow_device_edits_and_deletes_after_sync_take_effect() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0 - 2 * HOUR_MS);
    let deck = a.create_deck("D", None).unwrap();
    let ids =
        a.add_cards(deck, vec![card(CardKind::Basic, "from a"), card(CardKind::Basic, "doomed")]).unwrap();
    send(&a, &mut b);
    b.edit_card(ids[0], vec![CardField::Front("from b, later".into())]).unwrap();
    b.delete(EntityRef::Card(ids[1])).unwrap();
    exchange(&mut a, &mut b);
    for lib in [&a, &b] {
        assert_eq!(lib.card(ids[0]).unwrap().unwrap().front, "from b, later");
        assert!(!lib.is_live(EntityRef::Card(ids[1])).unwrap());
    }
}

/// Found by review: deleting a deck skipped a card known there only from a
/// move, so the deck came back although it was deleted after all activity.
#[test]
fn deck_delete_includes_card_known_only_from_a_move() {
    let (mut one, clock_one) = device_at(T0);
    let (mut two, clock_two) = device_at(T0);
    let (mut three, clock_three) = device_at(T0);
    let gone = one.create_deck("D", None).unwrap();
    let other = one.create_deck("E", None).unwrap();
    send(&one, &mut two);
    send(&one, &mut three);
    clock_three.advance(1_000);
    let id = three.add_card(other, card(CardKind::Basic, "Q")).unwrap();
    send(&three, &mut two);
    clock_two.advance(2_000);
    two.edit_card(id, vec![CardField::Deck(gone)]).unwrap();
    let only_twos: Vec<_> = all_events(&two).into_iter().filter(|x| x.id.device == two.device()).collect();
    one.apply_remote(&only_twos).unwrap();
    clock_one.advance(10_000);
    one.delete(EntityRef::Deck(gone)).unwrap();
    send(&three, &mut one);
    send(&two, &mut one);
    assert!(!one.is_live(EntityRef::Deck(gone)).unwrap());
    assert!(!one.is_live(EntityRef::Card(id)).unwrap());
}

/// Found by review: a restored backup that then received the original's
/// later changes reused their numbers for its own next change.
#[test]
fn a_restored_backup_never_reuses_a_number() {
    let dir = tempfile::tempdir().unwrap();
    let (path, backup) = (dir.path().join("library.kata"), dir.path().join("backup.kata"));
    let clock = kata_core::clock::ManualClock::new(T0);
    Library::open(&path, Box::new(clock.clone())).unwrap().create_deck("1", None).unwrap();
    std::fs::copy(&path, &backup).unwrap();
    let later = {
        let mut lib = Library::open(&path, Box::new(clock.clone())).unwrap();
        lib.create_deck("2", None).unwrap();
        lib.create_deck("3", None).unwrap();
        all_events(&lib)
    };
    let mut restored = Library::open(&backup, Box::new(clock)).unwrap();
    restored.apply_remote(&later).unwrap();
    restored.create_deck("4", None).unwrap();
    let ids: std::collections::HashSet<_> = all_events(&restored).iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 4);
    assert!(later.iter().all(|e| e.id.device != restored.device()));
}

/// Found by the final review: editing a card last changed by a device with a
/// fast clock pulled this device's clock forward for good, so its later
/// delete of another card beat a genuinely later edit made elsewhere.
#[test]
fn a_fast_clock_does_not_spread_through_an_edit() {
    let day = 24 * HOUR_MS;
    let (mut fast, _) = device_at(T0 + day);
    let (mut mac, mac_clock) = device_at(T0);
    let (mut laptop, laptop_clock) = device_at(T0);
    let deck = mac.create_deck("D", None).unwrap();
    let ids = mac.add_cards(deck, vec![card(CardKind::Basic, "X"), card(CardKind::Basic, "Z")]).unwrap();
    let (x, z) = (ids[0], ids[1]);
    send(&mac, &mut fast);
    send(&mac, &mut laptop);
    fast.edit_card(x, vec![CardField::Back("fast".into())]).unwrap();
    send(&fast, &mut mac);
    mac_clock.advance(30_000);
    mac.edit_card(x, vec![CardField::Back("mac".into())]).unwrap();
    mac_clock.advance(30_000);
    mac.delete(EntityRef::Card(z)).unwrap();
    laptop_clock.advance(300_000);
    laptop.edit_card(z, vec![CardField::Front("fixed".into())]).unwrap();
    exchange(&mut mac, &mut laptop);
    send(&fast, &mut laptop);
    for lib in [&mac, &laptop] {
        assert!(lib.is_live(EntityRef::Card(z)).unwrap(), "the later edit must bring Z back");
        assert_eq!(lib.card(x).unwrap().unwrap().back, "mac", "the edit made after syncing still wins");
    }
}

/// A copied library file (a backup, a new machine, a duplicate) must write as
/// a device of its own. With one stored id, both copies numbered their next
/// change the same, and each skipped the other's as already held.
#[test]
fn a_copied_file_writes_as_its_own_device() {
    let dir = tempfile::tempdir().unwrap();
    let (path, copy) = (dir.path().join("library.kata"), dir.path().join("copy.kata"));
    let clock = kata_core::clock::ManualClock::new(T0);
    Library::open(&path, Box::new(clock.clone())).unwrap().create_deck("before", None).unwrap();
    std::fs::copy(&path, &copy).unwrap();
    let mut original = Library::open(&path, Box::new(clock.clone())).unwrap();
    let mut copied = Library::open(&copy, Box::new(clock)).unwrap();
    original.create_deck("original", None).unwrap();
    copied.create_deck("copy", None).unwrap();
    exchange(&mut original, &mut copied);
    for lib in [&original, &copied] {
        let mut names: Vec<String> = lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.name).collect();
        names.sort();
        assert_eq!(names, ["before", "copy", "original"]);
    }
    assert_eq!(original.snapshot().unwrap(), copied.snapshot().unwrap());
}

#[test]
fn events_between_gives_one_writer_s_held_events_in_a_range() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    for i in 0..5 {
        a.add_card(deck, card(CardKind::Basic, &format!("Q{i}"))).unwrap();
    }
    b.create_deck("Mine", None).unwrap();
    let events = all_events(&a);
    // b holds a's events 1, 2, 4, 5 and 6, and one of its own.
    let held: Vec<_> = events.iter().filter(|e| e.id.seq != 3).cloned().collect();
    b.apply_remote(&held).unwrap();
    let seqs = |first, last| -> Vec<u64> {
        b.events_between(a.device(), first, last, usize::MAX).unwrap().iter().map(|e| e.id.seq).collect()
    };
    assert_eq!(seqs(2, 5), [2, 4, 5]);
    assert_eq!(seqs(3, 3), Vec::<u64>::new());
    assert_eq!(seqs(6, u64::MAX), [6]);
    assert_eq!(b.events_between(DeviceId::random(), 1, 10, usize::MAX).unwrap(), []);
    // At most `limit`, the first ones.
    let first_two: Vec<u64> =
        b.events_between(a.device(), 1, u64::MAX, 2).unwrap().iter().map(|e| e.id.seq).collect();
    assert_eq!(first_two, [1, 2]);
    // A range past the largest number a log can store holds nothing, even
    // beside an event at that number (found by review).
    let mut last = events[0].clone();
    last.id.seq = i64::MAX as u64;
    b.apply_remote(&[last]).unwrap();
    let seqs = |first, last| -> Vec<u64> {
        b.events_between(a.device(), first, last, usize::MAX).unwrap().iter().map(|e| e.id.seq).collect()
    };
    assert_eq!(seqs(i64::MAX as u64 + 1, u64::MAX), Vec::<u64>::new());
    assert_eq!(seqs(i64::MAX as u64, u64::MAX), [i64::MAX as u64]);
    let stored = |first| b.stored_between(a.device(), first, u64::MAX, usize::MAX).unwrap().len();
    assert_eq!((stored(i64::MAX as u64 + 1), stored(i64::MAX as u64)), (0, 1));
}

/// Another device's event is stored as this device writes it, which can be
/// longer than the line it came in (a uuid written without hyphens gains
/// four). One past the line limit once stored is refused, as a file it
/// came in: kept, every export and backup would hold a line import refuses
/// (found by review).
#[test]
fn a_remote_event_too_long_once_stored_is_refused() {
    let (mut a, _) = device_at(T0);
    let (mut b, _) = device_at(T0);
    let deck = a.create_deck("D", None).unwrap();
    a.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let mut big = all_events(&a).pop().unwrap();
    let kata_core::event::Op::SetCard { fields, .. } = &mut big.op else { panic!("not a card") };
    fields.push(CardField::Extra("x".repeat(kata_core::event::MAX_CHANGE_BYTES)));
    assert!(matches!(b.apply_remote(&[big]), Err(kata_core::CoreError::InvalidInput(_))));
    assert_eq!(all_events(&b), []);
}

/// Decision 97: the newest change another writer made, by its own clock,
/// and who made it, leaving out the writers named as this device's own.
#[test]
fn the_newest_change_by_others_is_found() {
    let (mut a, _) = device_at(T0);
    assert_eq!(a.newest_change_by_others(&[a.device()]).unwrap(), None);
    let (mut b, b_clock) = device_at(T0 + 3 * 24 * HOUR_MS);
    b.create_deck("Made-up deck", None).unwrap();
    b_clock.advance(HOUR_MS);
    b.create_deck("Another made-up deck", None).unwrap();
    a.create_deck("Here", None).unwrap();
    send(&b, &mut a);
    let newest = a.newest_change_by_others(&[a.device()]).unwrap().unwrap();
    assert_eq!(newest.device, b.device());
    assert_eq!(newest.wall_ms, T0 + 3 * 24 * HOUR_MS + HOUR_MS);
    assert_eq!(a.newest_change_by_others(&[a.device(), b.device()]).unwrap(), None);
}
