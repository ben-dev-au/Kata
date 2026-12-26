// SPDX-License-Identifier: AGPL-3.0-or-later
//! Quitting while writes wait (decision 99): the quit is held while a write
//! fails; trying again lets the app go once everything is written; quitting
//! anyway keeps what is left in a small file, written the next time Kata
//! opens, in order, each item once, before anything else.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard};
use std::thread;
use std::time::{Duration, Instant};

use kata_app::commands::{self, CardEdit, CardInput, CommandError, PromptInput};
use kata_app::data_folder::DataFolder;
use kata_app::quitting::QuitStep;
use kata_app::state::{Shared, open_library};
use kata_app::unsaved::{self, Batch, Kept, NotAppliedWhy, Notice, Replayed, Step, UNSAVED_FILE};
use kata_app::writes::Unsaved;
use kata_core::clock::ManualClock;
use kata_core::event::{EntityRef, Op};
use kata_core::ids::EventId;
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;

const T0: i64 = 1_764_800_000_000;
const EDITOR: &str = "editor-a";

/// A library of two made-up cards in `dir`, the app's state over it keeping
/// what is left in `dir`, the cards, and a second connection to hold it busy.
fn on_disk(dir: &Path) -> (Arc<Shared>, Vec<String>, rusqlite::Connection, ManualClock) {
    let mut lib = open_library(&dir.join("library.kata")).unwrap();
    let deck = commands::create_deck(&mut lib, "Capitals", None).unwrap();
    let inputs = ["France", "Spain"]
        .iter()
        .map(|front| CardInput {
            kind: CardKind::Basic,
            front: (*front).into(),
            back: "City".into(),
            extra: String::new(),
            choices: vec![],
            tags: vec![],
        })
        .collect();
    let cards = commands::add_cards(&mut lib, &deck, inputs).unwrap();
    drop(lib);
    let clock = ManualClock::new(T0);
    let (shared, other) = session(dir, &clock);
    (shared, cards, other, clock)
}

/// The app's state over the library in `dir`, as one session of Kata, and
/// a second connection to hold the library busy.
fn session(dir: &Path, clock: &ManualClock) -> (Arc<Shared>, rusqlite::Connection) {
    let shared = Arc::new(Shared::with_clock(Box::new(clock.clone())));
    shared.opener().finish(Ok(reopened(dir)));
    shared.use_folder(held(dir));
    (shared, rusqlite::Connection::open(dir.join("library.kata")).unwrap())
}

fn reopened(dir: &Path) -> Library {
    Library::open(&dir.join("library.kata"), Box::new(ManualClock::new(T0))).unwrap()
}

fn front(card: &str) -> PromptInput {
    PromptInput { card: card.into(), key: "front".into() }
}

fn edit_front(text: &str) -> CardEdit {
    CardEdit {
        deck: None,
        kind: None,
        front: Some(text.into()),
        back: None,
        extra: None,
        choices: None,
        nice: None,
        tags: None,
    }
}

/// Every review stored, by the time it was given: (card, grade, undone).
/// One prompt's answers are timed strictly in the order written, whichever
/// session wrote them.
fn reviews_in(lib: &Library) -> Vec<(String, String, bool)> {
    let events = lib.events_since(&VersionVector::default()).unwrap();
    let undone: Vec<EventId> = events
        .iter()
        .filter_map(|e| match e.op {
            Op::Retract { review } => Some(review),
            _ => None,
        })
        .collect();
    let mut reviews: Vec<_> = events
        .iter()
        .filter_map(|e| match &e.op {
            Op::Review(r) => Some((
                r.reviewed_at_ms,
                (r.prompt.card.to_string(), format!("{:?}", r.grade), undone.contains(&e.id)),
            )),
            _ => None,
        })
        .collect();
    reviews.sort_by_key(|(at, _)| *at);
    reviews.into_iter().map(|(_, review)| review).collect()
}

/// The grades answered in `lib`, in the order they were written, by
/// each event's clock, whichever open wrote it.
fn grades_as_written(lib: &Library) -> Vec<String> {
    let mut events = lib.events_since(&VersionVector::default()).unwrap();
    events.sort_by_key(|e| e.hlc);
    events
        .iter()
        .filter_map(|e| match &e.op {
            Op::Review(r) => Some(format!("{:?}", r.grade)),
            _ => None,
        })
        .collect()
}

/// Where tests lock the data folder `dir` on this machine's own disk, as
/// the app does in its cache and the system's temporary folder: in the
/// folder itself, so each lock goes with it.
fn locks(dir: &Path) -> PathBuf {
    dir.join("test-locks")
}

/// Hold the data folder `dir` with `hold`, as a Kata opening does, once
/// a session dropped just before has let it go: that session's writer
/// thread ends, dropping its hold, a moment after its quit.
fn once_free<T>(mut hold: impl FnMut() -> Result<T, kata_app::data_folder::NotHeld>) -> T {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        match hold() {
            Ok(folder) => return folder,
            Err(kata_app::data_folder::NotHeld::Elsewhere) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => panic!("the data folder can't be held: {e:?}"),
        }
    }
}

/// The data folder `dir`, held as a Kata opening holds it.
fn held(dir: &Path) -> DataFolder {
    once_free(|| DataFolder::hold_in(dir, &[&locks(dir)], std::fs::File::try_lock))
}

/// Replay what was kept, as opening does; what the person would be told is not looked at.
fn replay(dir: &Path, lib: &mut Library) -> Replayed {
    unsaved::replay(&held(dir), lib, &mut Vec::new())
}

fn file(dir: &Path) -> PathBuf {
    dir.join(UNSAVED_FILE)
}

/// The queue as a quit meets it: written before, one answer to card 0;
/// still queued while another program holds the library, an answer to
/// card 1, an undo of each answer, and an edit of card 0.
fn held_quit(dir: &Path) -> (Arc<Shared>, Vec<String>, rusqlite::Connection) {
    let (shared, cards, other, clock) = on_disk(dir);
    let written = shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    clock.advance(1_000);
    assert!(!shared.settle_writes(std::time::Duration::from_secs(20)).saving);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    let queued = shared.review_later(&front(&cards[1]), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    shared.retract_later(&written.to_string()).unwrap();
    shared.edit_card_later(&cards[0], EDITOR, &seen, edit_front("La France")).unwrap();
    shared.retract_later(&queued.to_string()).unwrap();
    (shared, cards, other)
}

const LEFT: Unsaved = Unsaved { answers: 1, edits: 1, undos: 2 };

#[test]
fn a_quit_with_writes_left_is_held_and_says_what_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, _, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    assert_eq!(shared.quit_held(), LEFT);
    assert!(!shared.may_quit());
    // Asked again while held: nothing more happens.
    assert_eq!(shared.ask_to_quit(), QuitStep::Busy);
    other.execute_batch("COMMIT").unwrap();
}

#[test]
fn trying_again_once_the_library_is_free_writes_everything_in_order_and_lets_the_app_go() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(shared.retry_quit(), QuitStep::Go);
    assert!(shared.may_quit());
    let written = shared.with(|lib| Ok(reviews_in(lib))).unwrap();
    assert_eq!(written, [(cards[0].clone(), "Good".into(), true), (cards[1].clone(), "Again".into(), true)]);
    assert!(!file(dir.path()).exists(), "nothing was kept");
}

#[test]
fn trying_again_while_the_library_is_still_busy_stays_held() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, _, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    assert_eq!(shared.retry_quit(), QuitStep::Held(LEFT));
    assert!(!shared.may_quit());
    other.execute_batch("COMMIT").unwrap();
}

#[test]
fn quitting_anyway_keeps_what_is_left_in_order_in_a_versioned_file() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    assert_eq!(shared.quit_anyway(), Ok(()));
    assert!(shared.may_quit());
    other.execute_batch("COMMIT").unwrap();
    let kept: serde_json::Value = serde_json::from_slice(&fs::read(file(dir.path())).unwrap()).unwrap();
    assert_eq!(kept["version"], unsaved::UNSAVED_VERSION);
    // One batch: this session's.
    assert_eq!(kept["batches"].as_array().unwrap().len(), 1, "{kept}");
    let items = &kept["batches"][0]["items"];
    let kinds: Vec<_> = items.as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["review", "retract", "edit", "retract"]);
    // The undo of the answer written before quitting names its review.
    assert!(items[1]["review"].is_object(), "{kept}");
    assert!(items[3]["review"].is_null(), "{kept}");
    // Written whole: nothing half-written is left beside it.
    let names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(!names.iter().any(|n| n.to_string_lossy().ends_with(".new")), "{names:?}");
    // Nothing was written to the library meanwhile.
    let lib = reopened(dir.path());
    assert_eq!(reviews_in(&lib), [(cards[0].clone(), "Good".into(), false)]);
}

#[test]
fn the_next_open_writes_what_was_kept_in_order_then_removes_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(
        reviews_in(&lib),
        [(cards[0].clone(), "Good".into(), true), (cards[1].clone(), "Again".into(), true)]
    );
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front, "La France");
    assert!(!file(dir.path()).exists());
    // Opening again finds nothing to do.
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Nothing);
}

/// A kept file of three answers to card 0, as quitting anyway leaves it.
fn three_kept(dir: &Path) -> Vec<String> {
    let (shared, cards, other, _) = on_disk(dir);
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    for grade in [Grade::Again, Grade::Good, Grade::Easy] {
        shared.review_later(&front(&cards[0]), grade, StudyMode::Flip, 1_000).unwrap();
    }
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    cards
}

fn grades(lib: &Library) -> Vec<String> {
    reviews_in(lib).into_iter().map(|r| r.1).collect()
}

#[test]
fn a_crash_mid_replay_writes_no_item_twice() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // Kata stops just after the second answer is written, before the file
    // says so.
    let crashed = std::panic::catch_unwind(|| {
        let mut lib = reopened(dir.path());
        unsaved::replay_with(&held(dir.path()), &mut lib, &mut Vec::new(), |step| {
            assert_ne!(step, Step::Written(1), "the crash");
        });
    });
    assert!(crashed.is_err());
    assert_eq!(grades(&reopened(dir.path())), ["Again", "Good"]);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

#[test]
fn a_crash_after_the_last_item_writes_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    let crashed = std::panic::catch_unwind(|| {
        let mut lib = reopened(dir.path());
        unsaved::replay_with(&held(dir.path()), &mut lib, &mut Vec::new(), |step| {
            assert_ne!(step, Step::Written(2), "the crash");
        });
    });
    assert!(crashed.is_err());
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
    assert!(!file(dir.path()).exists());
}

#[test]
fn a_replay_that_fails_keeps_the_rest_for_the_next_open() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let mut lib = reopened(dir.path());
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(matches!(replay(dir.path(), &mut lib), Replayed::Stopped(_)));
    other.execute_batch("COMMIT").unwrap();
    // This session goes on writing before the next open: that must not
    // pass for the kept answer having been written.
    commands::review(&mut lib, &front(&cards[1]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    drop(lib);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let of = |card: &str| -> Vec<String> {
        reviews_in(&lib).into_iter().filter(|r| r.0 == card).map(|r| r.1).collect()
    };
    assert_eq!(of(&cards[0]), ["Again", "Good", "Easy"]);
    assert_eq!(of(&cards[1]), ["Hard"]);
}

#[test]
fn quitting_anyway_adds_to_a_file_not_yet_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    // The next session couldn't replay, and quits anyway with one more.
    let (shared, other) = session(dir.path(), &ManualClock::new(T0));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy", "Hard"]);
}

#[test]
fn a_file_that_cant_be_read_is_set_aside_never_deleted() {
    for (name, bytes) in [
        ("damaged", b"{\"version\": 1, \"items\": [ not json".to_vec()),
        ("newer", b"{\"version\": 99, \"batches\": [], \"somethingNew\": true}".to_vec()),
        ("unknown", b"[1, 2, 3]".to_vec()),
    ] {
        let dir = tempfile::tempdir().unwrap();
        three_kept(dir.path());
        fs::write(file(dir.path()), &bytes).unwrap();
        let mut lib = reopened(dir.path());
        let mut notices = Vec::new();
        let Replayed::SetAside(aside) = unsaved::replay(&held(dir.path()), &mut lib, &mut notices) else {
            panic!("{name}: not set aside")
        };
        // Said on screen too, naming the file.
        let named = aside.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(notices, [Notice::SetAside { file: named }], "{name}");
        assert_eq!(fs::read(&aside).unwrap(), bytes, "{name}: kept as it was");
        assert!(!file(dir.path()).exists(), "{name}");
        assert_eq!(grades(&lib), Vec::<String>::new(), "{name}: nothing written");
    }
}

#[test]
fn leaving_where_the_quit_cant_be_held_keeps_what_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = held_quit(dir.path());
    shared.leave();
    assert!(shared.may_quit());
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(
        reviews_in(&lib),
        [(cards[0].clone(), "Good".into(), true), (cards[1].clone(), "Again".into(), true)]
    );
}

#[test]
fn quitting_anyway_with_nowhere_to_keep_them_stays_held() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, _, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    // The data folder is gone: a file stands where it was.
    let gone = dir.path().join("gone");
    shared.use_folder(held(&gone));
    fs::remove_dir_all(&gone).unwrap();
    fs::write(&gone, b"").unwrap();
    assert!(matches!(shared.quit_anyway(), Err(CommandError::Failed { .. })));
    assert!(!shared.may_quit());
    assert_eq!(shared.quit_held(), LEFT);
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(shared.retry_quit(), QuitStep::Go);
}

#[test]
fn an_edit_that_couldnt_be_kept_can_still_be_left_without_saving() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = held_quit(dir.path());
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(LEFT));
    // The file of kept writes can't be written: a folder stands where it
    // is written before it is renamed into place.
    let mut beside = file(dir.path()).into_os_string();
    beside.push(".new");
    fs::create_dir(&beside).unwrap();
    assert!(matches!(shared.quit_anyway(), Err(CommandError::Failed { .. })));
    // Nothing was kept: the editor may still leave without saving, and
    // its edit is never written.
    assert_eq!(shared.discard_edit(&cards[0], EDITOR), Ok(()));
    assert_eq!(shared.unsaved(), Unsaved { edits: 0, ..LEFT });
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(shared.retry_quit(), QuitStep::Go);
    let front = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().front;
    assert_eq!(front, "France");
}

#[test]
fn a_kept_item_reads_back_as_written() {
    let card: kata_core::ids::CardId = "0193a1b2-0000-7000-8000-000000000001".parse().unwrap();
    let item =
        Kept::Edit { card, seen: "00".repeat(4), fields: vec![], editor: Some(EDITOR.parse().unwrap()) };
    let text = serde_json::to_string(&item).unwrap();
    assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), item);
}

