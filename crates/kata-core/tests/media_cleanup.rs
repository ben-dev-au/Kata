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

/// Moves on past the day a newly kept file is left alone (decision 156).
fn a_day_on(clock: &ManualClock) {
    clock.advance(DAY_MS);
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
    a_day_on(&clock);
    let found = lib.unused_media().unwrap();
    assert_eq!(names(&found), {
        let mut want = vec![bare(&unused), bare(&text)];
        want.sort_unstable();
        want
    });
    let gif = found.iter().find(|u| u.name == bare(&unused)).unwrap();
    assert_eq!(gif.bytes, 506);
}

#[cfg(unix)]
#[test]
fn a_file_that_cant_be_read_is_an_error_not_left_out() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    lib.add_media(&gif(500)).unwrap();
    a_day_on(&clock);
    let media = dir.path().join("media");
    // The names can be listed, but not one file's size read.
    std::fs::set_permissions(&media, std::fs::Permissions::from_mode(0o600)).unwrap();
    let found = lib.unused_media();
    std::fs::set_permissions(&media, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(found.is_err(), "not an empty list: {found:?}");
}

#[test]
fn a_library_opened_without_its_images_folder_records_nothing_removed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let name = lib.add_media(&gif(500)).unwrap();
    a_day_on(&clock);
    assert_eq!(lib.unused_media().unwrap().len(), 1);
    // The library file without its folder (copied alone, or the folder away).
    std::fs::rename(dir.path().join("media"), dir.path().join("away")).unwrap();
    assert_eq!(lib.unused_media().unwrap(), []);
    assert!(!lib.removed_media().unwrap().contains_key(bare(&name)), "nobody removed it");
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
    a_day_on(&clock);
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
    a_day_on(&clock);
    let freed = lib.remove_media(&[bare(&used).to_owned(), bare(&unused).to_owned()]).unwrap();
    assert_eq!(freed, 26, "only the unused one");
    assert!(lib.media_path(bare(&used)).is_some());
    assert!(lib.media_path(bare(&unused)).is_none());
    assert_eq!(lib.unused_media().unwrap(), []);
}

/// Removing waits for another program's write: a card it saves naming the
/// image while the removal starts keeps the image.
#[test]
fn an_image_a_card_names_meanwhile_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let deck = lib.create_deck("D", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Q")).unwrap();
    let image = lib.add_media(&gif(10)).unwrap();
    let file = dir.path().join("library.kata");
    let (held, holding) = std::sync::mpsc::channel();
    let other = std::thread::spawn({
        let image = image.clone();
        move || {
            // Another program, part way through saving the card.
            let conn = rusqlite::Connection::open(file).unwrap();
            conn.execute_batch("BEGIN IMMEDIATE").unwrap();
            conn.execute(
                "UPDATE cards SET front = ?1 WHERE id = ?2",
                rusqlite::params![format!("![]({image})"), id.as_uuid()],
            )
            .unwrap();
            held.send(()).unwrap();
            // Long enough for the removal to start; a removal that doesn't
            // wait for the lock has read the old card by then.
            std::thread::sleep(std::time::Duration::from_millis(300));
            conn.execute_batch("COMMIT").unwrap();
        }
    });
    holding.recv().unwrap();
    assert_eq!(lib.remove_media(&[bare(&image).to_owned()]).unwrap(), 0);
    other.join().unwrap();
    assert!(lib.media_path(bare(&image)).is_some(), "the card names it");
}

/// A removal is recorded before the file goes, so one whose record can't
/// be written leaves the file, and those removed before it stay recorded,
/// so sync never misses a removal.
#[test]
fn a_removal_that_cant_be_recorded_leaves_the_file_and_keeps_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let first = lib.add_media(&gif(10)).unwrap();
    let second = lib.add_media(&gif(20)).unwrap();
    a_day_on(&clock);
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other
        .execute(
            &format!(
                "CREATE TRIGGER refuse BEFORE INSERT ON media_unused_since WHEN NEW.name = '{}' \
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
                bare(&second)
            ),
            [],
        )
        .unwrap();
    assert!(lib.remove_media(&[bare(&first).to_owned(), bare(&second).to_owned()]).is_err());
    assert!(lib.media_path(bare(&first)).is_none(), "the first went");
    assert!(lib.removed_media().unwrap().contains_key(bare(&first)), "and is recorded");
    assert!(lib.media_path(bare(&second)).is_some(), "still here, to remove again");
}

