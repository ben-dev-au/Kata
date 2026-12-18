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
use std::io;

use kata_sync::folder::{Folder, Listed, LocalFolder};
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

/// A folder that ignores case in names, as the Mac's does by default, on
/// any file system: a name differing only in case reads and holds as the
/// same.
struct CaseBlind(LocalFolder);

impl CaseBlind {
    /// The name in `path`'s folder that matches it ignoring case.
    fn matching(&self, path: &str) -> Option<String> {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let found = self.0.list(dir).ok()?.into_iter().find(|l| l.name.eq_ignore_ascii_case(name))?;
        Some(if dir.is_empty() { found.name } else { format!("{dir}/{}", found.name) })
    }
}

impl Folder for CaseBlind {
    fn round_begins(&self) {
        self.0.round_begins();
    }
    fn round_ends(&self) {
        self.0.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.0.list(dir)
    }

    fn request(&self, path: &str) -> io::Result<()> {
        self.0.request(path)
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.0.read(&self.matching(path).unwrap_or_else(|| path.to_owned()), limit)
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        if self.matching(path).is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        self.0.create(path, bytes)
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        self.0.remove(&self.matching(path).unwrap_or_else(|| path.to_owned()))
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.0.remove_dir(dir)
    }

    fn place(&self) -> String {
        self.0.place()
    }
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

/// A folder whose requests to download always time out, as a provider's
/// can while offline.
struct RequestsTimeOut(LocalFolder);

impl Folder for RequestsTimeOut {
    fn round_begins(&self) {
        self.0.round_begins();
    }
    fn round_ends(&self) {
        self.0.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.0.list(dir)
    }

    fn request(&self, _: &str) -> io::Result<()> {
        Err(io::ErrorKind::TimedOut.into())
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.0.read(path, limit)
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.0.create(path, bytes)
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        self.0.remove(path)
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.0.remove_dir(dir)
    }

    fn place(&self) -> String {
        self.0.place()
    }
}

/// A request for `format.json` that fails is waited on like any download:
/// the round still takes files in, and the wait is reported once it has
/// lasted (found by review: the error stopped every round before it took
/// anything in).
#[test]
fn a_format_request_that_fails_still_takes_files_in() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    let (mut a, mut a_sync) = device(dir.path(), &clock);
    add(&mut a, 3);
    a_sync.sync(&mut a).unwrap();
    evict(dir.path(), "format.json");
    let mut b = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let mut sync = FolderTransport::new(
        RequestsTimeOut(LocalFolder::new(dir.path().to_path_buf())),
        Box::new(clock.clone()),
    );
    let first = sync.sync(&mut b).unwrap();
    assert!(first.applied > 0, "{first:?}");
    for _ in 2..DOWNLOAD_PATIENCE {
        clock.advance(60_000);
        sync.sync(&mut b).unwrap();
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
    let mut b = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let folder = CaseBlind(LocalFolder::new(dir.path().to_path_buf()));
    let mut sync = FolderTransport::new(folder, Box::new(clock.clone()));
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

/// The same folder named another way keeps its counts (found by review: a
/// trailing slash started them again).
#[test]
fn the_same_folder_spelt_another_way_keeps_its_counts() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".format.json.icloud"), b"plist").unwrap();
    let (mut lib, mut sync) = device(dir.path(), &clock);
    for _ in 1..DOWNLOAD_PATIENCE {
        clock.advance(60_000);
        sync.sync(&mut lib).unwrap();
    }
    let slashed = std::path::PathBuf::from(format!("{}/", dir.path().display()));
    let mut again = FolderTransport::new(LocalFolder::new(slashed), Box::new(clock.clone()));
    clock.advance(60_000);
    assert!(matches!(again.sync(&mut lib), Err(SyncError::NotDownloaded { .. })));
}

/// Counts for a folder no longer synced through are dropped, so they never
/// pile up (found by review: kept for ever).
#[test]
fn an_old_folders_counts_are_dropped() {
    let clock = ManualClock::new(T0);
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(old.path().join(".format.json.icloud"), b"plist").unwrap();
    let (mut lib, mut sync) = device(old.path(), &clock);
    clock.advance(60_000);
    sync.sync(&mut lib).unwrap();
    assert!(!lib.sync_counts().unwrap().is_empty());
    let mut moved = FolderTransport::new(LocalFolder::new(new.path().to_path_buf()), Box::new(clock.clone()));
    clock.advance(60_000);
    moved.sync(&mut lib).unwrap();
    let old_name = old.path().file_name().unwrap().to_string_lossy().into_owned();
    let left: Vec<_> = lib.sync_counts().unwrap().into_keys().filter(|k| k.contains(&old_name)).collect();
    assert_eq!(left, Vec::<String>::new());
}