/// Kept on quitting anyway: an edit of card 0 to "La France".
fn edit_kept(dir: &Path) -> Vec<String> {
    edit_kept_as(dir, |_| edit_front("La France"))
}

/// Kept on quitting anyway: card 0's edit as `edit` makes it, before saving is blocked.
fn edit_kept_as(dir: &Path, edit: impl FnOnce(&Shared) -> CardEdit) -> Vec<String> {
    let (shared, cards, other, _) = on_disk(dir);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    let edit = edit(&shared);
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.edit_card_later(&cards[0], EDITOR, &seen, edit).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    cards
}

/// The one edit not written, its file in `dir` read back. The file is
/// named as it is in Kata's data folder, never by a path that names the
/// person's own folders.
fn one_not_applied<'a>(dir: &Path, notices: &'a [Notice]) -> (&'a str, NotAppliedWhy, String) {
    let [Notice::EditNotApplied { front, why, kept_in: Some(kept_in) }] = notices else {
        panic!("{notices:?}")
    };
    assert_eq!(kept_in, unsaved::NOT_APPLIED_FILE);
    (front, *why, fs::read_to_string(dir.join(kept_in)).unwrap())
}

#[test]
fn a_kept_edit_meeting_a_change_made_elsewhere_is_told_and_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    // Another device's change to the card arrives before the next open.
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    // Their change stands; this one is told of, and kept where it can be found.
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front, "Francia");
    let (front, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!((front, why), ("Francia", NotAppliedWhy::ChangedElsewhere));
    assert!(kept.contains("La France") && kept.contains(&cards[0]), "{kept}");
}

#[test]
fn a_kept_edit_of_one_field_is_written_over_a_later_sessions_change_to_another() {
    let dir = tempfile::tempdir().unwrap();
    let cards =
        edit_kept_as(dir.path(), |_| CardEdit { front: None, back: Some("Paris".into()), ..edit_front("") });
    // The next session changes the front before the kept edit is written.
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    assert_eq!(notices, vec![], "nothing set aside");
    let now = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    assert_eq!((now.front.as_str(), now.back.as_str()), ("Francia", "Paris"));
}

#[test]
fn a_kept_edit_of_a_card_deleted_elsewhere_is_told_by_its_last_front_and_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut lib = reopened(dir.path());
    let before = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front;
    lib.delete(EntityRef::Card(cards[0].parse().unwrap())).unwrap();
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    assert!(commands::card_for_edit(&lib, &cards[0]).unwrap().is_none(), "still deleted");
    let (front, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!((front, why), (before.as_str(), NotAppliedWhy::CardDeleted));
    assert!(kept.contains("La France") && kept.contains(&cards[0]), "{kept}");
}

#[test]
fn a_kept_edit_moving_a_card_to_a_deck_deleted_elsewhere_is_told_and_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let mut deck = String::new();
    let cards = edit_kept_as(dir.path(), |shared| {
        deck = shared.with(|lib| commands::create_deck(lib, "Old", None)).unwrap();
        CardEdit { deck: Some(deck.clone()), ..edit_front("La France") }
    });
    let mut lib = reopened(dir.path());
    lib.delete(EntityRef::Deck(deck.parse().unwrap())).unwrap();
    let before = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    // The card is left as it was.
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap(), before);
    let (front, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!((front, why), (before.front.as_str(), NotAppliedWhy::DeckDeleted));
    assert!(kept.contains("La France") && kept.contains(&deck), "{kept}");
}

#[test]
fn what_the_next_open_found_is_told_once_the_library_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    // As opening does: the writes kept are written before the library is shared.
    let shared = Arc::new(Shared::default());
    shared.use_folder(held(dir.path()));
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    let told = shared.opening_notices().unwrap();
    assert!(matches!(told.as_slice(), [Notice::EditNotApplied { .. }]), "{told:?}");
    assert_eq!(shared.opening_notices(), Ok(vec![]), "told once");
}

/// The system ends the app (the Dock's Quit, logging out) while the page's
/// answer to a held quit is still being carried out, at several moments.
/// How many of the runs wrote an answer twice.
fn doubled_when_leaving_during(answer: fn(&Shared)) -> usize {
    // Each run in its own folder, all at once: each waits out the busy
    // library on asking to quit, and the race in each is its own.
    std::thread::scope(|runs| {
        let runs: Vec<_> = [0, 200, 500, 1_000, 2_000, 3_000, 5_000]
            .into_iter()
            .map(|delay_us| runs.spawn(move || wrote_twice_leaving_after(answer, delay_us)))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).filter(|&twice| twice).count()
    })
}

/// One run: whether leaving `delay_us` after the page's answer began wrote
/// an answer twice.
fn wrote_twice_leaving_after(answer: fn(&Shared), delay_us: u64) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other, _) = on_disk(dir.path());
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    for grade in [Grade::Again, Grade::Good, Grade::Easy] {
        shared.review_later(&front(&cards[0]), grade, StudyMode::Flip, 1_000).unwrap();
    }
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    other.execute_batch("COMMIT").unwrap();
    let answering = Arc::clone(&shared);
    let page = std::thread::spawn(move || answer(&answering));
    std::thread::sleep(std::time::Duration::from_micros(delay_us));
    shared.leave();
    page.join().unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    let _ = replay(dir.path(), &mut lib);
    let written = grades(&lib);
    assert!(written.len() >= 3, "at {delay_us} µs an answer was lost: {written:?}");
    written.len() > 3
}

#[test]
fn leaving_while_quitting_anyway_writes_each_answer_once() {
    assert_eq!(
        doubled_when_leaving_during(|shared| {
            let _ = shared.quit_anyway();
        }),
        0
    );
}

#[test]
fn a_second_kata_neither_writes_nor_keeps_what_the_first_holds() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let (first, _) = session(dir.path(), &ManualClock::new(T0));
    // A second Kata opened beside it: the library isn't opened, nothing is replayed.
    let second = Arc::new(Shared::default());
    let refused = second.hold_folder(dir.path(), &locks(dir.path())).unwrap_err();
    assert_eq!(refused.reason, kata_app::state::OpenFailure::Locked);
    let mut lib = reopened(dir.path());
    second.replay_kept_within(&mut lib, WHOLE);
    assert_eq!(grades(&lib), Vec::<String>::new(), "nothing written by the second");
    // Nor can it keep anything in the first one's file.
    second.opener().finish(Err(refused));
    second.review_later(&front(&cards[0]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(second.ask_to_quit(), QuitStep::Held(_)));
    assert!(second.quit_anyway().is_err());
    // The first writes what was kept, once: at opening, or by its queue
    // if opening's time runs out.
    first.replay_kept_within(&mut lib, WHOLE);
    first.kept_written();
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
    assert!(!file(dir.path()).exists());
}

#[test]
fn a_mark_that_cant_be_cleared_never_passes_for_written() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let mut lib = reopened(dir.path());
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    // The first answer fails as a busy disk does, and the file can't be
    // updated to say so: its mark stays.
    let mut beside = file(dir.path()).into_os_string();
    beside.push(".new");
    let stopped = unsaved::replay_with(&held(dir.path()), &mut lib, &mut Vec::new(), |step| {
        if step == Step::Marked(0) {
            fs::create_dir(&beside).unwrap();
        }
    });
    assert!(matches!(stopped, Replayed::Stopped(_)), "{stopped:?}");
    other.execute_batch("COMMIT").unwrap();
    fs::remove_dir(&beside).unwrap();
    // This session goes on writing: that must not pass for the first answer.
    commands::review(&mut lib, &front(&cards[1]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    drop(lib);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let of = |card: &str| -> Vec<String> {
        reviews_in(&lib).into_iter().filter(|r| r.0 == card).map(|r| r.1).collect()
    };
    assert_eq!(of(&cards[0]), ["Again", "Good", "Easy"]);
    assert_eq!(of(&cards[1]), ["Hard"]);
}

/// A kept edit of card 0 meets a change made elsewhere at the next open,
/// with `before` already standing as the file of edits not applied. What
/// the person is told, and every file in the folder by name and contents.
fn not_applied_beside(dir: &Path, before: &[u8]) -> (Vec<Notice>, Vec<(String, String)>) {
    fs::write(dir.join(unsaved::NOT_APPLIED_FILE), before).unwrap();
    let cards = edit_kept(dir);
    let mut lib = reopened(dir);
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir), &mut lib, &mut notices), Replayed::Written);
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("unsaved-writes"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), fs::read_to_string(&p).unwrap()))
        .collect();
    files.sort();
    (notices, files)
}

#[test]
fn a_file_of_edits_not_applied_that_cant_be_read_is_set_aside_never_overwritten() {
    for (name, before) in [
        ("damaged", b"not json: an earlier kept edit lives here".to_vec()),
        ("newer", br#"{"version": 2, "edits": [], "somethingNew": "an earlier kept edit"}"#.to_vec()),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (notices, files) = not_applied_beside(dir.path(), &before);
        let [(now, kept_now), (aside, kept_aside)] = files.as_slice() else { panic!("{name}: {files:?}") };
        assert_eq!(kept_aside.as_bytes(), before, "{name}: set aside as it was");
        assert!(aside.starts_with("unsaved-writes.not-applied.unreadable-"), "{name}: {aside}");
        assert_eq!(now, unsaved::NOT_APPLIED_FILE, "{name}");
        assert!(kept_now.contains("La France"), "{name}: this edit is kept in a new one");
        let [Notice::SetAside { file }, Notice::EditNotApplied { kept_in: Some(kept_in), .. }] =
            notices.as_slice()
        else {
            panic!("{name}: {notices:?}")
        };
        assert_eq!((file, kept_in), (aside, now), "{name}: by their names in the folder");
    }
}

#[test]
fn what_this_kata_doesnt_know_in_the_file_of_edits_not_applied_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let before = br#"{"version": 1, "edits": [{"card": "x", "somethingNew": 1}], "alsoNew": [true]}"#;
    let (_, files) = not_applied_beside(dir.path(), before);
    let [(_, kept)] = files.as_slice() else { panic!("{files:?}") };
    let kept: serde_json::Value = serde_json::from_str(kept).unwrap();
    assert_eq!(kept["alsoNew"], serde_json::json!([true]));
    assert_eq!(kept["edits"][0], serde_json::json!({"card": "x", "somethingNew": 1}));
    assert_eq!(kept["edits"].as_array().unwrap().len(), 2, "{kept}");
}

#[test]
fn a_file_set_aside_while_quitting_is_told_once_at_the_next_open() {
    let dir = tempfile::tempdir().unwrap();
    // Quitting anyway meets a kept file it can't read.
    fs::write(file(dir.path()), b"not json").unwrap();
    three_kept(dir.path());
    let mut lib = reopened(dir.path());
    // The next open can't write yet, but tells of it.
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut notices = Vec::new();
    assert!(matches!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Stopped(_)));
    other.execute_batch("COMMIT").unwrap();
    let [Notice::SetAside { file: aside }] = notices.as_slice() else { panic!("{notices:?}") };
    assert!(aside.starts_with("unsaved-writes.unreadable-"), "named in the folder: {aside}");
    assert_eq!(fs::read(dir.path().join(aside)).unwrap(), b"not json");
    // Told once: trying again writes what was kept, and says nothing more.
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    assert_eq!(notices, []);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

const DAY: i64 = 86_400_000;

/// A budget for writing what was kept at opening that never runs out,
/// for tests of what opening writes, whatever else the machine is doing.
const WHOLE: std::time::Duration = std::time::Duration::from_secs(3_600);

/// Kept writes of three answers to card 0, and a session opening a day
/// later while another program holds the library, so they can't be
/// written yet: the session, its clock, and the other program's hold.
fn opened_with_kept_waiting(dir: &Path) -> (Arc<Shared>, Vec<String>, rusqlite::Connection) {
    let cards = three_kept(dir);
    let (shared, other) = opened_with(dir);
    (shared, cards, other)
}

/// A session opening a day later on what is kept in `dir`, while another
/// program holds the library, so they can't be written yet: the session,
/// and the other program's hold.
fn opened_with(dir: &Path) -> (Arc<Shared>, rusqlite::Connection) {
    let clock = ManualClock::new(T0 + DAY);
    let shared = Arc::new(Shared::with_clock(Box::new(clock.clone())));
    shared.use_folder(held(dir));
    let mut lib = Library::open(&dir.join("library.kata"), Box::new(clock)).unwrap();
    let other = rusqlite::Connection::open(dir.join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    (shared, other)
}

#[test]
fn writes_kept_that_opening_couldnt_write_go_before_this_sessions_own() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = opened_with_kept_waiting(dir.path());
    // A day later, this session answers the same card while they wait.
    shared.review_later(&front(&cards[0]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    let settled = shared.settle_writes(std::time::Duration::from_secs(30));
    assert_eq!((settled.saving, settled.failed), (false, None));
    // Each written once, in the order given, in this session.
    assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy", "Hard"]);
    assert!(!file(dir.path()).exists(), "the file goes once they are written");
}

#[test]
fn the_person_hears_kept_writes_are_still_saving_until_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    // Another device's change to the card stands against the kept edit.
    {
        let mut lib = reopened(dir.path());
        let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
        commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    }
    let shared = Arc::new(Shared::default());
    shared.use_folder(held(dir.path()));
    let mut lib = reopened(dir.path());
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::StillSaving]));
    assert_eq!(shared.unsaved(), Unsaved { answers: 0, edits: 1, undos: 0 }, "a quit now would say so");
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    // Once written: what that found, told once.
    let found = shared.kept_written();
    assert!(
        matches!(found.as_slice(), [Notice::EditNotApplied { why: NotAppliedWhy::ChangedElsewhere, .. }]),
        "{found:?}"
    );
    assert_eq!(shared.kept_written(), []);
    assert_eq!(shared.unsaved(), Unsaved::default());
}

#[test]
fn a_read_that_offers_cards_says_kept_answers_wait_while_they_cant_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, _, other) = opened_with_kept_waiting(dir.path());
    assert!(shared.settle_writes(std::time::Duration::from_secs(60)).failed.is_some());
    let day = commands::DayInput { zone: "UTC".into(), now: T0 + DAY };
    // The kept answers stopped short: read now, today would offer card 0 again.
    let read = shared.after_writes(|lib| commands::today(lib, &day)).map(|_| ());
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 0 }));
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    // Saved on Try again: then today is read, with them written.
    let grades = shared.after_writes(|lib| commands::today(lib, &day).map(|_| grades(lib))).unwrap();
    assert_eq!(grades, ["Again", "Good", "Easy"]);
    assert_eq!(shared.unsaved(), Unsaved::default());
}

