// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images no card uses (decision 72): listed with their size, and removed
//! here only when asked, each still unused at that moment.

mod common;

use std::path::Path;

use common::{T0, card};
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, EntityRef};
use kata_core::model::CardKind;
use kata_core::store::{KEPT_DAYS, Library, UnusedMedia};

const DAY_MS: i64 = 24 * 3_600_000;

fn open(dir: &Path, clock: &ManualClock) -> Library {
    Library::open(&dir.join("library.kata"), Box::new(clock.clone())).unwrap()
}

/// A made-up GIF of `n` bytes after its header, so each is its own file.
fn gif(n: usize) -> Vec<u8> {
    let mut bytes = b"GIF89a".to_vec();
    bytes.extend(std::iter::repeat_n(7, n));
    bytes
}

fn names(unused: &[UnusedMedia]) -> Vec<&str> {
    unused.iter().map(|u| u.name.as_str()).collect()
}

/// `media/<name>` as stored in card text, without the folder.
fn bare(path: &str) -> &str {
    path.trim_start_matches("media/")
}

#[test]
fn an_image_no_card_uses_is_listed_with_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let used = lib.add_media(&gif(10)).unwrap();
    let unused = lib.add_media(&gif(500)).unwrap();
    let text = lib.add_text(&"long ".repeat(2_000)).unwrap();
    lib.add_card(deck, card(CardKind::Basic, &format!("![]({used})"))).unwrap();
    let found = lib.unused_media().unwrap();
    assert_eq!(names(&found), {
        let mut want = vec![bare(&unused), bare(&text)];
        want.sort_unstable();
        want
    });
    let gif = found.iter().find(|u| u.name == bare(&unused)).unwrap();
    assert_eq!(gif.bytes, 506);
}

#[test]
fn an_image_named_in_any_field_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let paths: Vec<String> = (0..4).map(|n| lib.add_media(&gif(n + 1)).unwrap()).collect();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    lib.edit_card(
        id,
        vec![CardField::Back(format!("![]({})", paths[0])), CardField::Extra(format!("![]({})", paths[1]))],
    )
    .unwrap();
    let choices = lib.add_card(deck, card(CardKind::MultipleChoice, "Pick")).unwrap();
    lib.edit_card(choices, vec![CardField::Choices(vec![format!("![]({})", paths[2]), "B".into()])]).unwrap();
    assert_eq!(names(&lib.unused_media().unwrap()), [bare(&paths[3])]);
}

#[test]
fn remove_frees_only_unused_images() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let used = lib.add_media(&gif(10)).unwrap();
    let unused = lib.add_media(&gif(20)).unwrap();
    lib.add_card(deck, card(CardKind::Basic, &format!("![]({used})"))).unwrap();
    let freed = lib.remove_media(&[bare(&used).to_owned(), bare(&unused).to_owned()]).unwrap();
    assert_eq!(freed, 26, "only the unused one");
    assert!(lib.media_path(bare(&used)).is_some());
    assert!(lib.media_path(bare(&unused)).is_none());
    assert_eq!(lib.unused_media().unwrap(), []);
}

/// Removing waits for another program's write: a card it adds naming the
/// image can't land between the check and the delete.
#[test]
fn remove_waits_for_another_programs_write() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let image = lib.add_media(&gif(10)).unwrap();
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(lib.remove_media(&[bare(&image).to_owned()]).is_err(), "busy while the other writes");
    assert!(lib.media_path(bare(&image)).is_some(), "nothing removed");
    other.execute_batch("ROLLBACK").unwrap();
}

/// A removal is recorded before the file goes, so one whose record can't
/// be written leaves the file, and sync never misses a removal.
#[test]
fn a_removal_that_cant_be_recorded_leaves_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let image = lib.add_media(&gif(10)).unwrap();
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON media_unused_since BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    assert!(lib.remove_media(&[bare(&image).to_owned()]).is_err());
    assert!(lib.media_path(bare(&image)).is_some(), "still here, to remove again");
}

