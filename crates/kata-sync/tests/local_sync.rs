// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync through a folder on the local file system, where iCloud leaves a
//! file not downloaded as a hidden placeholder (`.name.icloud`) and names
//! may differ only in case.

use std::fs;
use std::path::Path;

use kata_core::clock::ManualClock;
use kata_core::ids::DeviceId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::folder::LocalFolder;
use kata_sync::format::{self, Range};
use kata_sync::{FolderTransport, SyncError, Transport};

const T0: i64 = 1_764_800_000_000;

/// Rounds a device waits for a file to download before giving up on it.
const DOWNLOAD_PATIENCE: usize = 20;

fn device(root: &Path, clock: &ManualClock) -> (Library, FolderTransport<LocalFolder>) {
    let lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let sync = FolderTransport::new(LocalFolder::new(root.to_path_buf()), Box::new(clock.clone()));
    (lib, sync)
}

fn add(lib: &mut Library, n: usize) {
    let deck = lib.create_deck("Deck", None).unwrap();
    let cards = (0..n)
        .map(|i| NewCard {
            kind: CardKind::Basic,
            front: format!("Q {i}"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, cards).unwrap();
}

fn files(root: &Path, dir: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(dir)) else { return Vec::new() };
    entries.flatten().map(|e| e.file_name().into_string().unwrap()).collect()
}

/// Leave only `path`'s placeholder, as iCloud does when it evicts a file.
fn evict(root: &Path, path: &str) {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    fs::remove_file(root.join(path)).unwrap();
    fs::write(root.join(dir).join(format!(".{name}.icloud")), b"plist").unwrap();
}

/// A segment seen only as a placeholder is waited on as still downloading,
/// not judged unusable for its length and asked for (found by review: asked
/// for after 3 rounds).
#[test]
fn a_placeholder_segment_is_waited_on() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    let (mut a, mut a_sync) = device(dir.path(), &clock);
    add(&mut a, 3);
    a_sync.sync(&mut a).unwrap();
    for writer in files(dir.path(), "log") {
        for segment in files(dir.path(), &format!("log/{writer}")) {
            evict(dir.path(), &format!("log/{writer}/{segment}"));
        }
    }
    let (mut b, mut b_sync) = device(dir.path(), &clock);
    let mut skipped = 0;
    for _ in 0..5 {
        clock.advance(60_000);
        skipped += b_sync.sync(&mut b).unwrap().skipped;
    }
    assert_eq!((files(dir.path(), "wanted"), skipped), (vec![], 0));
}

/// A `format.json` that never downloads is reported, not waited on in
/// silence for ever (found by review: nothing written in 50 rounds, no
/// error).
#[test]
fn a_format_that_never_downloads_is_reported() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".format.json.icloud"), b"plist").unwrap();
    let (mut b, mut sync) = device(dir.path(), &clock);
    add(&mut b, 3);
    for _ in 1..DOWNLOAD_PATIENCE {
        clock.advance(60_000);
        assert_eq!(sync.sync(&mut b).unwrap().published, 0);
    }
    clock.advance(60_000);
    let reported = sync.sync(&mut b);
    assert!(
        matches!(&reported, Err(SyncError::NotDownloaded { file, .. }) if file == "format.json"),
        "{reported:?}"
    );
}

/// An answer's name held by a look-alike (the same name in capitals, on a
/// file system that ignores case) gets the answer under the second name
/// (found by review: judged, forgotten and judged again every round).
#[test]
fn an_answer_name_held_by_a_look_alike_uses_the_second_name() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    // Only a file system that ignores case lets a look-alike hold a name.
    fs::write(dir.path().join("case"), b"").unwrap();
    if !dir.path().join("CASE").exists() {
        return;
    }
    fs::remove_file(dir.path().join("case")).unwrap();
    let (mut b, mut sync) = device(dir.path(), &clock);
    add(&mut b, 20);
    sync.sync(&mut b).unwrap();
    let me = b.device();
    let last = b.events_since(&VersionVector::default()).unwrap().len() as u64;
    let range = Range { writer: me, first: 1, last };
    let asker = DeviceId::random();
    let id = format::answer_id(asker, &range, None);
    fs::create_dir_all(dir.path().join(format!("wanted/{asker}"))).unwrap();
    fs::write(dir.path().join(format!("wanted/{asker}/{me}-1-{last}-0-{T0}.json")), b"{}").unwrap();
    fs::create_dir_all(dir.path().join("archive")).unwrap();
    let upper = format!("{}.jsonl", id.hyphenated().to_string().to_uppercase());
    fs::write(dir.path().join("archive").join(upper), b"not this answer").unwrap();
    for _ in 0..10 {
        clock.advance(60_000);
        sync.sync(&mut b).unwrap();
    }
    let second = format!("{}.cover.json", format::second_id(id));
    assert!(files(dir.path(), "archive").contains(&second), "{:?}", files(dir.path(), "archive"));
}

/// A cover already read, then evicted, holds nothing back: it never changes
/// under its name (found by review: a new edit waited 19 rounds).
#[test]
fn an_evicted_cover_already_read_holds_nothing_back() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    let (mut b, mut sync) = device(dir.path(), &clock);
    add(&mut b, 3);
    sync.sync(&mut b).unwrap();
    let events = b.events_since(&VersionVector::default()).unwrap();
    let range = Range { writer: b.device(), first: 1, last: events.len() as u64 };
    let id = uuid::Uuid::new_v4();
    let (archive, cover) = format::encode_archive(id, vec![range], &events);
    fs::create_dir_all(dir.path().join("archive")).unwrap();
    fs::write(dir.path().join(format::archive_path(id)), &archive).unwrap();
    fs::write(dir.path().join(format::cover_path(id)), format::encode_cover(&cover)).unwrap();
    clock.advance(60_000);
    sync.sync(&mut b).unwrap();
    evict(dir.path(), &format::cover_path(id));
    add(&mut b, 1);
    clock.advance(60_000);
    assert!(sync.sync(&mut b).unwrap().published > 0, "the new edit was held back");
}

/// Counts kept for one folder don't carry over to another the library
/// syncs through (found by review: a wait from the old folder made the new
/// one's first round an error).
#[test]
fn counts_belong_to_their_folder() {
    let clock = ManualClock::new(T0);
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for dir in [&old, &new] {
        fs::write(dir.path().join(".format.json.icloud"), b"plist").unwrap();
    }
    let (mut lib, mut sync) = device(old.path(), &clock);
    for _ in 1..DOWNLOAD_PATIENCE {
        clock.advance(60_000);
        sync.sync(&mut lib).unwrap();
    }
    let mut moved = FolderTransport::new(LocalFolder::new(new.path().to_path_buf()), Box::new(clock.clone()));
    clock.advance(60_000);
    assert!(moved.sync(&mut lib).is_ok(), "the old folder's wait counted here");
}