#[test]
fn quitting_while_kept_writes_still_wait_keeps_them_first() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = opened_with_kept_waiting(dir.path());
    shared.review_later(&front(&cards[0]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    let left = Unsaved { answers: 4, edits: 0, undos: 0 };
    assert_eq!(shared.ask_to_quit(), QuitStep::Held(left));
    assert_eq!(shared.quit_anyway(), Ok(()));
    assert!(shared.may_quit());
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy", "Hard"]);
}

#[test]
fn tickets_of_two_sessions_in_one_file_undo_the_right_answer() {
    let dir = tempfile::tempdir().unwrap();
    // Session 1 kept three answers to card 0; session 2 can't write them yet.
    let (shared, cards, other) = opened_with_kept_waiting(dir.path());
    // Session 2 answers card 1 and undoes it, under its own first ticket.
    let ticket = shared.review_later(&front(&cards[1]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    shared.retract_later(&ticket.to_string()).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let undone: Vec<_> =
        reviews_in(&lib).into_iter().filter(|r| r.2).map(|r| (r.0 == cards[1], r.1)).collect();
    assert_eq!(undone, [(true, "Hard".to_string())], "only session 2's answer is undone");
}

/// The data folder `dir`, held, its syncs going to `sync` in place of the disk's.
fn held_syncing(dir: &Path, sync: impl Fn() -> std::io::Result<()> + Send + Sync + 'static) -> DataFolder {
    held(dir).syncing_with(move |_| sync())
}

/// Each step a replay of the kept file in `dir` takes, in order, with each
/// sync of the folder's names as `None`.
fn steps_replaying(dir: &Path) -> Vec<Option<Step>> {
    let steps = Arc::new(Mutex::new(Vec::new()));
    let synced = Arc::clone(&steps);
    let folder = held_syncing(dir, move || {
        synced.lock().unwrap().push(None);
        Ok(())
    });
    let mut lib = reopened(dir);
    unsaved::replay_with(&folder, &mut lib, &mut Vec::new(), |step| steps.lock().unwrap().push(Some(step)));
    steps.lock().unwrap().clone()
}

#[test]
fn the_folder_is_synced_after_each_change_to_its_names() {
    use Step::{Marked, Written};
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // The file is stored naming a log of marks, and the log begun, each
    // renamed into place; each mark is added to the log, renaming nothing;
    // the last write removes the file.
    let marked = |n| [Some(Marked(n)), Some(Written(n))];
    let each: Vec<_> = [None, None].into_iter().chain((0..3).flat_map(marked)).chain([None]).collect();
    assert_eq!(steps_replaying(dir.path()), each);
    // A file set aside is renamed.
    fs::write(file(dir.path()), b"not json").unwrap();
    assert_eq!(steps_replaying(dir.path()), [None]);
}

#[test]
fn a_mark_whose_store_failed_never_passes_for_written() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let mut lib = reopened(dir.path());
    // The first mark reaches the file, but the folder's sync fails: it may
    // stand, so the replay stops before writing the answer it marks.
    let first = AtomicBool::new(true);
    let folder = held_syncing(dir.path(), move || {
        if first.swap(false, Ordering::SeqCst) {
            return Err(std::io::Error::other("the disk is full"));
        }
        Ok(())
    });
    let stopped = unsaved::replay_with(&folder, &mut lib, &mut Vec::new(), |_| ());
    drop(folder);
    assert!(matches!(stopped, Replayed::Stopped(_)), "{stopped:?}");
    // This session goes on writing, as a deck renamed or a setting set does.
    commands::review(&mut lib, &front(&cards[1]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    drop(lib);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let of = |card: &str| -> Vec<String> {
        reviews_in(&lib).into_iter().filter(|r| r.0 == card).map(|r| r.1).collect()
    };
    assert_eq!(of(&cards[0]), ["Again", "Good", "Easy"]);
}

#[test]
fn a_kept_edit_after_one_marked_written_still_meets_a_change_made_since() {
    let dir = tempfile::tempdir().unwrap();
    // Kept: two edits of card 0 from one read, an answer between them.
    let (shared, cards, other, _) = on_disk(dir.path());
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.edit_card_later(&cards[0], EDITOR, &seen, edit_front("La France")).unwrap();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    let back = CardEdit { front: None, back: Some("Lutèce".into()), ..edit_front("") };
    shared.edit_card_later(&cards[0], EDITOR, &seen, back).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    // The next open writes the first edit, then stops before the file says so.
    let mut lib = reopened(dir.path());
    let mut beside = file(dir.path()).into_os_string();
    beside.push(".new");
    let stopped = unsaved::replay_with(&held(dir.path()), &mut lib, &mut Vec::new(), |step| {
        if step == Step::Written(0) {
            fs::create_dir(&beside).unwrap();
        }
    });
    assert!(matches!(stopped, Replayed::Stopped(_)), "{stopped:?}");
    fs::remove_dir(&beside).unwrap();
    // A change made elsewhere lands before it is tried again, as sync brings one.
    {
        let mut elsewhere = reopened(dir.path());
        let now = commands::card_for_edit(&elsewhere, &cards[0]).unwrap().unwrap().seen;
        let change = CardEdit { front: None, back: Some("Elsewhere".into()), ..edit_front("") };
        commands::edit_card(&mut elsewhere, &cards[0], &now, change).unwrap();
    }
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    // The second edit is checked against what the first left, so the change stands.
    let card = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    assert_eq!((card.front.as_str(), card.back.as_str()), ("La France", "Elsewhere"));
    assert!(
        matches!(notices.as_slice(), [Notice::EditNotApplied { why: NotAppliedWhy::ChangedElsewhere, .. }]),
        "{notices:?}"
    );
}

/// Kept on quitting anyway: two editors' edits of card 0's front from one
/// read, "Mine" then "Theirs", with an edit of its back by the first after
/// an answer.
fn two_editors_kept(dir: &Path) -> Vec<String> {
    let (shared, cards, other, _) = on_disk(dir);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.edit_card_later(&cards[0], EDITOR, &seen, edit_front("Mine")).unwrap();
    shared.edit_card_later(&cards[0], "editor-b", &seen, edit_front("Theirs")).unwrap();
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    let back = CardEdit { front: None, back: Some("Lutèce".into()), ..edit_front("") };
    shared.edit_card_later(&cards[0], EDITOR, &seen, back).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    cards
}

#[test]
fn two_editors_edits_kept_from_one_read_never_overwrite_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let cards = two_editors_kept(dir.path());
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    // The first editor's front stands, and its own later edit goes on from
    // it; the second's, of the same field from the same read, is told of.
    let card = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    assert_eq!((card.front.as_str(), card.back.as_str()), ("Mine", "Lutèce"));
    let (front, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!((front, why), ("Mine", NotAppliedWhy::ChangedElsewhere));
    assert!(kept.contains("Theirs"), "{kept}");
}

/// Kept on quitting anyway: `edits` of card 0, each an editor's from one
/// read, in order, an answer between each so none replaces another.
fn kept_from_one_read(dir: &Path, edits: Vec<(&str, CardEdit)>) -> Vec<String> {
    let (shared, cards, other, _) = on_disk(dir);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap().seen;
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    for (editor, edit) in edits {
        shared.edit_card_later(&cards[0], editor, &seen, edit).unwrap();
        shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    }
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    cards
}

#[test]
fn a_kept_edit_never_goes_on_from_another_editors_change_of_kind() {
    let dir = tempfile::tempdir().unwrap();
    let reversed = CardEdit { kind: Some(CardKind::Reversed), front: None, ..edit_front("") };
    let cards = kept_from_one_read(dir.path(), vec![(EDITOR, reversed), ("editor-b", edit_front("B front"))]);
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    let card = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    assert_eq!((card.kind, card.front.as_str()), (CardKind::Reversed, "France"));
    let (_, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!(why, NotAppliedWhy::ChangedElsewhere);
    assert!(kept.contains("B front"), "{kept}");
}

#[test]
fn a_kept_edit_going_on_from_its_own_save_still_meets_another_editors_change() {
    let dir = tempfile::tempdir().unwrap();
    let back = CardEdit { front: None, back: Some("B back".into()), ..edit_front("") };
    let edits =
        vec![(EDITOR, edit_front("A front")), ("editor-b", back), ("editor-b", edit_front("B front"))];
    let cards = kept_from_one_read(dir.path(), edits);
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    let card = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    assert_eq!((card.front.as_str(), card.back.as_str()), ("A front", "B back"));
    let (_, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!(why, NotAppliedWhy::ChangedElsewhere);
    assert!(kept.contains("B front"), "{kept}");
}

#[test]
fn edits_kept_by_an_older_kata_without_editors_never_overwrite_one_field() {
    let dir = tempfile::tempdir().unwrap();
    let cards = two_editors_kept(dir.path());
    // As an older Kata kept them: no editor named, in the file's version before.
    let path = file(dir.path());
    let mut older: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    older["version"] = 4.into();
    for batch in older["batches"].as_array_mut().unwrap() {
        for item in batch["items"].as_array_mut().unwrap() {
            assert!(item.as_object_mut().unwrap().remove("editor").is_some() || item["kind"] != "edit");
        }
    }
    fs::write(&path, serde_json::to_vec(&older).unwrap()).unwrap();
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    // Each edit is taken as its own editor's: the second front meets the
    // first as a change made since, never overwrites it. The back, a field
    // no earlier edit set, still goes on.
    let card = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap();
    assert_eq!((card.front.as_str(), card.back.as_str()), ("Mine", "Lutèce"));
    assert!(
        matches!(notices.as_slice(), [Notice::EditNotApplied { why: NotAppliedWhy::ChangedElsewhere, .. }]),
        "{notices:?}"
    );
}

#[test]
fn edits_stamped_with_their_tags_are_kept_where_an_older_kata_sets_them_aside() {
    // An edit's stamp now holds eight clocks. A Kata that knows the file's
    // fifth version reads seven, and would drop such an edit unwritten: in a
    // later version, it sets the file aside whole instead.
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut kept = kept_json(dir.path());
    assert!(kept["version"].as_u64().unwrap() > 5, "{kept}");
    // And what that Kata kept, seven clocks to a stamp, is still written.
    kept["version"] = 5.into();
    let seen = kept["batches"][0]["items"][0]["seen"].as_str().unwrap().to_owned();
    kept["batches"][0]["items"][0]["seen"] = seen[..seen.len() / 8 * 7].into();
    fs::write(file(dir.path()), serde_json::to_vec(&kept).unwrap()).unwrap();
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    assert_eq!(notices, []);
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front, "La France");
}

#[test]
fn a_run_of_refused_answers_starts_no_write_past_the_opening_budget() {
    let dir = tempfile::tempdir().unwrap();
    let cards = on_disk(dir.path()).1;
    let card: kata_core::ids::CardId = cards[0].parse().unwrap();
    let answer = |ticket: u64| Kept::Review {
        ticket,
        prompt: kata_core::ids::PromptRef { card, key: "front".parse().unwrap() },
        grade: Grade::Good,
        mode: StudyMode::Flip,
        duration_ms: 1_000,
        at_ms: T0 + i64::try_from(ticket).unwrap(),
    };
    unsaved::keep(&held(dir.path()), Batch::new(), (0..40).map(answer).collect()).unwrap();
    // Card 0 is deleted elsewhere: each answer is refused when written.
    let mut lib = reopened(dir.path());
    lib.delete(EntityRef::Card(card)).unwrap();
    // A disk slow to make a file lasting: the first write and its mark
    // take longer than the 30 ms left once the room for one write is kept.
    let slow = held(dir.path()).full_sync_with(|_| {
        thread::sleep(Duration::from_millis(35));
        Ok(())
    });
    let mut notices = Vec::new();
    let replayed = unsaved::replay_at_open(&slow, &mut lib, &mut notices, Duration::from_millis(80));
    assert_eq!(replayed, Replayed::Paused);
    // Stopped after the first: the rest wait, and the refused one is not
    // tried again.
    assert_eq!(unsaved::waiting(&slow, Some(&lib)), Unsaved { answers: 39, edits: 0, undos: 0 });
    drop(slow);
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(reviews_in(&lib), vec![]);
}

/// Kept: three answers to card 0, and a replay that stopped, as Kata
/// stopping does, just after writing the `n`th, before the file said so.
fn three_kept_written_to(dir: &Path, n: usize) -> Vec<String> {
    let cards = three_kept(dir);
    let crashed = std::panic::catch_unwind(|| {
        let mut lib = reopened(dir);
        unsaved::replay_with(&held(dir), &mut lib, &mut Vec::new(), |step| {
            assert_ne!(step, Step::Written(n), "the crash");
        });
    });
    assert!(crashed.is_err());
    cards
}

#[test]
fn what_still_waits_is_counted_without_a_write_its_mark_shows_done() {
    let dir = tempfile::tempdir().unwrap();
    three_kept_written_to(dir.path(), 0);
    // Opening can't even mark the next: it stops before settling the file.
    let mut beside = file(dir.path()).into_os_string();
    beside.push(".new");
    fs::create_dir(&beside).unwrap();
    let shared = Arc::new(Shared::default());
    shared.use_folder(held(dir.path()));
    let mut lib = reopened(dir.path());
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    assert_eq!(shared.unsaved(), Unsaved { answers: 2, edits: 0, undos: 0 });
}

/// A process spawned has a copy of every file open in this one until it
/// starts, and a lock goes with the open file: for that moment a lock let
/// go here is still held. So a spawn takes this alone, and a test that
/// needs a lock let go to be free at once shares it for its length.
static SPAWNING: RwLock<()> = RwLock::new(());

/// Run `command` to its end while no test needs a lock let go to be free
/// at once.
fn spawned(command: &mut std::process::Command) -> std::io::Result<std::process::ExitStatus> {
    let _alone = SPAWNING.write().unwrap_or_else(PoisonError::into_inner);
    command.status()
}

/// Keeps processes from being spawned while held, for a test that needs a
/// lock let go to be free at once.
fn no_spawning() -> RwLockReadGuard<'static, ()> {
    SPAWNING.read().unwrap_or_else(PoisonError::into_inner)
}

/// Lock `path` against being removed or replaced, as macOS's immutable
/// flag does.
#[cfg(target_os = "macos")]
fn immutable(path: &Path) {
    assert!(spawned(std::process::Command::new("chflags").arg("uchg").arg(path)).unwrap().success());
}

/// Frees `path` of the immutable flag when dropped, however the test ends
/// (but for a kill), so no test leaves a file that can't be removed.
#[cfg(target_os = "macos")]
struct FreedAfter(PathBuf);

#[cfg(target_os = "macos")]
impl Drop for FreedAfter {
    fn drop(&mut self) {
        let _ = spawned(std::process::Command::new("chflags").arg("nouchg").arg(&self.0));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_file_all_written_that_cant_be_removed_never_holds_the_queue_up() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept_written_to(dir.path(), 2);
    let shared = Arc::new(Shared::default());
    shared.use_folder(held(dir.path()));
    let freed = FreedAfter(file(dir.path()));
    immutable(&file(dir.path()));
    let mut lib = reopened(dir.path());
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    shared.review_later(&front(&cards[1]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    let settled = shared.settle_writes(std::time::Duration::from_secs(30));
    drop(freed);
    assert_eq!((settled.saving, settled.failed), (false, None));
    assert_eq!(shared.unsaved(), Unsaved::default());
    assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy", "Hard"]);
    // Told once.
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::NotRemoved { file: UNSAVED_FILE.into() }]));
    assert_eq!(shared.opening_notices(), Ok(vec![]));
}

#[test]
fn writes_kept_whose_folder_sync_failed_are_kept_once_and_let_the_app_go() {
    let dir = tempfile::tempdir().unwrap();
    let (unsynced, cards, other, _) = on_disk(dir.path());
    drop(unsynced);
    // The file is renamed into place, but syncing the folder's names fails.
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(reopened(dir.path())));
    let first = AtomicBool::new(true);
    shared.use_folder(held_syncing(dir.path(), move || {
        if first.swap(false, Ordering::SeqCst) {
            return Err(std::io::Error::other("the disk is full"));
        }
        Ok(())
    }));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    // The writes are in the file: they leave the queue, never to be written
    // from both.
    assert_eq!(shared.quit_anyway(), Ok(()));
    assert!(shared.may_quit());
    assert_eq!(shared.unsaved(), Unsaved::default());
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Good"]);
}

#[test]
fn a_kept_edit_from_a_later_session_meets_its_own_conflict_check() {
    let dir = tempfile::tempdir().unwrap();
    // Session 1 kept an edit of card 0's front to "La France".
    let cards = edit_kept(dir.path());
    // Session 2 opens while the library is busy: the kept edit waits.
    let (shared, other) = opened_with(dir.path());
    // Session 2 reads card 0 (its front still "France") and edits the front.
    let card = shared.with(|lib| commands::card_for_edit(lib, &cards[0])).unwrap().unwrap();
    assert_eq!(card.front, "France");
    shared.edit_card_later(&cards[0], EDITOR, &card.seen, edit_front("Gaul")).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    // Written in session 2, its edit would have met session 1's as a change
    // made since its read: so it does when the next open writes both.
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front, "La France");
    let (front, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!((front, why), ("La France", NotAppliedWhy::ChangedElsewhere));
    assert!(kept.contains("Gaul"), "{kept}");
}

#[test]
fn a_session_kept_twice_is_kept_once() {
    let dir = tempfile::tempdir().unwrap();
    let (holding, cards, other, _) = on_disk(dir.path());
    drop(holding);
    let folder = held(dir.path());
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(reopened(dir.path())));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    let items = shared.unsaved_items();
    other.execute_batch("COMMIT").unwrap();
    // Kept, then kept again, as a retry after a step that failed late does.
    let batch = Batch::new();
    unsaved::keep(&folder, batch, items.clone()).unwrap();
    unsaved::keep(&folder, batch, items.clone()).unwrap();
    // So too a session that couldn't hold the folder, in a file of its own.
    let own = Batch::new();
    unsaved::keep(&unguarded(dir.path()), own, items.clone()).unwrap();
    unsaved::keep(&unguarded(dir.path()), own, items).unwrap();
    let mut lib = reopened(dir.path());
    assert_eq!(unsaved::replay(&folder, &mut lib, &mut Vec::new()), Replayed::Written);
    assert_eq!(grades(&lib), ["Good", "Good"], "each session's answer once");
}

#[test]
fn a_file_removed_whose_folder_sync_failed_is_told_as_written() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // The file is removed, but syncing the folder's names after fails.
    let kept = file(dir.path());
    let folder = held_syncing(dir.path(), move || {
        if kept.exists() { Ok(()) } else { Err(std::io::Error::other("the disk is full")) }
    });
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&folder, &mut lib, &mut notices), Replayed::Written);
    assert_eq!(notices, []);
    assert!(!file(dir.path()).exists());
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