/// A picked folder that is gone (a drive not mounted, a cloud folder
/// switched off) is never made again: sync writes nothing anywhere, rather
/// than a copy on this disk that nothing syncs (found by review). Its
/// `Kata` folder alone, removed inside a picked folder still there, is
/// made again and fills itself, as for a new folder.
#[test]
fn a_picked_folder_gone_is_never_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let picked = dir.path().join("Drive");
    fs::create_dir(&picked).unwrap();
    let clock = ManualClock::new(T0);
    let (mut lib, mut sync) = device(&picked.join("Kata"), &clock);
    add(&mut lib, 2);
    sync.sync(&mut lib).unwrap();
    fs::remove_dir_all(picked.join("Kata")).unwrap();
    assert!(sync.sync(&mut lib).is_ok());
    assert!(picked.join("Kata/format.json").exists());
    fs::remove_dir_all(&picked).unwrap();
    add(&mut lib, 1);
    assert!(sync.sync(&mut lib).is_err());
    assert!(!picked.exists());
}

/// A provider's conflict copy of one of Kata's files, listed beside its
/// original, is removed once the original checks whole: copies never count
/// as holding events, so nothing is lost, and kept they would pile up
/// (found by review). A copy whose original isn't there or can't be
/// checked (an archive with no cover), or a file that only looks like one,
/// is left (decision 34).
#[test]
fn conflict_copies_beside_their_originals_are_removed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    let clock = ManualClock::new(T0);
    let (mut lib, mut sync) = device(&root, &clock);
    add(&mut lib, 2);
    sync.sync(&mut lib).unwrap();
    let writer = files(&root, "log").pop().unwrap();
    let log = format!("log/{writer}");
    let segment = files(&root, &log).pop().unwrap();
    let (stem, _) = segment.rsplit_once('.').unwrap();
    let copies = [
        format!("{stem} 2.jsonl"),
        format!("{stem} (conflicted copy 2026-12-06).jsonl"),
        format!("{stem} (1).jsonl"),
    ];
    for copy in &copies {
        fs::copy(root.join(&log).join(&segment), root.join(&log).join(copy)).unwrap();
    }
    let keep = ["1-1-5 2.jsonl".to_owned(), format!("{stem}x 2.jsonl"), format!("{stem} 2.txt")];
    for name in &keep {
        fs::write(root.join(&log).join(name), b"x").unwrap();
    }
    // An archive alone (watched a day before removal, and with no cover to
    // check it by), its copy, and a copy of a cover that isn't listed.
    let id = "0b9d2f0e-6a43-4c5e-9d55-2f6c1c3c7a10";
    fs::create_dir_all(root.join("archive")).unwrap();
    for name in [format!("{id}.jsonl"), format!("{id} 2.jsonl"), format!("{id}.cover 2.json")] {
        fs::write(root.join("archive").join(name), b"x").unwrap();
    }
    clock.advance(60_000);
    sync.sync(&mut lib).unwrap();
    let mut archive = files(&root, "archive");
    archive.sort();
    assert_eq!(archive, [format!("{id} 2.jsonl"), format!("{id}.cover 2.json"), format!("{id}.jsonl")]);
    let mut left = files(&root, &log);
    left.sort();
    let mut expected: Vec<String> = keep.to_vec();
    expected.push(segment);
    expected.sort();
    assert_eq!(left, expected);
}

/// Outside iCloud Drive, asking for a file changes nothing and fails on
/// nothing, whether the file is there, a placeholder or missing; and a
/// placeholder there is never listed as downloading.
#[test]
fn a_request_outside_icloud_is_harmless() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("log")).unwrap();
    fs::write(dir.path().join("log/here"), b"x").unwrap();
    fs::write(dir.path().join("log/.gone.icloud"), b"plist").unwrap();
    let folder = LocalFolder::new(dir.path().to_path_buf());
    for path in ["log/here", "log/gone", "log/never"] {
        folder.request(path).unwrap();
    }
    let listed: Vec<_> =
        folder.list("log").unwrap().into_iter().map(|l| (l.name, l.ready, l.downloading)).collect();
    assert_eq!(listed, [("gone".to_owned(), false, false), ("here".to_owned(), true, false)]);
    assert_eq!(fs::read(dir.path().join("log/here")).unwrap(), b"x");
}

/// A request through a link is refused, like every other operation, so
/// nothing outside the folder is ever asked for.
#[cfg(unix)]
#[test]
fn a_request_through_a_link_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("log")).unwrap();
    let folder = LocalFolder::new(dir.path().to_path_buf());
    assert_eq!(folder.request("log/x").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert_eq!(folder.request("../x").unwrap_err().kind(), io::ErrorKind::InvalidInput);
}