/// A failure that ends the whole write (a full disk, or one that fails as
/// it commits) still leaves a record of each file already gone.
#[test]
fn a_removal_whose_write_is_lost_still_records_the_files_gone() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let first = lib.add_media(&gif(10)).unwrap();
    let second = lib.add_media(&gif(20)).unwrap();
    a_day_on(&clock);
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other
        .execute(
            &format!(
                "CREATE TRIGGER refuse BEFORE INSERT ON media_unused_since WHEN NEW.name = '{}' \
                 BEGIN SELECT RAISE(ROLLBACK, 'the disk is full'); END;",
                bare(&second)
            ),
            [],
        )
        .unwrap();
    assert!(lib.remove_media(&[bare(&first).to_owned(), bare(&second).to_owned()]).is_err());
    assert!(lib.media_path(bare(&first)).is_none(), "the first went");
    assert!(lib.removed_media().unwrap().contains_key(bare(&first)), "and is recorded");
    assert!(lib.media_path(bare(&second)).is_some());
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
    a_day_on(&clock);
    lib.unused_media().unwrap();
    clock.set(T0 + 5 * DAY_MS);
    lib.unused_media().unwrap();
    let since = lib.media_unused_since().unwrap();
    let first_seen = (T0 + DAY_MS).div_euclid(DAY_MS);
    assert_eq!(since.get(bare(&path)), Some(&first_seen), "the day first seen unused");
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
    a_day_on(&clock);
    lib.unused_media().unwrap();
    clock.set(T0 + 3 * DAY_MS);
    lib.remove_media(&[bare(&path).to_owned()]).unwrap();
    lib.unused_media().unwrap();
    let removed = lib.removed_media().unwrap();
    assert_eq!(removed.get(bare(&path)), Some(&(T0 + DAY_MS).div_euclid(DAY_MS)), "the day it became unused");
    assert!(lib.media_unused_since().unwrap().is_empty(), "no longer here to list");
    lib.forget_removed_media(&[bare(&path).to_owned()]).unwrap();
    assert_eq!(lib.removed_media().unwrap(), std::collections::HashMap::new());
}

/// An image added or used again in the last day is neither listed nor
/// removed: a card being written in another window may name it any moment
/// (decision 156).
#[test]
fn an_image_added_or_used_again_in_the_last_day_is_neither_listed_nor_removed() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let image = lib.add_media(&gif(10)).unwrap();
    assert_eq!(names(&lib.unused_media().unwrap()), Vec::<&str>::new(), "added just now");
    assert_eq!(lib.remove_media(&[bare(&image).to_owned()]).unwrap(), 0);
    assert!(lib.media_path(bare(&image)).is_some(), "still kept");
    clock.advance(DAY_MS - 1);
    assert_eq!(names(&lib.unused_media().unwrap()), Vec::<&str>::new(), "not yet a day");
    clock.advance(1);
    assert_eq!(names(&lib.unused_media().unwrap()), vec![bare(&image)], "a day on");
    assert_eq!(lib.add_media(&gif(10)).unwrap(), image, "the same image again");
    assert_eq!(names(&lib.unused_media().unwrap()), Vec::<&str>::new(), "used again just now");
    assert_eq!(lib.remove_media(&[bare(&image).to_owned()]).unwrap(), 0);
}

/// A file kept again is stamped even if it can't be written to (copied in
/// read-only), so pasting it again still holds it for a day.
#[cfg(unix)]
#[test]
fn a_read_only_image_kept_again_is_still_held_a_day() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let image = lib.add_media(&gif(10)).unwrap();
    clock.advance(2 * DAY_MS);
    let file = lib.media_path(bare(&image)).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    lib.add_media(&gif(10)).unwrap();
    assert_eq!(names(&lib.unused_media().unwrap()), Vec::<&str>::new(), "pasted again just now");
}

/// An image another device made, fetched by sync, is held a day too.
#[test]
fn an_image_fetched_by_sync_is_held_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = open(dir.path(), &clock);
    let image = lib.add_media(&gif(10)).unwrap();
    let name = bare(&image).to_owned();
    std::fs::remove_file(lib.media_path(&name).unwrap()).unwrap();
    clock.advance(2 * DAY_MS);
    lib.add_stored(&name, &gif(10)).unwrap();
    assert_eq!(names(&lib.unused_media().unwrap()), Vec::<&str>::new(), "fetched just now");
    a_day_on(&clock);
    assert_eq!(names(&lib.unused_media().unwrap()), vec![name.as_str()]);
}