#[cfg(target_os = "macos")]
#[test]
fn kept_writes_all_written_in_session_whose_file_cant_be_removed_hold_nothing_up() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let _freed = FreedAfter(file(dir.path()));
    // Once armed, the file is made immutable as soon as it is stored to
    // write what it holds, naming its log of marks: written, it then can't
    // be removed.
    let armed = Arc::new(AtomicBool::new(false));
    let kept = file(dir.path());
    let arming = Arc::clone(&armed);
    let folder = held_syncing(dir.path(), move || {
        let stored: serde_json::Value = serde_json::from_slice(&fs::read(&kept)?)?;
        if stored["progress"].is_string() && arming.load(Ordering::SeqCst) {
            immutable(&kept);
        }
        Ok(())
    });
    // Opening can't write them yet; the session's queue writes them later.
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(folder);
    let mut lib = reopened(dir.path());
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    armed.store(true, Ordering::SeqCst);
    shared.review_later(&front(&cards[1]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    let settled = shared.settle_writes(std::time::Duration::from_secs(30));
    assert_eq!((settled.saving, settled.failed), (false, None));
    assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy", "Hard"]);
    assert_eq!(shared.kept_written(), [Notice::NotRemoved { file: UNSAVED_FILE.into() }]);
    assert!(file(dir.path()).exists(), "left, written, for the next open to remove");
}

/// A disk that takes no locks at all, as some network homes are.
fn no_locks(_: &std::fs::File) -> Result<(), std::fs::TryLockError> {
    Err(std::fs::TryLockError::Error(std::io::ErrorKind::Unsupported.into()))
}

/// The data folder `dir` on a disk that takes no locks, as a Kata opening holds it.
fn held_without_locks(dir: &Path) -> Result<DataFolder, kata_app::data_folder::NotHeld> {
    DataFolder::hold_in(dir, &[&locks(dir)], no_locks)
}

/// The data folder `dir` where no lock of any kind can be had: its disk
/// takes none, and the folder for this machine's locks can't be made.
fn unguarded(dir: &Path) -> DataFolder {
    let nowhere = dir.join("library.kata").join("locks");
    let folder = DataFolder::hold_in(dir, &[&nowhere], no_locks).unwrap();
    assert!(!folder.is_held(), "unguarded, the library still opens");
    folder
}

#[test]
fn a_disk_that_takes_no_locks_is_still_held_and_writes_what_was_kept() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    let shared = Arc::new(Shared::default());
    let folder = held_without_locks(dir.path()).unwrap();
    assert!(folder.is_held(), "by the lock on this machine");
    shared.use_folder(folder);
    let mut lib = reopened(dir.path());
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    assert_eq!(shared.opening_notices(), Ok(vec![]));
    assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy"]);
    assert!(!file(dir.path()).exists());
    // Another Kata on this machine is refused while this one runs.
    assert!(matches!(held_without_locks(dir.path()), Err(kata_app::data_folder::NotHeld::Elsewhere)));
    drop(shared);
}

#[test]
fn a_kata_whose_folder_lock_fails_is_still_kept_out_by_one_that_holds() {
    use kata_app::data_folder::NotHeld;
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    // One holds by the folder's lock; another's lock on it fails outright.
    let hold = || DataFolder::hold_in(dir.path(), &[&locks(dir.path())], std::fs::File::try_lock);
    let first = hold().unwrap();
    assert!(matches!(held_without_locks(dir.path()), Err(NotHeld::Elsewhere)));
    drop(first);
    // And the other way about.
    let first = held_without_locks(dir.path()).unwrap();
    assert!(matches!(hold(), Err(NotHeld::Elsewhere)));
    drop(first);
    // Nothing is left behind to wait on: the next opens at once.
    let started = std::time::Instant::now();
    drop(hold().unwrap());
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn a_lock_that_fails_in_passing_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut failed = false;
    let once = move |f: &std::fs::File| {
        if std::mem::replace(&mut failed, true) {
            f.try_lock()
        } else {
            Err(std::fs::TryLockError::Error(std::io::Error::other("no locks free just now")))
        }
    };
    let folder = DataFolder::hold_in(dir.path(), &[&locks(dir.path())], once).unwrap();
    assert!(folder.is_held());
    let refused = Shared::default().hold_folder(dir.path(), &locks(dir.path())).unwrap_err();
    assert_eq!(refused.reason, kata_app::state::OpenFailure::Locked);
}

#[test]
fn with_no_guard_at_all_quitting_anyway_keeps_under_a_name_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let kept = fs::read(file(dir.path())).unwrap();
    let unguarded = || {
        let shared = Arc::new(Shared::default());
        shared.use_folder(unguarded(dir.path()));
        let mut lib = reopened(dir.path());
        shared.replay_kept_within(&mut lib, WHOLE);
        shared.opener().finish(Ok(lib));
        shared
    };
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    for grade in [Grade::Hard, Grade::Easy] {
        let shared = unguarded();
        // What was kept is told of, never written, and left as it was.
        assert_eq!(shared.opening_notices(), Ok(vec![Notice::KeptWaiting]));
        assert_eq!(
            serde_json::to_value(Notice::KeptWaiting).unwrap(),
            serde_json::json!({ "kind": "keptWaiting" })
        );
        assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), Vec::<String>::new());
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        shared.hold_writer();
        shared.review_later(&front(&cards[1]), grade, StudyMode::Flip, 1_000).unwrap();
        assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
        assert_eq!(shared.quit_anyway(), Ok(()));
        other.execute_batch("COMMIT").unwrap();
    }
    assert_eq!(fs::read(file(dir.path())).unwrap(), kept, "never touched unguarded");
    // Once Kata can hold the folder, everything kept is written, in order.
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let of = |card: &str| -> Vec<String> {
        reviews_in(&lib).into_iter().filter(|r| r.0 == card).map(|r| r.1).collect()
    };
    assert_eq!(of(&cards[0]), ["Again", "Good", "Easy"]);
    assert_eq!(of(&cards[1]), ["Hard", "Easy"]);
    let left: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("unsaved-writes"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

#[test]
fn unguarded_writes_whose_folder_sync_failed_are_kept_once_and_let_the_app_go() {
    let dir = tempfile::tempdir().unwrap();
    let (holding, cards, other, _) = on_disk(dir.path());
    drop(holding);
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(reopened(dir.path())));
    // Kept in a file of its own, renamed into place, but the folder's sync fails.
    let first = AtomicBool::new(true);
    shared.use_folder(unguarded(dir.path()).syncing_with(move |_| {
        if first.swap(false, Ordering::SeqCst) {
            return Err(std::io::Error::other("the disk is full"));
        }
        Ok(())
    }));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    assert!(shared.may_quit());
    assert_eq!(shared.unsaved(), Unsaved::default());
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Good"], "written once");
}

/// The kept file in `dir`, as JSON.
fn kept_json(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(file(dir)).unwrap()).unwrap()
}

#[test]
fn what_this_kata_doesnt_know_in_the_kept_file_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // A later Kata of the same version added fields this one doesn't know.
    let mut kept = kept_json(dir.path());
    kept["alsoNew"] = serde_json::json!([true]);
    kept["batches"][0]["somethingNew"] = serde_json::json!(1);
    fs::write(file(dir.path()), serde_json::to_vec(&kept).unwrap()).unwrap();
    // Rewritten as the replay goes, then stopped, they stand as they were.
    let rewritten = AtomicBool::new(false);
    let crashed = std::panic::catch_unwind(|| {
        let mut lib = reopened(dir.path());
        unsaved::replay_with(&held(dir.path()), &mut lib, &mut Vec::new(), |step| {
            if step == Step::Marked(0) {
                rewritten.store(true, Ordering::SeqCst);
            }
            assert_ne!(step, Step::Written(0), "the crash");
        });
    });
    assert!(crashed.is_err(), "the replay reached the crash");
    assert!(rewritten.load(Ordering::SeqCst), "the file was rewritten before it");
    let now = kept_json(dir.path());
    assert_eq!(
        (&now["alsoNew"], &now["batches"][0]["somethingNew"]),
        (&kept["alsoNew"], &kept["batches"][0]["somethingNew"])
    );
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

#[test]
fn a_kept_file_of_the_first_layout_is_written_as_kept() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // The first layout: one list of writes, no batches.
    let kept = kept_json(dir.path());
    let first = serde_json::json!({ "version": 1, "items": kept["batches"][0]["items"] });
    fs::write(file(dir.path()), serde_json::to_vec(&first).unwrap()).unwrap();
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    assert_eq!(notices, []);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
    assert_ne!(kept["version"], 1, "the batches layout has its own version");
}

#[test]
fn sessions_kept_apart_are_written_in_the_order_they_began() {
    let dir = tempfile::tempdir().unwrap();
    let (holding, cards, other, _) = on_disk(dir.path());
    drop(holding);
    // Two sessions that couldn't hold the folder: the later begun quits first.
    let begun = |at: i64| {
        let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(at))));
        shared.use_folder(unguarded(dir.path()));
        shared.opener().finish(Ok(reopened(dir.path())));
        shared
    };
    let (earlier, later) = (begun(T0 + DAY), begun(T0 + DAY + 5));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    for (shared, grade) in [(&earlier, Grade::Hard), (&later, Grade::Easy)] {
        shared.hold_writer();
        shared.review_later(&front(&cards[0]), grade, StudyMode::Flip, 1_000).unwrap();
    }
    for shared in [&later, &earlier] {
        assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
        assert_eq!(shared.quit_anyway(), Ok(()));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    other.execute_batch("COMMIT").unwrap();
    drop((earlier, later));
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Hard", "Easy"]);
}