/// A folder whose provider refuses every request to download, as iCloud
/// may when signed out or out of space.
struct Refusing(LocalFolder);

impl Folder for Refusing {
    fn round_begins(&self) {
        self.0.round_begins();
    }
    fn round_ends(&self) {
        self.0.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.0.list(dir)
    }

    fn request(&self, _path: &str) -> io::Result<()> {
        Err(io::Error::other("the provider refused"))
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.0.read(path, limit)
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.0.create(path, bytes)
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        self.0.remove(path)
    }

    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.0.remove_dir(dir)
    }

    fn place(&self) -> String {
        self.0.place()
    }
}

fn refusing(root: &Path, clock: &ManualClock) -> (Library, FolderTransport<Refusing>) {
    let lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let sync = FolderTransport::new(Refusing(LocalFolder::new(root.to_path_buf())), Box::new(clock.clone()));
    (lib, sync)
}

/// A refused request is waited on like any file not yet downloaded, with
/// the same patience, and then reported: never a failed round at once.
#[test]
fn a_refused_request_for_the_format_is_waited_on_then_reported() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".format.json.icloud"), b"plist").unwrap();
    let (mut b, mut sync) = refusing(dir.path(), &clock);
    add(&mut b, 3);
    for round in 1..DOWNLOAD_PATIENCE {
        clock.advance(60_000);
        let report = sync.sync(&mut b).unwrap_or_else(|e| panic!("round {round}: {e:?}"));
        assert_eq!(report.published, 0);
    }
    clock.advance(60_000);
    let reported = sync.sync(&mut b);
    assert!(
        matches!(&reported, Err(SyncError::NotDownloaded { file, .. }) if file == "format.json"),
        "{reported:?}"
    );
}

/// A segment whose download is refused is waited on, not judged damaged
/// and skipped.
#[test]
fn a_refused_request_for_a_segment_is_waited_on() {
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
    let (mut b, mut b_sync) = refusing(dir.path(), &clock);
    let mut skipped = 0;
    let mut waiting = 0;
    for _ in 0..5 {
        clock.advance(60_000);
        let report = b_sync.sync(&mut b).unwrap();
        skipped += report.skipped;
        waiting += report.waiting;
    }
    assert_eq!(skipped, 0);
    assert!(waiting > 0);
}

/// A round tells how far it has got: once as it starts taking files in,
/// then after each file, up to every event the folder's files hold beyond
/// what the library had. Each file is one step; the first writer has two.
#[test]
fn round_progress_counts_each_file_up_to_the_claim() {
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    let clock = ManualClock::new(T0);
    for n in [3, 4, 5] {
        let (mut lib, mut sync) = device(&root, &clock);
        add(&mut lib, n);
        sync.sync(&mut lib).unwrap();
        if n == 3 {
            add(&mut lib, 1);
            sync.sync(&mut lib).unwrap();
        }
    }
    let told = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&told);
    let (mut lib, sync) = device(&root, &clock);
    let mut sync = sync.with_progress(move |p| seen.lock().unwrap().push((p.applied, p.claimed)));
    sync.sync(&mut lib).unwrap();
    let told = told.lock().unwrap().clone();
    // Each deck and its cards: 1 + n events.
    let claimed = 4 + 2 + 5 + 6;
    assert_eq!(told.first(), Some(&(0, claimed)), "{told:?}");
    assert_eq!(told.last(), Some(&(claimed, claimed)), "{told:?}");
    assert_eq!(told.len(), 5, "{told:?}");
    assert!(told.windows(2).all(|w| w[0].0 < w[1].0), "{told:?}");
}

/// A sync folder replaced by another (moved away, a new one made in its
/// place) is used from the next sync, never refused for good.
#[test]
fn a_replaced_sync_folder_is_used_from_the_next_sync() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    fs::create_dir(&root).unwrap();
    let (mut lib, mut sync) = device(&root, &clock);
    add(&mut lib, 2);
    sync.sync(&mut lib).unwrap();
    fs::rename(&root, dir.path().join("old")).unwrap();
    fs::create_dir(&root).unwrap();
    clock.advance(60_000);
    add(&mut lib, 1);
    sync.sync(&mut lib).unwrap();
    assert!(!files(&root, "").is_empty(), "nothing was written to the new folder");
}