#[test]
fn remove_never_touches_a_name_that_isnt_a_stored_files() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    std::fs::write(dir.path().join("library.kata.keep"), b"x").unwrap();
    let freed = lib.remove_media(&["../library.kata".into(), "../library.kata.keep".into()]).unwrap();
    assert_eq!(freed, 0);
    assert!(dir.path().join("library.kata").exists());
    assert!(dir.path().join("library.kata.keep").exists());
}

#[test]
fn an_image_a_recently_deleted_card_names_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let path = lib.add_media(&gif(10)).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, &format!("![]({path})"))).unwrap();
    lib.delete(EntityRef::Card(id)).unwrap();
    clock.set(T0 + (KEPT_DAYS - 1) * DAY_MS);
    assert!(lib.unused_media().unwrap().is_empty(), "restoring the card would want it");
    assert_eq!(lib.remove_media(&[bare(&path).to_owned()]).unwrap(), 0);
    clock.set(T0 + (KEPT_DAYS + 1) * DAY_MS);
    assert_eq!(names(&lib.unused_media().unwrap()), [bare(&path)]);
}

#[test]
fn when_each_became_unused_here_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let path = lib.add_media(&gif(10)).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, &format!("![]({path})"))).unwrap();
    assert_eq!(lib.media_unused_since().unwrap(), std::collections::HashMap::new());
    lib.edit_card(id, vec![CardField::Front("No image".into())]).unwrap();
    lib.unused_media().unwrap();
    clock.set(T0 + 5 * DAY_MS);
    lib.unused_media().unwrap();
    let since = lib.media_unused_since().unwrap();
    assert_eq!(since.get(bare(&path)), Some(&T0.div_euclid(DAY_MS)), "the day first seen unused");
    // Used again, then unused: it starts over.
    lib.edit_card(id, vec![CardField::Front(format!("![]({path})"))]).unwrap();
    lib.unused_media().unwrap();
    assert_eq!(lib.media_unused_since().unwrap(), std::collections::HashMap::new());
}

#[test]
fn an_image_in_a_deleted_deck_is_kept_for_30_days() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let path = lib.add_media(&gif(10)).unwrap();
    lib.add_card(deck, card(CardKind::Basic, &format!("![]({path})"))).unwrap();
    lib.delete(EntityRef::Deck(deck)).unwrap();
    clock.set(T0 + (KEPT_DAYS - 1) * DAY_MS);
    assert!(lib.unused_media().unwrap().is_empty(), "restoring the deck would want it");
    clock.set(T0 + (KEPT_DAYS + 1) * DAY_MS);
    assert_eq!(names(&lib.unused_media().unwrap()), [bare(&path)]);
}

/// What was removed here waits, with the day it became unused, until sync
/// marks it in the folder; the names cards use are listed for the folder.
#[test]
fn a_removed_files_day_waits_for_sync() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let used = lib.add_media(&gif(1)).unwrap();
    let path = lib.add_media(&gif(10)).unwrap();
    lib.add_card(deck, card(CardKind::Basic, &format!("![]({used})"))).unwrap();
    assert_eq!(lib.media_in_use().unwrap(), std::collections::HashSet::from([bare(&used).to_owned()]));
    lib.unused_media().unwrap();
    clock.set(T0 + 3 * DAY_MS);
    lib.remove_media(&[bare(&path).to_owned()]).unwrap();
    lib.unused_media().unwrap();
    let removed = lib.removed_media().unwrap();
    assert_eq!(removed.get(bare(&path)), Some(&T0.div_euclid(DAY_MS)), "the day it became unused");
    assert!(lib.media_unused_since().unwrap().is_empty(), "no longer here to list");
    lib.forget_removed_media(&[bare(&path).to_owned()]).unwrap();
    assert_eq!(lib.removed_media().unwrap(), std::collections::HashMap::new());
}