/// How long replaying `n` kept answers takes at open. Run by hand:
/// `cargo test -p kata-app --test quitting -- --ignored --nocapture replaying_many`.
#[test]
#[ignore = "a measurement, not a check"]
fn replaying_many_kept_answers_takes() {
    for n in [100_u64, 400] {
        let dir = tempfile::tempdir().unwrap();
        let (shared, cards, _other, _) = on_disk(dir.path());
        drop(shared);
        let card: kata_core::ids::CardId = cards[0].parse().unwrap();
        let prompt = kata_core::ids::PromptRef { card, key: "front".parse().unwrap() };
        let at = |i: u64| T0 + i64::try_from(i).unwrap();
        let items = (0..n)
            .map(|i| Kept::Review {
                ticket: i,
                prompt,
                grade: Grade::Good,
                mode: StudyMode::Flip,
                duration_ms: 1_000,
                at_ms: at(i),
            })
            .collect();
        unsaved::keep(&held(dir.path()), Batch::new(), items).unwrap();
        let mut lib = reopened(dir.path());
        let started = std::time::Instant::now();
        assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
        let took = started.elapsed();
        assert_eq!(grades(&lib).len(), usize::try_from(n).unwrap());
        eprintln!("{n} kept answers replayed in {took:?}");
        // Opening, which writes what it can in its budget.
        let dir = tempfile::tempdir().unwrap();
        let (holding, cards, _other, _) = on_disk(dir.path());
        drop(holding);
        many_kept(dir.path(), &cards[0], n);
        let mut lib = reopened(dir.path());
        let started = std::time::Instant::now();
        assert_eq!(
            unsaved::replay_at_open(&held(dir.path()), &mut lib, &mut Vec::new(), unsaved::OPENING_BUDGET),
            Replayed::Paused
        );
        eprintln!("opening with {n} kept answers waited {:?}", started.elapsed());
    }
}

/// The data folder `dir`, held, on a disk that refuses to write through
/// to the drive, as SMB and some network disks do (`ENOTSUP`, on macOS).
#[cfg(target_os = "macos")]
fn held_refusing_full_sync(dir: &Path) -> DataFolder {
    held(dir).full_sync_with(|_| Err(std::io::Error::from_raw_os_error(45)))
}

#[cfg(target_os = "macos")]
#[test]
fn a_disk_that_refuses_to_write_through_still_keeps_and_writes() {
    let dir = tempfile::tempdir().unwrap();
    let (holding, cards, other, _) = on_disk(dir.path());
    drop(holding);
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(reopened(dir.path())));
    shared.use_folder(held_refusing_full_sync(dir.path()));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()), "kept, synced as the disk allows");
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    let mut lib = reopened(dir.path());
    assert_eq!(
        unsaved::replay(&held_refusing_full_sync(dir.path()), &mut lib, &mut Vec::new()),
        Replayed::Written
    );
    assert_eq!(grades(&lib), ["Good"]);
}

/// The data folder `dir`, held, the folder syncs counted in `failing`
/// (from 1) failing.
fn held_failing_syncs(dir: &Path, failing: &'static [usize]) -> DataFolder {
    let count = Mutex::new(0);
    held_syncing(dir, move || {
        let mut count = count.lock().unwrap();
        *count += 1;
        if failing.contains(&count) { Err(std::io::Error::other("the disk is full")) } else { Ok(()) }
    })
}

#[test]
fn a_file_set_aside_whose_folder_sync_failed_is_told() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(file(dir.path()), br#"{"version": 99, "batches": []}"#).unwrap();
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let mut notices = Vec::new();
    let replayed = unsaved::replay(&held_failing_syncs(dir.path(), &[1]), &mut lib, &mut notices);
    assert!(matches!(replayed, Replayed::SetAside(_)), "{replayed:?}");
    let [Notice::SetAside { file: aside }] = notices.as_slice() else { panic!("{notices:?}") };
    assert!(dir.path().join(aside).exists());
}

#[test]
fn an_edit_kept_aside_whose_folder_sync_failed_is_told_where() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    // The syncs of the file and its log of marks go through; the next,
    // after the edit is kept aside, fails.
    let mut notices = Vec::new();
    let replayed = unsaved::replay(&held_failing_syncs(dir.path(), &[3]), &mut lib, &mut notices);
    assert_eq!(replayed, Replayed::Written);
    let (_, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!(why, NotAppliedWhy::ChangedElsewhere);
    assert!(kept.contains("La France"), "{kept}");
}

#[test]
fn a_kept_edit_whose_usual_copy_cant_be_written_is_kept_aside_under_a_name_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    // The file of edits not applied can't be written, for good: a folder
    // stands where it is written before it is renamed into place.
    let mut beside = dir.path().join(unsaved::NOT_APPLIED_FILE).into_os_string();
    beside.push(".new");
    fs::create_dir(&beside).unwrap();
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    // Kept aside all the same, beside it, and told where.
    let [Notice::EditNotApplied { front, why, kept_in: Some(kept_in) }] = notices.as_slice() else {
        panic!("{notices:?}")
    };
    assert_eq!((front.as_str(), *why), ("Francia", NotAppliedWhy::ChangedElsewhere));
    let stem = unsaved::NOT_APPLIED_FILE.strip_suffix(".json").unwrap();
    assert!(
        kept_in.starts_with(&format!("{stem}.edit-"))
            && Path::new(kept_in).extension() == Some("json".as_ref())
    );
    let kept = fs::read_to_string(dir.path().join(kept_in)).unwrap();
    assert!(kept.contains("La France") && kept.contains(&cards[0]), "{kept}");
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front, "Francia");
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut Vec::new()), Replayed::Nothing);
}

#[test]
fn a_kept_edit_kept_under_a_name_of_its_own_is_kept_once_however_often_replay_stops() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    drop(lib);
    let mut beside = dir.path().join(unsaved::NOT_APPLIED_FILE).into_os_string();
    beside.push(".new");
    fs::create_dir(&beside).unwrap();
    // Kata stops just after the edit is kept aside, twice, before the file
    // says so: each replay meets the same edit again.
    for _ in 0..2 {
        let crashed = std::panic::catch_unwind(|| {
            let mut lib = reopened(dir.path());
            unsaved::replay_with(&held(dir.path()), &mut lib, &mut Vec::new(), |step| {
                assert_ne!(step, Step::Written(0), "the crash");
            });
        });
        assert!(crashed.is_err());
    }
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    let [Notice::EditNotApplied { kept_in: Some(kept_in), .. }] = notices.as_slice() else {
        panic!("{notices:?}")
    };
    let stem = unsaved::NOT_APPLIED_FILE.strip_suffix(".json").unwrap();
    let copies: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&format!("{stem}.edit-")))
        .collect();
    assert_eq!(copies, std::slice::from_ref(kept_in), "one copy of the one edit");
}

#[cfg(target_os = "macos")]
#[test]
fn a_kept_edit_no_copy_of_which_can_be_written_waits_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let mut lib = reopened(dir.path());
    let seen = commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &cards[0], &seen, edit_front("Francia")).unwrap();
    // Once it is marked, nothing new can be made in the data folder.
    let freed = FreedAfter(dir.path().to_owned());
    let mut notices = Vec::new();
    let replayed = unsaved::replay_with(&held(dir.path()), &mut lib, &mut notices, |step| {
        if step == Step::Marked(0) {
            immutable(dir.path());
        }
    });
    assert!(
        matches!(&replayed, Replayed::Stopped(why) if why.contains("couldn't be kept aside")),
        "{replayed:?}"
    );
    assert_eq!(notices, vec![]);
    assert!(fs::read_to_string(file(dir.path())).unwrap().contains("La France"), "still kept");
    // Once it can be written, the edit is kept aside and told of.
    drop(freed);
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&held(dir.path()), &mut lib, &mut notices), Replayed::Written);
    let (front, why, kept) = one_not_applied(dir.path(), &notices);
    assert_eq!((front, why), ("Francia", NotAppliedWhy::ChangedElsewhere));
    assert!(kept.contains("La France"), "{kept}");
    assert_eq!(commands::card_for_edit(&lib, &cards[0]).unwrap().unwrap().front, "Francia");
}

#[test]
fn writes_gathered_whose_folder_sync_failed_are_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let (holding, cards, other, _) = on_disk(dir.path());
    drop(holding);
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(reopened(dir.path())));
    shared.use_folder(unguarded(dir.path()));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    // Gathered into the shared file, but the folder's syncs after fail: not
    // written until the file surely lasts, then once.
    let mut lib = reopened(dir.path());
    assert!(matches!(
        unsaved::replay(&held_failing_syncs(dir.path(), &[1, 2]), &mut lib, &mut Vec::new()),
        Replayed::Stopped(_)
    ));
    assert_eq!(grades(&lib), Vec::<String>::new());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Nothing);
    assert_eq!(grades(&lib), ["Good"]);
}

/// An answer kept in a file of its own in `dir`, then taken into the file
/// there by an open whose folder sync failed: the file holds its batch
/// and names the file it came from, which still stands. That file, and
/// the library.
fn taken_in_but_standing(dir: &Path) -> (PathBuf, Library) {
    let own = kept_in_own_file(dir);
    let mut lib = reopened(dir);
    let replayed = unsaved::replay(&held_failing_syncs(dir, &[1, 2]), &mut lib, &mut Vec::new());
    assert!(matches!(replayed, Replayed::Stopped(_)), "{replayed:?}");
    assert!(own.exists());
    (own, lib)
}

const ONE_ANSWER: Unsaved = Unsaved { answers: 1, edits: 0, undos: 0 };

#[test]
fn an_answer_in_the_file_and_in_its_own_file_still_standing_waits_once() {
    let dir = tempfile::tempdir().unwrap();
    let (_, lib) = taken_in_but_standing(dir.path());
    assert_eq!(unsaved::waiting(&held(dir.path()), Some(&lib)), ONE_ANSWER);
}

#[test]
fn a_file_taken_in_and_written_that_still_stands_waits_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let (own, mut lib) = taken_in_but_standing(dir.path());
    // The next open writes its answer, but can't remove its file yet.
    let replayed = unsaved::replay(&held_failing_syncs(dir.path(), &[1]), &mut lib, &mut Vec::new());
    assert_eq!(replayed, Replayed::Written);
    assert!(own.exists());
    assert_eq!(grades(&lib), ["Good"]);
    assert_eq!(unsaved::waiting(&held(dir.path()), Some(&lib)), Unsaved::default());
}

#[test]
fn a_batch_in_the_file_waits_once_even_if_the_file_doesnt_name_where_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let (_, lib) = taken_in_but_standing(dir.path());
    // No path stores the file so; should one, the batch still waits once.
    let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(file(dir.path())).unwrap()).unwrap();
    assert!(stored.as_object_mut().unwrap().remove("gathered").is_some());
    fs::write(file(dir.path()), serde_json::to_vec(&stored).unwrap()).unwrap();
    assert_eq!(unsaved::waiting(&held(dir.path()), Some(&lib)), ONE_ANSWER);
}

/// An answer kept by a session that couldn't hold the folder `dir`, in a
/// file of its own there: that file.
fn kept_in_own_file(dir: &Path) -> PathBuf {
    let (holding, cards, other, _) = on_disk(dir);
    drop(holding);
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(reopened(dir)));
    shared.use_folder(unguarded(dir));
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.hold_writer();
    shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
    assert_eq!(shared.quit_anyway(), Ok(()));
    other.execute_batch("COMMIT").unwrap();
    drop(shared);
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("unsaved-writes.batch-"))
        .unwrap()
}

#[test]
fn a_file_taken_in_stays_named_until_its_removal_surely_lasts() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let name = own.file_name().unwrap().to_string_lossy().into_owned();
    let id = name.trim_start_matches("unsaved-writes.batch-").trim_end_matches(".json").to_owned();
    // Taken in, and its file removed, but the folder's sync after fails:
    // should the removal not last, the file must still name it as taken in.
    let named = Mutex::new(None);
    let mut lib = reopened(dir.path());
    let replayed =
        unsaved::replay_with(&held_failing_syncs(dir.path(), &[2]), &mut lib, &mut Vec::new(), |step| {
            if step == Step::Marked(0) {
                let stored: serde_json::Value =
                    serde_json::from_slice(&fs::read(file(dir.path())).unwrap()).unwrap();
                *named.lock().unwrap() = Some(stored["gathered"].clone());
            }
        });
    assert!(!own.exists());
    assert_eq!(named.into_inner().unwrap(), Some(serde_json::json!([id])));
    assert_eq!(replayed, Replayed::Written);
    assert_eq!(grades(&lib), ["Good"]);
}

#[cfg(target_os = "macos")]
#[test]
fn answers_in_a_sessions_own_file_left_as_it_was_are_counted_as_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let _freed = FreedAfter(own.clone());
    immutable(&own);
    let folder = held(dir.path());
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&folder, &mut lib, &mut notices), Replayed::Written);
    assert!(matches!(notices.as_slice(), [Notice::LeftAsItWas { .. }]), "{notices:?}");
    // Its answer isn't written: its card must not be offered again.
    assert_eq!(unsaved::waiting(&folder, Some(&lib)), Unsaved { answers: 1, edits: 0, undos: 0 });
}

#[cfg(target_os = "macos")]
#[test]
fn a_sessions_own_file_that_cant_be_moved_is_left_for_later_and_holds_nothing_up() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let freed = FreedAfter(own.clone());
    immutable(&own);
    // Left, told once, and never in the way: the session writes on.
    let folder = held(dir.path());
    let mut lib = reopened(dir.path());
    let mut notices = Vec::new();
    assert_eq!(unsaved::replay(&folder, &mut lib, &mut notices), Replayed::Written);
    let name = own.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(notices, [Notice::LeftAsItWas { file: name }]);
    let mut again = Vec::new();
    assert_eq!(unsaved::replay(&folder, &mut lib, &mut again), Replayed::Nothing);
    assert_eq!(again, []);
    assert_eq!(grades(&lib), Vec::<String>::new(), "not written while its file stays");
    // Freed, the next open writes it, once.
    drop((freed, folder));
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Nothing);
    assert_eq!(grades(&lib), ["Good"]);
}

#[cfg(target_os = "macos")]
#[test]
fn a_folder_spelt_another_way_is_still_held_by_one_kata() {
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    let first = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    assert!(first.is_held());
    // The same folder through the system's firmlink, as some paths reach it.
    let other = Path::new("/System/Volumes/Data")
        .join(fs::canonicalize(dir.path()).unwrap().strip_prefix("/").unwrap());
    assert!(other.exists());
    let second = DataFolder::hold_in(&other, &[locks.path()], no_locks);
    assert!(matches!(second, Err(kata_app::data_folder::NotHeld::Elsewhere)), "{second:?}");
}

/// Empty `locks`, as a cleaner emptying the cache folder does.
fn emptied(locks: &Path) {
    for entry in fs::read_dir(locks).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
}

#[test]
fn a_lock_on_this_machine_deleted_under_kata_is_taken_again() {
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    let first = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    emptied(locks.path());
    assert!(first.is_held(), "taken again");
    let second = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks);
    assert!(matches!(second, Err(kata_app::data_folder::NotHeld::Elsewhere)), "{second:?}");
}

#[test]
fn a_lock_on_this_machine_deleted_and_taken_by_another_kata_leaves_this_one_unguarded() {
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    let first = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    emptied(locks.path());
    let second = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    assert!(second.is_held());
    assert!(!first.is_held(), "another Kata holds it now");
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    assert_eq!(unsaved::replay(&first, &mut lib, &mut Vec::new()), Replayed::Unguarded);
}