/// A finished round keeps no hold on the folder (a drive holding it can be
/// ejected between rounds): the folder its path names afterwards is the one
/// read, even before another round begins.
#[test]
fn a_finished_round_holds_no_folder() {
    let clock = ManualClock::new(T0);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    fs::create_dir(&root).unwrap();
    let (mut lib, mut sync) = device(&root, &clock);
    add(&mut lib, 2);
    sync.sync(&mut lib).unwrap();
    fs::rename(&root, dir.path().join("old")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(sync.folder().list("").is_ok_and(|l| l.is_empty()), "a sync round still holds the old folder");
    // Listing the backups is a round of its own.
    kata_sync::backup::list_backups(sync.folder()).unwrap();
    fs::rename(&root, dir.path().join("older")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(
        sync.folder().list("").is_ok_and(|l| l.is_empty()),
        "listing the backups still holds the old folder"
    );
}

/// A folder whose root is swapped for a new, empty one the first time a
/// log file is written: as when the folder is replaced while a round runs.
#[cfg(any(target_os = "macos", target_os = "ios"))]
struct SwapsRoot {
    inner: LocalFolder,
    root: std::path::PathBuf,
    swapped: std::cell::Cell<bool>,
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl Folder for SwapsRoot {
    fn round_begins(&self) {
        self.inner.round_begins();
    }
    fn round_ends(&self) {
        self.inner.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.inner.list(dir)
    }
    fn request(&self, path: &str) -> io::Result<()> {
        self.inner.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.inner.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        if path.starts_with("log/") && !self.swapped.replace(true) {
            fs::rename(&self.root, self.root.with_file_name("old")).unwrap();
            fs::create_dir(&self.root).unwrap();
        }
        self.inner.create(path, bytes)
    }
    fn remove(&self, path: &str) -> io::Result<()> {
        self.inner.remove(path)
    }
    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.inner.remove_dir(dir)
    }
    fn place(&self) -> String {
        self.inner.place()
    }
}

/// A round whose folder was replaced partway fails as a folder gone, never
/// an ordinary round with nothing to show for it, and writes nothing to
/// the new folder.
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[test]
fn a_root_replaced_mid_round_fails_the_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    fs::create_dir(&root).unwrap();
    let clock = ManualClock::new(T0);
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    add(&mut lib, 2);
    let folder =
        SwapsRoot { inner: LocalFolder::new(root.clone()), root: root.clone(), swapped: false.into() };
    let mut sync = FolderTransport::new(folder, Box::new(clock.clone()));
    let result = sync.sync(&mut lib);
    assert!(
        matches!(&result, Err(SyncError::Folder(e)) if e.kind() == io::ErrorKind::NotFound),
        "{result:?}"
    );
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0, "wrote to the new folder");
}

/// A folder whose listings fail with `kind` once a log file has been
/// written: a timeout, as a provider may give for a moment, or a lasting
/// refusal.
struct Hiccups {
    inner: LocalFolder,
    written: std::cell::Cell<bool>,
    kind: io::ErrorKind,
}

impl Folder for Hiccups {
    fn round_begins(&self) {
        self.inner.round_begins();
    }
    fn round_ends(&self) {
        self.inner.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        if self.written.get() {
            return Err(io::Error::from(self.kind));
        }
        self.inner.list(dir)
    }
    fn request(&self, path: &str) -> io::Result<()> {
        self.inner.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.inner.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let made = self.inner.create(path, bytes);
        if path.starts_with("log/") {
            self.written.set(true);
        }
        made
    }
    fn remove(&self, path: &str) -> io::Result<()> {
        self.inner.remove(path)
    }
    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.inner.remove_dir(dir)
    }
    fn place(&self) -> String {
        self.inner.place()
    }
}

/// Only a lasting failure fails a round at its end: a listing that times out
/// for a moment, with the folder still there, leaves the round as it was.
#[test]
fn a_passing_listing_hiccup_at_the_end_leaves_the_round_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    let clock = ManualClock::new(T0);
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    add(&mut lib, 2);
    let folder = Hiccups {
        inner: LocalFolder::new(root.clone()),
        written: false.into(),
        kind: io::ErrorKind::TimedOut,
    };
    let mut sync = FolderTransport::new(folder, Box::new(clock.clone()));
    let result = sync.sync(&mut lib);
    assert!(result.is_ok(), "{result:?}");
    assert!(root.join("log").exists());
}

/// A folder that refuses for good partway (its permissions taken away, say)
/// fails the round at its end, as it would at its start.
#[test]
fn a_folder_refused_partway_fails_the_round() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    let clock = ManualClock::new(T0);
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    add(&mut lib, 2);
    let folder = Hiccups {
        inner: LocalFolder::new(root.clone()),
        written: false.into(),
        kind: io::ErrorKind::PermissionDenied,
    };
    let mut sync = FolderTransport::new(folder, Box::new(clock.clone()));
    let result = sync.sync(&mut lib);
    assert!(
        matches!(&result, Err(SyncError::Folder(e)) if e.kind() == io::ErrorKind::PermissionDenied),
        "{result:?}"
    );
}