/// The data folder `dir` held as a Kata opening holds it, with `lock`,
/// looking at once to take it back from another Kata it stood down for.
fn held_looking_at_once(
    dir: &Path,
    locks: &Path,
    lock: impl FnMut(&std::fs::File) -> Result<(), std::fs::TryLockError> + Send + 'static,
) -> DataFolder {
    DataFolder::hold_in(dir, &[locks], lock).unwrap().retaking_every(Duration::ZERO)
}

/// A disk whose locks fail while a Kata opens (every try), and work after.
fn failing_while_opening() -> impl FnMut(&std::fs::File) -> Result<(), std::fs::TryLockError> + Send + 'static
{
    let mut tries = 0;
    move |file| {
        tries += 1;
        if tries <= 3 { no_locks(file) } else { std::fs::File::try_lock(file) }
    }
}

#[test]
fn a_lock_lost_to_another_kata_is_taken_back_once_that_one_lets_go() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    let first = held_looking_at_once(dir.path(), locks.path(), no_locks);
    emptied(locks.path());
    let second = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    assert!(!first.is_held(), "another Kata holds it now");
    assert!(!first.is_held(), "still theirs");
    drop(second);
    assert!(first.is_held(), "taken back");
    let third = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks);
    assert!(matches!(third, Err(kata_app::data_folder::NotHeld::Elsewhere)), "{third:?}");
}

/// Run `f` while the folder `locks` can't be used: a file stands at its
/// path, so no lock in it can be made. The folder is made again after.
fn with_locks_unusable<T>(locks: &Path, f: impl FnOnce() -> T) -> T {
    fs::remove_dir_all(locks).unwrap();
    fs::write(locks, b"").unwrap();
    let out = f();
    fs::remove_file(locks).unwrap();
    fs::create_dir(locks).unwrap();
    out
}

#[test]
fn a_lock_that_cant_be_taken_back_is_tried_again_later() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    let locks = locks.path().join("locks");
    fs::create_dir(&locks).unwrap();
    let first = held_looking_at_once(dir.path(), &locks, no_locks);
    emptied(&locks);
    let second = DataFolder::hold_in(dir.path(), &[&locks], no_locks).unwrap();
    assert!(!first.is_held(), "another Kata holds it now");
    drop(second);
    // The other lets go, but taking it back fails once, as a disk fault does.
    assert!(!with_locks_unusable(&locks, || first.is_held()));
    assert!(first.is_held(), "taken back once the fault clears");
}

#[test]
fn a_deleted_lock_that_cant_be_made_again_is_tried_again_later() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    let locks = locks.path().join("locks");
    fs::create_dir(&locks).unwrap();
    let first = held_looking_at_once(dir.path(), &locks, no_locks);
    // A cleaner deletes it, and making it again fails once, as a disk fault does.
    assert!(!with_locks_unusable(&locks, || first.is_held()));
    assert!(first.is_held(), "made again once the fault clears");
    let second = DataFolder::hold_in(dir.path(), &[&locks], no_locks);
    assert!(matches!(second, Err(kata_app::data_folder::NotHeld::Elsewhere)), "{second:?}");
}

#[test]
fn a_lock_lost_is_never_taken_back_while_another_kata_holds_the_folders_own() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    // This one's folder lock failed as it opened: it holds the local ones only.
    let first = held_looking_at_once(dir.path(), locks.path(), failing_while_opening());
    emptied(locks.path());
    let second = DataFolder::hold_in(dir.path(), &[locks.path()], std::fs::File::try_lock).unwrap();
    assert!(!first.is_held(), "another Kata holds it now");
    // A cleaner empties the local locks again: the other still holds the folder's own.
    emptied(locks.path());
    assert!(!first.is_held(), "still theirs by the folder's own lock");
    assert!(second.is_held());
    drop(second);
    assert!(first.is_held(), "taken back once that one lets go");
}

#[test]
fn a_deleted_lock_is_never_taken_again_while_another_kata_holds_the_folders_own() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // This one's folder lock failed as it opened: it holds the local ones only.
    let first = held_looking_at_once(dir.path(), here.path(), failing_while_opening());
    // Another Kata, its local locks in other folders, holds the folder's own.
    let second = DataFolder::hold_in(dir.path(), &[there.path()], std::fs::File::try_lock).unwrap();
    assert!(second.is_held());
    // A cleaner empties this one's local folder.
    emptied(here.path());
    assert!(!first.is_held(), "the other holds it by the folder's own lock");
    drop(second);
    assert!(first.is_held(), "taken back once that one lets go");
}

#[test]
fn a_kata_stood_down_where_the_folders_lock_errors_looks_again_once_a_second_without_pausing() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    // The folder's disk errors on every lock asked of it.
    let asked = Arc::new(AtomicU32::new(0));
    let counted = {
        let asked = Arc::clone(&asked);
        move |file: &std::fs::File| {
            asked.fetch_add(1, Ordering::SeqCst);
            no_locks(file)
        }
    };
    let first = DataFolder::hold_in(dir.path(), &[locks.path()], counted).unwrap();
    // A cleaner empties the local folder, and another Kata takes the lock there.
    emptied(locks.path());
    let second = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    let opened = asked.load(Ordering::SeqCst);
    let started = Instant::now();
    assert!(!first.is_held(), "stood down");
    let looked = asked.load(Ordering::SeqCst);
    assert!(looked > opened, "the folder's lock is asked of its own disk");
    for _ in 0..20 {
        assert!(!first.is_held());
    }
    assert_eq!(asked.load(Ordering::SeqCst), looked, "not asked again within the second");
    // Two pauses of 50 ms would be one look paused between its tries.
    assert!(started.elapsed() < Duration::from_millis(90), "never paused: {:?}", started.elapsed());
    // Once that one lets go, the next look a second on takes it back.
    drop(second);
    thread::sleep(Duration::from_millis(1100));
    assert!(first.is_held(), "taken back");
    assert!(asked.load(Ordering::SeqCst) > looked);
}

#[test]
fn a_replay_that_loses_the_folder_after_its_last_write_leaves_the_file_to_its_holder() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    let first = held_looking_at_once(dir.path(), locks.path(), no_locks);
    let mut lib = reopened(dir.path());
    // Once the last is written, another Kata takes the folder.
    let mut second = None;
    let ended = unsaved::replay_with(&first, &mut lib, &mut Vec::new(), |step| {
        if step == Step::Written(2) {
            emptied(locks.path());
            second = Some(DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap());
        }
    });
    assert_eq!(ended, Replayed::Unguarded);
    assert!(file(dir.path()).exists(), "the file is the other Kata's to tidy now");
    // Once it lets go, the file is found written, and nothing twice.
    drop(second);
    assert_eq!(unsaved::replay(&first, &mut lib, &mut Vec::new()), Replayed::Written);
    assert!(!file(dir.path()).exists());
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

#[test]
fn kept_answers_stopped_by_another_kata_say_so_and_are_written_once_it_lets_go() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let locks = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // Opened while the library is busy, on a disk that takes no locks.
    let clock = ManualClock::new(T0 + DAY);
    let shared = Arc::new(Shared::with_clock(Box::new(clock.clone())));
    shared.use_folder(held_looking_at_once(dir.path(), locks.path(), no_locks));
    let mut lib = Library::open(&dir.path().join("library.kata"), Box::new(clock)).unwrap();
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    assert!(shared.settle_writes(std::time::Duration::from_secs(60)).failed.is_some());
    // Its lock is deleted, and another Kata takes the folder.
    emptied(locks.path());
    let second = DataFolder::hold_in(dir.path(), &[locks.path()], no_locks).unwrap();
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    assert!(shared.settle_writes(std::time::Duration::from_secs(60)).failed.is_some());
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: true, unlocked: 0 }));
    // Once that one lets go, Try again takes the folder back and writes them.
    drop(second);
    shared.retry_writes();
    assert_eq!(shared.after_writes(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy"]);
}

#[test]
fn kept_answers_an_unguarded_open_cant_write_pause_study_until_try_again_writes_them() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // No lock of any kind can be had while it opens: the disk takes none,
    // and this machine's lock folder can't be used just then.
    let locks = locks(dir.path());
    fs::create_dir_all(&locks).unwrap();
    let shared = with_locks_unusable(&locks, || {
        let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
        shared.use_folder(held_looking_at_once(dir.path(), &locks, no_locks));
        let mut lib = reopened(dir.path());
        shared.replay_kept_within(&mut lib, WHOLE);
        shared.opener().finish(Ok(lib));
        assert_eq!(shared.opening_notices(), Ok(vec![Notice::KeptWaiting]));
        // Study would offer card 0 again: reads that offer cards say the
        // answers wait; reads that only show the library answer all the same.
        let read = shared.after_writes(|_| Ok(()));
        assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 }));
        assert_eq!(shared.after_own_writes(|lib| Ok(grades(lib))), Ok(vec![]));
        shared
    });
    // Try again takes the folder, now it can, and writes them.
    shared.retry_writes();
    assert_eq!(shared.after_writes(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy"]);
}

/// Opened on `dir`'s kept writes without holding its folder alone: told
/// they wait, and this session's own answer to card 1 queued since.
fn opened_unguarded_answering(dir: &Path, cards: &[String]) -> Arc<Shared> {
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(unguarded(dir));
    let mut lib = reopened(dir);
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::KeptWaiting]));
    shared.review_later(&front(&cards[1]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    shared
}

/// The grades of card `card`'s answers written so far.
fn grades_of(shared: &Shared, card: &str) -> Vec<String> {
    let card = card.to_owned();
    shared
        .after_own_writes(move |lib| {
            Ok(reviews_in(lib).into_iter().filter(|r| r.0 == card).map(|r| r.1).collect())
        })
        .unwrap()
}

#[test]
fn kept_answers_an_unguarded_open_cant_write_pause_only_reads_that_offer_cards() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let shared = opened_unguarded_answering(dir.path(), &cards);
    // This session's own writes go on: its answer, and an edit.
    assert_eq!(grades_of(&shared, &cards[1]), ["Good"]);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[1])).unwrap().unwrap().seen;
    shared.edit_card_later(&cards[1], EDITOR, &seen, edit_front("Espagne")).unwrap();
    assert!(matches!(shared.flush_edit(&cards[1], EDITOR), Ok(Some(_))));
    assert_eq!(shared.with(|lib| commands::card_for_edit(lib, &cards[1])).unwrap().unwrap().front, "Espagne");
    // Only reads that offer cards wait, for the kept answers alone.
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 }));
    // Try again while the folder still isn't held alone: they wait as they
    // did, and nothing has failed.
    shared.retry_writes();
    assert_eq!(shared.settle_writes(Duration::from_secs(60)).failed, None);
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 }));
    shared.review_later(&front(&cards[1]), Grade::Easy, StudyMode::Flip, 2_000).unwrap();
    assert_eq!(grades_of(&shared, &cards[1]), ["Good", "Easy"]);
}

#[test]
fn a_try_again_between_catching_up_and_counting_kept_answers_still_pauses_study() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let shared = opened_unguarded_answering(dir.path(), &cards);
    assert_eq!(grades_of(&shared, &cards[1]), ["Good"]);
    // Try again comes just as a read that offers cards has caught up: the
    // kept answers are the writer's now, not yet written.
    shared.hold_writer();
    let again = Arc::clone(&shared);
    shared.once_caught_up(move || again.retry_writes());
    let read = shared.after_writes(|lib| Ok(grades(lib)));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 }));
    // Still not the folder's alone: they wait as they did.
    shared.release_writer();
    assert_eq!(shared.settle_writes(Duration::from_secs(60)).failed, None);
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 }));
}

#[test]
fn kept_answers_an_unguarded_open_cant_write_never_stop_another_card_being_opened_to_edit() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let shared = opened_unguarded_answering(dir.path(), &cards);
    // The kept answers are all card 0's: card 1 opens.
    let open =
        |shared: &Shared| shared.reading_to_edit(&cards[1], |lib| commands::card_for_edit(lib, &cards[1]));
    let card = open(&shared).unwrap().unwrap();
    assert_eq!(card.front, "Spain");
    // The editor's own edit, queued, is written before the card is read again.
    shared.edit_card_later(&cards[1], EDITOR, &card.seen, edit_front("Espagne")).unwrap();
    assert_eq!(open(&shared).unwrap().unwrap().front, "Espagne");
    // Reads that offer cards still wait for the kept answers.
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 }));
}

#[test]
fn a_card_with_kept_answers_waiting_opens_to_edit_once_they_are_written() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let open =
        |shared: &Shared| shared.reading_to_edit(&cards[0], |lib| commands::card_for_edit(lib, &cards[0]));
    let locks = locks(dir.path());
    fs::create_dir_all(&locks).unwrap();
    let shared = with_locks_unusable(&locks, || {
        let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
        shared.use_folder(held_looking_at_once(dir.path(), &locks, no_locks));
        let mut lib = reopened(dir.path());
        shared.replay_kept_within(&mut lib, WHOLE);
        shared.opener().finish(Ok(lib));
        assert_eq!(shared.opening_notices(), Ok(vec![Notice::KeptWaiting]));
        // An edit could change what the kept answers answer, so the card
        // waits for them, as study does.
        assert_eq!(
            open(&shared),
            Err(CommandError::AnswersWaiting { answers: 3, elsewhere: false, unlocked: 3 })
        );
        shared
    });
    // Try again takes the folder and writes them: then the card opens, and
    // an edit of it lands after the answers given before it.
    shared.retry_writes();
    let card = open(&shared).unwrap().unwrap();
    let cloze = CardEdit {
        kind: Some(CardKind::Cloze),
        front: Some("{{c1::France}} is a country".into()),
        ..edit_front("")
    };
    shared.edit_card_later(&cards[0], EDITOR, &card.seen, cloze).unwrap();
    assert!(matches!(shared.flush_edit(&cards[0], EDITOR), Ok(Some(_))));
    assert_eq!(shared.after_own_writes(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy"]);
}

#[test]
fn only_the_kept_answers_are_said_to_wait_for_the_lock_beside_this_sessions_own_that_failed() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let shared = opened_unguarded_answering(dir.path(), &cards);
    assert_eq!(grades_of(&shared, &cards[1]), ["Good"]);
    // This session's own answer fails to write, as a busy disk does.
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.review_later(&front(&cards[1]), Grade::Easy, StudyMode::Flip, 2_000).unwrap();
    assert!(shared.settle_writes(Duration::from_secs(60)).failed.is_some());
    // Four wait: the three kept for want of a lock, and this session's own.
    let read = shared.after_writes(|_| Ok(()));
    other.execute_batch("COMMIT").unwrap();
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 4, elsewhere: false, unlocked: 3 }));
}

#[test]
fn kept_answers_waiting_after_standing_down_for_another_kata_say_another_copy_has_it_open() {
    let _no_spawning = no_spawning();
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    let locks = locks(dir.path());
    fs::create_dir_all(&locks).unwrap();
    // Opened with no lock to be had: the kept answers wait unguarded.
    let shared = with_locks_unusable(&locks, || {
        let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
        shared.use_folder(held_looking_at_once(dir.path(), &locks, no_locks));
        let mut lib = reopened(dir.path());
        shared.replay_kept_within(&mut lib, WHOLE);
        shared.opener().finish(Ok(lib));
        assert_eq!(shared.opening_notices(), Ok(vec![Notice::KeptWaiting]));
        shared
    });
    // Another Kata takes the lock first; Try again finds it, and this one stands down.
    let second = DataFolder::hold_in(dir.path(), &[&locks], no_locks).unwrap();
    shared.retry_writes();
    assert_eq!(shared.settle_writes(Duration::from_secs(60)).failed, None);
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 3, elsewhere: true, unlocked: 0 }));
    // Once it lets go, Try again takes the folder and writes them.
    drop(second);
    shared.retry_writes();
    assert_eq!(shared.after_writes(|lib| Ok(grades(lib))).unwrap(), ["Again", "Good", "Easy"]);
    assert_eq!(grades_of(&shared, &cards[0]), ["Again", "Good", "Easy"]);
}

#[test]
fn kept_edits_alone_an_unguarded_open_cant_write_pause_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cards = edit_kept(dir.path());
    let shared = opened_unguarded_answering(dir.path(), &cards);
    assert_eq!(shared.after_writes(|_| Ok(())), Ok(()));
    assert_eq!(grades_of(&shared, &cards[1]), ["Good"]);
}

#[test]
fn an_unreadable_kept_file_an_unguarded_open_finds_pauses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    fs::write(file(dir.path()), b"{\"version\": 1, \"items\": [ not json").unwrap();
    let shared = opened_unguarded_answering(dir.path(), &cards);
    assert_eq!(shared.after_writes(|_| Ok(())), Ok(()));
    assert_eq!(grades_of(&shared, &cards[1]), ["Good"]);
}

#[test]
fn answers_still_in_a_session_file_pause_study_when_taking_them_in_fails() {
    let dir = tempfile::tempdir().unwrap();
    // Kept by a session that couldn't hold the folder: in a file of its own.
    let cards = {
        let (shared, cards, other, _) = on_disk(dir.path());
        shared.use_folder(unguarded(dir.path()));
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        shared.hold_writer();
        shared.review_later(&front(&cards[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
        assert!(matches!(shared.ask_to_quit(), QuitStep::Held(_)));
        assert_eq!(shared.quit_anyway(), Ok(()));
        other.execute_batch("COMMIT").unwrap();
        cards
    };
    assert!(!file(dir.path()).exists());
    // The next Kata holds the folder, but can't take the file in: the disk
    // won't make the main file lasting.
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(held(dir.path()).full_sync_with(|_| Err(std::io::Error::other("the disk failed"))));
    let mut lib = reopened(dir.path());
    shared.replay_kept_within(&mut lib, WHOLE);
    shared.opener().finish(Ok(lib));
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::StillSaving]));
    let read = shared.after_writes(|_| Ok(()));
    assert_eq!(read, Err(CommandError::AnswersWaiting { answers: 1, elsewhere: false, unlocked: 0 }));
    assert_eq!(shared.unsaved(), Unsaved { answers: 1, edits: 0, undos: 0 });
    assert_eq!(shared.with(|lib| Ok(reviews_in(lib).len())), Ok(0));
    drop(cards);
}

#[test]
fn a_mark_cut_short_in_the_log_marks_nothing() {
    let dir = tempfile::tempdir().unwrap();
    three_kept_written_to(dir.path(), 1);
    // Kata stopped as it added the next mark: half a line.
    let log = dir.path().join(unsaved::PROGRESS_FILE);
    let mut cut = fs::read(&log).unwrap();
    cut.extend_from_slice(br#"{"device":"#);
    fs::write(&log, cut).unwrap();
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

#[test]
fn writes_kept_again_after_a_replay_stopped_are_each_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept_written_to(dir.path(), 1);
    // That session quits anyway too, keeping an answer of its own: the
    // file is stored again, without its log.
    let card: kata_core::ids::CardId = cards[1].parse().unwrap();
    let prompt = kata_core::ids::PromptRef { card, key: "front".parse().unwrap() };
    let answer = Kept::Review {
        ticket: 0,
        prompt,
        grade: Grade::Hard,
        mode: StudyMode::Flip,
        duration_ms: 1_000,
        at_ms: T0,
    };
    unsaved::keep(&held(dir.path()), Batch::began_at(T0 + DAY), vec![answer]).unwrap();
    assert!(kept_json(dir.path()).get("progress").is_none());
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    // Each once, in the order kept: the first session's, then the answer
    // kept after.
    assert_eq!(grades_as_written(&lib), ["Again", "Good", "Easy", "Hard"]);
    assert!(!dir.path().join(unsaved::PROGRESS_FILE).exists(), "tidied once all is written");
}

#[test]
fn a_mark_logged_for_a_write_never_made_is_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept(dir.path());
    // Kata stops as the first mark is made lasting, before its write.
    let count = Arc::new(Mutex::new(0));
    let crashed = std::panic::catch_unwind(|| {
        let count = Arc::clone(&count);
        let folder = held(dir.path()).full_sync_with(move |file| {
            let mut count = count.lock().unwrap();
            *count += 1;
            // The file and the log, each with the folder, then the mark.
            assert_ne!(*count, 5, "the crash");
            file.sync_all()
        });
        let mut lib = reopened(dir.path());
        unsaved::replay(&folder, &mut lib, &mut Vec::new())
    });
    assert!(crashed.is_err());
    let log = fs::read_to_string(dir.path().join(unsaved::PROGRESS_FILE)).unwrap();
    assert_eq!(log.lines().count(), 2, "begun, and one mark: {log}");
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let of = |card: &str| -> Vec<String> {
        reviews_in(&lib).into_iter().filter(|r| r.0 == card).map(|r| r.1).collect()
    };
    assert_eq!(of(&cards[0]), ["Again", "Good", "Easy"]);
}

/// `n` answers to `card`'s front kept in `dir`, graded in turn, a second apart.
fn many_kept(dir: &Path, card: &str, n: u64) -> Vec<&'static str> {
    let card: kata_core::ids::CardId = card.parse().unwrap();
    let prompt = kata_core::ids::PromptRef { card, key: "front".parse().unwrap() };
    let grades =
        [(Grade::Again, "Again"), (Grade::Hard, "Hard"), (Grade::Good, "Good"), (Grade::Easy, "Easy")];
    let in_turn = |i: u64| grades[usize::try_from(i % 4).unwrap()];
    let items = (0..n)
        .map(|i| Kept::Review {
            ticket: i,
            prompt,
            grade: in_turn(i).0,
            mode: StudyMode::Flip,
            duration_ms: 1_000,
            at_ms: T0 + i64::try_from(i).unwrap() * 1_000,
        })
        .collect();
    unsaved::keep(&held(dir), Batch::new(), items).unwrap();
    (0..n).map(|i| in_turn(i).1).collect()
}

#[test]
fn opening_with_many_kept_writes_waits_no_longer_than_its_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (holding, cards, _other, _) = on_disk(dir.path());
    drop(holding);
    let kept = many_kept(dir.path(), &cards[0], 400);
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(held(dir.path()));
    // What opening leaves waits until the read below has run, however
    // slow this thread is to reach it.
    shared.hold_writer();
    let mut lib = reopened(dir.path());
    let opening = std::time::Instant::now();
    shared.replay_kept(&mut lib);
    let waited = opening.elapsed();
    shared.opener().finish(Ok(lib));
    // Within its budget, and some way short of writing them all, however
    // busy the machine: each write takes milliseconds.
    assert!(waited < unsaved::OPENING_BUDGET * 4, "opening waited {waited:?}");
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::StillSaving]));
    // What the person waits for next: Home's read of the decks, which
    // shows what is written so far, long before they are all written. Read
    // on a thread of its own, so a read that waits for the held writer
    // fails the test, its writer let go, rather than hanging it.
    let (sent, read_back) = std::sync::mpsc::channel();
    let reading = Arc::clone(&shared);
    let reader = thread::spawn(move || {
        let read = Instant::now();
        let seen = reading.after_own_writes(|lib| {
            commands::decks(lib, &commands::DayInput { zone: "UTC".into(), now: T0 })?;
            Ok(grades(lib).len())
        });
        let _ = sent.send((seen, read.elapsed()));
    });
    let (seen, read_waited) = match read_back.recv_timeout(Duration::from_secs(30)) {
        Ok(read) => read,
        Err(e) => {
            shared.release_writer();
            panic!("the deck list's read didn't end within 30 s, waiting for the writes kept: {e}");
        }
    };
    reader.join().unwrap();
    let seen = seen.unwrap();
    assert!(seen < 400, "the deck list waited {read_waited:?}, for every write");
    shared.release_writer();
    // A read that offers cards to answer waits for them all: none answered
    // last time is offered again.
    let read = std::time::Instant::now();
    let day = commands::DayInput { zone: "UTC".into(), now: T0 + DAY };
    let offered = shared
        .after_writes(|lib| {
            commands::today(lib, &day)?;
            Ok(grades(lib).len())
        })
        .unwrap();
    let offer_waited = read.elapsed();
    eprintln!(
        "opening waited {waited:?}; the deck list waited {read_waited:?} ({seen} of 400 written), today's offer {offer_waited:?}"
    );
    assert_eq!(offered, 400);
    // The rest is written each once, in order, before what this session
    // answers.
    shared.review_later(&front(&cards[0]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    let settled = shared.settle_writes(std::time::Duration::from_secs(60));
    assert_eq!((settled.saving, settled.failed), (false, None));
    let mut expected = kept;
    expected.push("Hard");
    assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), expected);
    assert!(!file(dir.path()).exists());
}

/// A file removed when this is dropped.
struct Removed(PathBuf);

impl Drop for Removed {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn a_cache_folder_that_takes_no_lock_falls_back_to_the_temporary_folder() {
    use std::os::unix::fs::MetadataExt as _;
    let dir = tempfile::tempdir().unwrap();
    // The cache folder can't hold a lock (here, it can't be made at all),
    // and the data folder's disk takes none.
    let blocked = dir.path().join("not-a-folder");
    fs::write(&blocked, b"").unwrap();
    let cache = blocked.join("cache");
    // This lock alone is taken in the system's temporary folder: removed
    // once the test is done, however it ends.
    let folder = fs::metadata(dir.path()).unwrap();
    let lock = std::env::temp_dir().join(format!("kata-{:x}-{:x}.lock", folder.dev(), folder.ino()));
    let _removed = Removed(lock.clone());
    let first = DataFolder::hold_with(dir.path(), &cache, no_locks).unwrap();
    assert!(first.is_held(), "held by a lock in the temporary folder");
    let second = DataFolder::hold_with(dir.path(), &cache, no_locks);
    assert!(matches!(second, Err(kata_app::data_folder::NotHeld::Elsewhere)), "{second:?}");
    // Deleted there, as the system's cleaner may, it is taken again.
    fs::remove_file(&lock).unwrap();
    assert!(first.is_held(), "taken again");
    assert!(lock.exists());
    let third = DataFolder::hold_with(dir.path(), &cache, no_locks);
    assert!(matches!(third, Err(kata_app::data_folder::NotHeld::Elsewhere)), "{third:?}");
}

#[test]
fn a_disk_failing_to_sync_is_never_taken_for_one_that_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let file = fs::File::create(dir.path().join("written")).unwrap();
    // An input/output error: the bytes may not be on the disk at all.
    let failing = held(dir.path()).full_sync_with(|_| Err(std::io::Error::from_raw_os_error(5)));
    let synced = failing.sync_file(&file);
    assert_eq!(synced.map_err(|e| e.raw_os_error()), Err(Some(5)));
}

#[cfg(target_os = "macos")]
#[test]
fn each_way_a_disk_refuses_to_write_through_falls_back_to_a_plain_sync() {
    let dir = tempfile::tempdir().unwrap();
    let file = fs::File::create(dir.path().join("written")).unwrap();
    // Not supported, not a terminal, not valid: as SMB and network disks refuse.
    for refused in [45, 25, 22] {
        let refusing =
            held(dir.path()).full_sync_with(move |_| Err(std::io::Error::from_raw_os_error(refused)));
        assert!(refusing.sync_file(&file).is_ok(), "error {refused}");
        drop(refusing);
    }
}

/// Make the log of marks in `dir` unreadable, whoever reads it: moved
/// aside, a folder stands at its path. Undone by [`log_readable_again`].
fn log_unreadable(dir: &Path) {
    let log = dir.join(unsaved::PROGRESS_FILE);
    fs::rename(&log, dir.join("progress-aside")).unwrap();
    fs::create_dir(&log).unwrap();
}

fn log_readable_again(dir: &Path) {
    let log = dir.join(unsaved::PROGRESS_FILE);
    fs::remove_dir(&log).unwrap();
    fs::rename(dir.join("progress-aside"), &log).unwrap();
}

#[test]
fn a_log_of_marks_that_cant_be_read_stops_the_replay_rather_than_write_twice() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept_written_to(dir.path(), 1);
    log_unreadable(dir.path());
    let mut lib = reopened(dir.path());
    let stopped = replay(dir.path(), &mut lib);
    assert!(matches!(stopped, Replayed::Stopped(_)), "{stopped:?}");
    // Readable again, it is written from where the log says, each once.
    log_readable_again(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    let of: Vec<String> = reviews_in(&lib).into_iter().filter(|r| r.0 == cards[0]).map(|r| r.1).collect();
    assert_eq!(of, ["Again", "Good", "Easy"]);
}

#[test]
fn writes_kept_while_the_log_cant_be_read_go_beside_the_file_and_are_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let cards = three_kept_written_to(dir.path(), 1);
    log_unreadable(dir.path());
    let card: kata_core::ids::CardId = cards[1].parse().unwrap();
    let prompt = kata_core::ids::PromptRef { card, key: "front".parse().unwrap() };
    let answer = Kept::Review {
        ticket: 0,
        prompt,
        grade: Grade::Hard,
        mode: StudyMode::Flip,
        duration_ms: 1_000,
        at_ms: T0,
    };
    unsaved::keep(&held(dir.path()), Batch::began_at(T0 + DAY), vec![answer]).unwrap();
    assert!(kept_json(dir.path()).get("progress").is_some(), "the file, and so its log, left as they were");
    log_readable_again(dir.path());
    let mut lib = reopened(dir.path());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    // Each once, in the order kept: the first session's, then the answer
    // kept after.
    assert_eq!(grades_as_written(&lib), ["Again", "Good", "Easy", "Hard"]);
}

#[test]
fn the_log_stays_while_the_files_removal_may_not_last() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    // The file is removed, but syncing the folder's names after fails: the
    // removal may not last, and the file come back naming its log.
    let kept = file(dir.path());
    let folder = held_syncing(dir.path(), move || {
        if kept.exists() { Ok(()) } else { Err(std::io::Error::other("the disk is full")) }
    });
    let mut lib = reopened(dir.path());
    assert_eq!(unsaved::replay(&folder, &mut lib, &mut Vec::new()), Replayed::Written);
    assert!(dir.path().join(unsaved::PROGRESS_FILE).exists());
}

#[cfg(unix)]
#[test]
fn tests_lock_data_folders_in_their_own_folders_only() {
    use std::os::unix::fs::MetadataExt as _;
    let dir = tempfile::tempdir().unwrap();
    let folder = held(dir.path());
    let names = fs::metadata(dir.path()).unwrap();
    let name = format!("kata-{:x}-{:x}.lock", names.dev(), names.ino());
    let shared = std::env::temp_dir();
    assert!(!shared.join(&name).exists(), "a lock in the system's temporary folder");
    assert!(!shared.join("kata-test-locks").join(&name).exists(), "a lock in a folder shared by tests");
    drop(folder);
}

#[cfg(target_os = "macos")]
#[test]
fn a_batch_gathered_through_a_double_fault_is_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let freed = FreedAfter(own.clone());
    immutable(&own);
    // Gathered into the file, but its own file can't go, and taking it
    // back out of the file fails too: the disk's third sync errs.
    let count = Mutex::new(0);
    let folder = held(dir.path()).full_sync_with(move |file| {
        let mut count = count.lock().unwrap();
        *count += 1;
        if *count == 3 { Err(std::io::Error::from_raw_os_error(5)) } else { file.sync_all() }
    });
    let mut lib = reopened(dir.path());
    let first = unsaved::replay(&folder, &mut lib, &mut Vec::new());
    let second = unsaved::replay(&folder, &mut lib, &mut Vec::new());
    drop(folder);
    // Freed, later opens find it again.
    drop(freed);
    let third = replay(dir.path(), &mut lib);
    let fourth = replay(dir.path(), &mut lib);
    assert_eq!(grades(&lib), ["Good"], "{first:?} {second:?} {third:?} {fourth:?}");
}

#[test]
fn a_replay_stops_once_the_folder_is_no_longer_held_alone() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    let folder = held_without_locks(dir.path()).unwrap();
    // After the first write, another Kata takes the folder: the lock here
    // deleted under this one, then taken.
    let thief = Mutex::new(None);
    let mut lib = reopened(dir.path());
    let replayed = unsaved::replay_with(&folder, &mut lib, &mut Vec::new(), |step| {
        if step == Step::Written(0) {
            emptied(&locks(dir.path()));
            *thief.lock().unwrap() = Some(held_without_locks(dir.path()).unwrap());
        }
    });
    assert_eq!(replayed, Replayed::Unguarded);
    assert_eq!(grades(&lib), ["Again"]);
    drop((thief, folder));
    // The Kata that holds it next writes the rest, each once.
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Written);
    assert_eq!(grades(&lib), ["Again", "Good", "Easy"]);
}

#[test]
fn writes_left_wait_while_the_folder_is_no_longer_held_alone() {
    let dir = tempfile::tempdir().unwrap();
    three_kept(dir.path());
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(held_without_locks(dir.path()).unwrap());
    // Opening can't write them: another program holds the library.
    let mut lib = reopened(dir.path());
    let other = rusqlite::Connection::open(dir.path().join("library.kata")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    shared.replay_kept_within(&mut lib, WHOLE);
    // Then another Kata takes the folder, before the queue goes on.
    emptied(&locks(dir.path()));
    let _thief = held_without_locks(dir.path()).unwrap();
    shared.opener().finish(Ok(lib));
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    let settled = shared.settle_writes(std::time::Duration::from_secs(30));
    assert!(settled.failed.is_some(), "said to wait: {settled:?}");
    assert_eq!(shared.with(|lib| Ok(grades(lib))).unwrap(), Vec::<String>::new());
    assert!(file(dir.path()).exists());
}

/// A session opening on 400 answers kept in `dir`, writing what opening
/// left in the background, unless `hold` holds that back until released:
/// the session and its cards.
fn opened_on_many_kept(dir: &Path, hold: bool) -> (Arc<Shared>, Vec<String>) {
    let (holding, cards, _other, _) = on_disk(dir);
    drop(holding);
    many_kept(dir, &cards[0], 400);
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(held(dir));
    if hold {
        shared.hold_writer();
    }
    let mut lib = reopened(dir);
    shared.replay_kept(&mut lib);
    shared.opener().finish(Ok(lib));
    (shared, cards)
}

#[test]
fn an_edit_left_without_saving_while_kept_writes_are_written_is_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards) = opened_on_many_kept(dir.path(), true);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[1])).unwrap().unwrap().seen;
    shared.edit_card_later(&cards[1], EDITOR, &seen, edit_front("Left unsaved")).unwrap();
    assert!(shared.unsaved().answers > 0, "kept writes still being written");
    shared.discard_edit(&cards[1], EDITOR).unwrap();
    shared.release_writer();
    shared.kept_written();
    let settled = shared.settle_writes(std::time::Duration::from_secs(30));
    assert_eq!((settled.saving, settled.failed), (false, None));
    let now = shared.after_writes(|lib| commands::card_for_edit(lib, &cards[1])).unwrap().unwrap();
    assert_eq!(now.front, "Spain");
}

#[test]
fn edits_from_one_read_while_kept_writes_are_written_wait_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards) = opened_on_many_kept(dir.path(), true);
    let seen = shared.with(|lib| commands::card_for_edit(lib, &cards[1])).unwrap().unwrap().seen;
    shared.edit_card_later(&cards[1], EDITOR, &seen, edit_front("First")).unwrap();
    shared.edit_card_later(&cards[1], EDITOR, &seen, edit_front("Second")).unwrap();
    assert!(shared.unsaved().answers > 0, "kept writes still being written");
    assert_eq!(shared.unsaved().edits, 1);
    shared.release_writer();
    shared.kept_written();
}

#[test]
fn a_read_that_shows_the_library_still_waits_for_this_sessions_own_writes() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards) = opened_on_many_kept(dir.path(), false);
    shared.review_later(&front(&cards[0]), Grade::Hard, StudyMode::Flip, 1_000).unwrap();
    // Queued behind the kept writes, so read only once they are written too.
    let seen = shared.after_own_writes(|lib| Ok(grades(lib))).unwrap();
    assert_eq!((seen.len(), seen.last().map(String::as_str)), (401, Some("Hard")));
}

#[test]
fn a_file_of_its_own_stays_until_the_file_taking_it_in_surely_lasts() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let mut lib = reopened(dir.path());
    // The folder's sync after the file takes the writes in fails: the file
    // may not last, so the writes' own file must.
    let _ = unsaved::replay(&held_failing_syncs(dir.path(), &[1]), &mut lib, &mut Vec::new());
    assert!(own.exists(), "removed though what took it in may not last");
    // Next time, written once, and the file goes.
    let _ = replay(dir.path(), &mut lib);
    assert!(!own.exists());
    assert_eq!(replay(dir.path(), &mut lib), Replayed::Nothing);
    assert_eq!(grades(&lib), ["Good"]);
}

#[cfg(target_os = "macos")]
#[test]
fn a_file_taken_in_that_can_never_be_removed_is_told_once_then_left_quiet() {
    use std::os::unix::fs::MetadataExt as _;
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let name = own.file_name().unwrap().to_string_lossy().into_owned();
    let mut lib = reopened(dir.path());
    // Taken in, named so, but left standing: the folder couldn't be synced.
    let _ = unsaved::replay(&held_failing_syncs(dir.path(), &[1]), &mut lib, &mut Vec::new());
    let _freed = FreedAfter(own.clone());
    immutable(&own);
    // Written at the next open, and the file that stays told of, once the
    // page hears it.
    drop(lib);
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
    shared.use_folder(held(dir.path()));
    let mut opened = reopened(dir.path());
    shared.replay_kept_within(&mut opened, WHOLE);
    shared.opener().finish(Ok(opened));
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::NotRemoved { file: name }]));
    drop(shared);
    let mut lib = reopened(dir.path());
    let stored = fs::metadata(file(dir.path())).unwrap().ino();
    // Every open after: nothing more told, nothing stored again, and
    // nothing said to wait while another Kata holds the folder.
    for _ in 0..2 {
        let folder = held(dir.path());
        let mut again = Vec::new();
        let _ = unsaved::replay(&folder, &mut lib, &mut again);
        assert_eq!(again, []);
        assert_eq!(fs::metadata(file(dir.path())).unwrap().ino(), stored, "stored again");
        assert!(!unsaved::any_kept(&folder), "said to wait, though all is written");
    }
    assert_eq!(grades(&lib), ["Good"]);
}

#[test]
fn a_file_of_its_own_taken_in_stays_while_no_sync_goes_through() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let mut lib = reopened(dir.path());
    let failing = held_syncing(dir.path(), || Err(std::io::Error::other("the disk is full")));
    // Taken in, then met again as taken in: neither time may the file taking
    // it in be known to last.
    for _ in 0..2 {
        let _ = unsaved::replay(&failing, &mut lib, &mut Vec::new());
        assert!(own.exists(), "removed though no sync ever went through");
    }
    drop(failing);
    let _ = replay(dir.path(), &mut lib);
    assert!(!own.exists());
    assert_eq!(grades_as_written(&lib), ["Good"]);
}

#[test]
fn leaving_an_edit_unsaved_leaves_a_failed_kept_write_failed() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, cards, other) = opened_with_kept_waiting(dir.path());
    let failed = shared.settle_writes(std::time::Duration::from_secs(60)).failed;
    assert!(failed.is_some(), "the kept writes stop, the library busy");
    let seen = shared.after_own_writes(|lib| commands::card_for_edit(lib, &cards[1])).unwrap().unwrap().seen;
    shared.edit_card_later(&cards[1], EDITOR, &seen, edit_front("Left unsaved")).unwrap();
    shared.discard_edit(&cards[1], EDITOR).unwrap();
    // The failure was the kept writes', not the edit's: it stands until a
    // retry is asked for.
    assert_eq!(shared.settle_writes(std::time::Duration::ZERO).failed, failed);
    other.execute_batch("COMMIT").unwrap();
    shared.retry_writes();
    let settled = shared.settle_writes(std::time::Duration::from_secs(60));
    assert_eq!((settled.saving, settled.failed), (false, None));
}

#[cfg(target_os = "macos")]
#[test]
fn a_file_that_cant_be_removed_is_told_until_the_page_has_heard() {
    let dir = tempfile::tempdir().unwrap();
    let own = kept_in_own_file(dir.path());
    let name = own.file_name().unwrap().to_string_lossy().into_owned();
    let mut lib = reopened(dir.path());
    // Taken in, named so, but left standing: the folder couldn't be synced.
    let _ = unsaved::replay(&held_failing_syncs(dir.path(), &[1]), &mut lib, &mut Vec::new());
    drop(lib);
    let _freed = FreedAfter(own.clone());
    immutable(&own);
    let session = || {
        let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0 + DAY))));
        shared.use_folder(held(dir.path()));
        let mut lib = reopened(dir.path());
        shared.replay_kept_within(&mut lib, WHOLE);
        shared.opener().finish(Ok(lib));
        shared
    };
    // An open whose page never asks what it found: still to tell.
    drop(session());
    let heard = session();
    assert_eq!(heard.opening_notices(), Ok(vec![Notice::NotRemoved { file: name }]));
    drop(heard);
    // Heard: never told again.
    assert_eq!(session().opening_notices(), Ok(vec![]));
}

#[test]
fn holding_the_folder_forgets_a_port_a_crashed_kata_left() {
    let dir = tempfile::tempdir().unwrap();
    kata_api::listening::record(dir.path(), Some((8765, "m"))).unwrap();
    let shared = Shared::default();
    shared.hold_folder(dir.path(), &locks(dir.path())).unwrap();
    // Until this Kata listens, the command waits rather than sending the
    // key to whatever holds that port now.
    assert_eq!(kata_api::listening::port(dir.path()), None);
    // A second Kata, refused the folder, leaves the first one's alone.
    kata_api::listening::record(dir.path(), Some((8766, "m"))).unwrap();
    assert!(Shared::default().hold_folder(dir.path(), &locks(dir.path())).is_err());
    assert_eq!(kata_api::listening::port(dir.path()), Some(8766));
}

/// A `kata` command working on the library directly, begun with Kata
/// closed, finishes before Kata opens the library, and Kata says it waited.
#[test]
fn opening_waits_for_a_command_working_on_the_library_directly_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0))));
    let turn = kata_api::lock::direct_turn(dir.path()).unwrap().unwrap();
    let (told, waited) = std::sync::mpsc::channel();
    let (noted, noticed) = std::sync::mpsc::channel();
    let long = std::time::Duration::from_secs(60);
    let waiting = {
        let (shared, folder) = (Arc::clone(&shared), dir.path().to_owned());
        std::thread::spawn(move || {
            shared.wait_for_commands_within(&folder, long, move || noted.send(()).unwrap());
            told.send(()).unwrap();
        })
    };
    noticed.recv_timeout(long).expect("Kata finds the command at work, and waits");
    assert!(waited.try_recv().is_err(), "still waiting");
    drop(turn);
    waited.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    waiting.join().unwrap();
    shared.opener().finish(Ok(Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap()));
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::WaitedForCommand { finished: true }]));
    // One at work past the wait: Kata opens beside it, and says so.
    let stuck = kata_api::lock::direct_turn(dir.path()).unwrap().unwrap();
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0))));
    shared.wait_for_commands_within(dir.path(), std::time::Duration::from_millis(200), || ());
    shared.opener().finish(Ok(Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap()));
    assert_eq!(shared.opening_notices(), Ok(vec![Notice::WaitedForCommand { finished: false }]));
    drop(stuck);
    // With no command at work, nothing to wait for or say.
    let shared = Arc::new(Shared::with_clock(Box::new(ManualClock::new(T0))));
    shared.wait_for_commands(dir.path());
    shared.opener().finish(Ok(Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap()));
    assert_eq!(shared.opening_notices(), Ok(vec![]));
}
