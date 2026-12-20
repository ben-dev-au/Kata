// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync service on real folders with a clock moved by hand: rounds come
//! when they should, study never waits on one, every failure has its line,
//! and a folder once used that looks new is never written.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kata_app::sync::folder_choice::{FolderChoice, SyncSettings, Within, first_launch};
use kata_app::sync::schedule::Timing;

const WATCHING: Timing = Timing::WATCHING;
use kata_app::sync::service::{Parts, Picked, SharedClock, SyncService};
use kata_app::sync::status::SyncState;
use kata_core::clock::ManualClock;
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{CardId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{Ask, Library, Scope, StudyQuery};
use kata_sync::folder::{Folder, Listed, LocalFolder};

const T0: i64 = 1_800_000_000_000;

/// A folder that can be made slow, or full, and that counts what is asked
/// of it outside any round.
#[derive(Clone, Default)]
struct Knobs {
    slow_ms: Arc<AtomicU64>,
    full: Arc<AtomicBool>,
    /// Listing fails for a moment, as a provider still starting can.
    list_fails: Arc<AtomicBool>,
    rounds_open: Arc<AtomicU64>,
    outside: Arc<AtomicU64>,
    /// A root to swap for an empty folder when a round begins inside a
    /// round, as a provider might between a round's first look and its sync.
    swap_when_nested: Arc<Mutex<Option<PathBuf>>>,
}

impl Knobs {
    fn note(&self) {
        if self.rounds_open.load(Ordering::SeqCst) == 0 {
            self.outside.fetch_add(1, Ordering::SeqCst);
        }
    }
}

struct Testing {
    inner: LocalFolder,
    knobs: Knobs,
}

impl Folder for Testing {
    fn round_begins(&self) {
        if self.knobs.rounds_open.fetch_add(1, Ordering::SeqCst) == 1
            && let Some(root) = self.knobs.swap_when_nested.lock().unwrap().take()
        {
            std::fs::rename(&root, root.with_file_name("swapped away")).unwrap();
            std::fs::create_dir(&root).unwrap();
        }
        self.inner.round_begins();
    }
    fn round_ends(&self) {
        self.knobs.rounds_open.fetch_sub(1, Ordering::SeqCst);
        self.inner.round_ends();
    }
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        self.knobs.note();
        let slow = self.knobs.slow_ms.load(Ordering::SeqCst);
        if slow > 0 {
            std::thread::sleep(Duration::from_millis(slow));
        }
        if self.knobs.list_fails.load(Ordering::SeqCst) {
            return Err(io::Error::new(ErrorKind::TimedOut, "the made-up provider is starting"));
        }
        self.inner.list(dir)
    }
    fn request(&self, path: &str) -> io::Result<()> {
        self.knobs.note();
        self.inner.request(path)
    }
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.knobs.note();
        self.inner.read(path, limit)
    }
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        self.knobs.note();
        if self.knobs.full.load(Ordering::SeqCst) {
            return Err(io::Error::new(ErrorKind::StorageFull, "no space left on the made-up disk"));
        }
        self.inner.create(path, bytes)
    }
    fn remove(&self, path: &str) -> io::Result<()> {
        self.knobs.note();
        self.inner.remove(path)
    }
    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        self.knobs.note();
        self.inner.remove_dir(dir)
    }
    fn place(&self) -> String {
        self.inner.place()
    }
}

/// One device: the handle study writes through, and its sync service on
/// a second handle on the same file.
struct Device {
    study: Library,
    sync: SyncService,
    knobs: Knobs,
    dir: tempfile::TempDir,
    /// How often a round told the page the library changed.
    told: Arc<AtomicU64>,
}

fn device(root: &Path, clock: &ManualClock, timing: Timing) -> Device {
    device_writing_at(root, clock, clock, timing)
}

/// A device whose study writes by `writes`, a clock that may be set wrong,
/// while its service keeps time by `clock`.
fn device_writing_at(root: &Path, clock: &ManualClock, writes: &ManualClock, timing: Timing) -> Device {
    start_in(tempfile::tempdir().unwrap(), root, clock, writes, timing, Knobs::default())
}

/// Quit, then open again on the same data folder: new writers, the same
/// install.
fn relaunch(root: &Path, clock: &ManualClock, old: Device) -> Device {
    let Device { study, sync, dir, .. } = old;
    sync.stop();
    drop(sync);
    drop(study);
    start_in(dir, root, clock, clock, WATCHING, Knobs::default())
}

fn start_in(
    dir: tempfile::TempDir,
    root: &Path,
    clock: &ManualClock,
    writes: &ManualClock,
    timing: Timing,
    knobs: Knobs,
) -> Device {
    let file = dir.path().join("library.kata");
    let study = Library::open(&file, Box::new(writes.clone())).unwrap();
    let folder = Testing { inner: LocalFolder::new(root.to_path_buf()), knobs: knobs.clone() };
    let told = Arc::new(AtomicU64::new(0));
    let telling = Arc::clone(&told);
    let sync = SyncService::start(Parts {
        library: Library::open(&file, Box::new(clock.clone())).unwrap(),
        folder: Some(Picked {
            folder: Box::new(folder),
            name: "Kata sync".into(),
            may_lag: true,
            unreachable: false,
        }),
        data_dir: dir.path().to_path_buf(),
        unsaved: None,
        study_writer: Some(study.device()),
        timing,
        clock: SharedClock(Arc::new(clock.clone())),
        on_changes: Some(Arc::new(move || {
            telling.fetch_add(1, Ordering::SeqCst);
        })),
    });
    Device { study, sync, knobs, dir, told }
}

/// A shared folder's `Kata` root inside a made-up provider folder.
fn shared_root(marker: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(marker).join("Kata");
    std::fs::create_dir_all(&root).unwrap();
    (dir, root)
}

fn add(lib: &mut Library, n: usize) -> Vec<CardId> {
    let deck = lib.create_deck("Deck", None).unwrap();
    let cards = (0..n)
        .map(|i| NewCard {
            kind: CardKind::Basic,
            front: format!("Question {i}"),
            back: "Answer".into(),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, cards).unwrap()
}

fn front(card: CardId) -> PromptRef {
    PromptRef { card, key: PromptKey::Front }
}

/// Two devices on one folder, settled after `a` writes.
fn pair() -> (tempfile::TempDir, ManualClock, Device, Device) {
    let (keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    let b = device(&root, &clock, WATCHING);
    (keep, clock, a, b)
}

/// `from` wrote: it syncs, then `to` sees the folder change.
fn carry(clock: &ManualClock, from: &Device, to: &Device) {
    from.sync.now();
    after(clock, 0, &[from]);
    to.sync.folder_changed();
    after(clock, 250, &[to]);
}

fn cards(lib: &Library) -> u32 {
    lib.decks(&Day::utc(T0)).unwrap().iter().map(|d| d.total).sum()
}

/// Lets each service take in what it was told, at the time it was told,
/// then moves the clock on and lets them run what is then due.
fn after(clock: &ManualClock, ms: i64, devices: &[&Device]) {
    for d in devices {
        d.sync.settle();
    }
    clock.advance(ms);
    for d in devices {
        d.sync.settle();
    }
}

#[test]
fn two_services_on_one_folder_converge() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    let b = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a, &b]);
    add(&mut a.study, 3);
    a.sync.poke();
    after(&clock, 2_000, &[&a]);
    b.sync.folder_changed();
    after(&clock, 250, &[&b]);
    assert_eq!(cards(&b.study), 3);
    assert_eq!(b.sync.status().state, SyncState::Synced);
}

#[test]
fn a_round_that_brings_changes_tells_the_page() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    let b = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a, &b]);
    let before = b.told.load(Ordering::SeqCst);
    add(&mut a.study, 3);
    a.sync.poke();
    after(&clock, 2_000, &[&a]);
    b.sync.folder_changed();
    after(&clock, 250, &[&b]);
    assert_eq!(cards(&b.study), 3);
    assert_eq!(b.told.load(Ordering::SeqCst), before + 1, "B's round took in A's cards");
    b.sync.now();
    after(&clock, 0, &[&b]);
    assert_eq!(b.told.load(Ordering::SeqCst), before + 1, "a round with nothing new says nothing");
    assert_eq!(a.told.load(Ordering::SeqCst), 0, "A's own writes bring A nothing new");
}

#[test]
fn a_write_syncs_after_two_quiet_seconds() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    let opened = a.sync.rounds();
    assert_eq!(opened, 1, "one round on opening");
    for _ in 0..3 {
        add(&mut a.study, 1);
        a.sync.poke();
        after(&clock, 1_000, &[&a]);
    }
    assert_eq!(a.sync.rounds(), opened, "not while writes keep coming");
    after(&clock, 999, &[&a]);
    assert_eq!(a.sync.rounds(), opened);
    after(&clock, 1, &[&a]);
    assert_eq!(a.sync.rounds(), opened + 1, "one round, 2 s after the last write");
}

#[test]
fn a_folder_once_used_that_looks_new_is_never_written() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    assert!(root.join("format.json").exists());
    // Emptied, as a provider swapping folders might.
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    clock.advance(GRACE_MS);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::FolderGone);
    assert!(!root.join("format.json").exists(), "nothing written");
    a.sync.use_this_folder();
    after(&clock, 0, &[&a]);
    assert!(root.join("format.json").exists());
    assert_eq!(a.sync.status().state, SyncState::Synced);
}

#[test]
fn use_this_folder_pressed_while_synced_keeps_the_guard() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::Synced);
    // A press that arrives with nothing waiting for it (a page shown
    // before the folder came back): the folder is emptied in the same round.
    // Held still until the press is in, so no round sees the empty folder
    // first (which would make the press one that answers it).
    let paused = a.sync.pause();
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    clock.advance(GRACE_MS);
    a.sync.use_this_folder();
    drop(paused);
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::FolderGone, "still waits for the person");
    assert!(!root.join("format.json").exists(), "nothing written");
}

/// How long after starting a folder without its format still counts as
/// on its way (a provider listing nothing while it starts).
const GRACE_MS: i64 = 60_000;

#[test]
fn a_folder_that_looks_new_right_after_launch_waits_before_saying_missing() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    assert!(root.join("format.json").exists());
    // Restarted while the provider lists nothing yet.
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let a = relaunch(&root, &clock, a);
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::Waiting, "not the missing folder, yet");
    assert!(!root.join("format.json").exists(), "nothing written");
    clock.advance(GRACE_MS);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::FolderGone);
    assert!(!root.join("format.json").exists(), "nothing written");
}

#[test]
fn a_folder_that_cant_be_listed_for_now_is_waited_for_not_missing() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    a.knobs.list_fails.store(true, Ordering::SeqCst);
    clock.advance(GRACE_MS);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::Waiting);
    a.knobs.list_fails.store(false, Ordering::SeqCst);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::Synced);
}

/// Copies the folder `from` to `to`, files and folders alike.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Every round, its format checks included, asks the folder only between
/// its beginning and its end, and ends what it began (nothing is held
/// between rounds, so a drive holding the folder can be ejected).
#[test]
fn every_round_ends_what_it_began() {
    let (_keep, clock, mut a, b) = pair();
    add(&mut a.study, 3);
    carry(&clock, &a, &b);
    a.sync.now();
    after(&clock, 0, &[&a, &b]);
    for d in [&a, &b] {
        assert_eq!(d.knobs.outside.load(Ordering::SeqCst), 0, "asked of the folder outside a round");
        assert_eq!(d.knobs.rounds_open.load(Ordering::SeqCst), 0, "a round left open");
    }
}

/// A round reads and writes the one folder it first looked at: a folder
/// swapped for an empty one mid-round, after the check that it still holds
/// a format, is never written, and the person is told the folder is gone,
/// never that it synced. On Apple systems only: elsewhere each call
/// reads the path afresh (docs/sync-format.md says what that leaves open).
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[test]
fn a_folder_swapped_mid_round_is_never_written() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    assert!(root.join("format.json").exists());
    let synced = a.sync.status().last_ok_ms;
    clock.advance(1_000);
    *a.knobs.swap_when_nested.lock().unwrap() = Some(root.clone());
    add(&mut a.study, 2);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert!(a.knobs.swap_when_nested.lock().unwrap().is_none(), "no round began inside a round");
    assert!(std::fs::read_dir(&root).unwrap().next().is_none(), "the empty folder was written");
    let status = a.sync.status();
    assert_eq!(status.state, SyncState::FolderGone);
    assert_eq!(status.last_ok_ms, synced, "the swapped round was taken for a sync");
}

/// A Kata folder replaced between rounds by a copy of itself (restored, or
/// made again by its provider) is the same folder to sync: it syncs on.
#[test]
fn a_folder_replaced_by_its_copy_syncs_on() {
    let (keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    assert!(root.join("format.json").exists());
    let copy = keep.path().join("copy");
    copy_tree(&root, &copy);
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::rename(&copy, &root).unwrap();
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::Synced);
}

/// A Kata folder that is a link is refused as a folder that isn't there,
/// as the sync format says, not retried as a passing failure.
#[test]
fn a_kata_folder_that_is_a_link_says_the_folder_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::create_dir_all(dir.path().join("made-up-provider")).unwrap();
    let root = dir.path().join("made-up-provider").join("Kata");
    std::os::unix::fs::symlink(&elsewhere, &root).unwrap();
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::FolderGone);
    assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none(), "nothing written through the link");
}

#[test]
fn the_folder_gone_says_so_and_sync_resumes() {
    let (keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    let away = keep.path().join("moved away");
    std::fs::rename(root.parent().unwrap(), &away).unwrap();
    clock.advance(GRACE_MS);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::FolderGone);
    std::fs::rename(&away, root.parent().unwrap()).unwrap();
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::Synced);
}

#[test]
fn a_newer_folder_stops_writing_and_says_update() {
    let (_keep, root) = shared_root("made-up-provider");
    std::fs::write(root.join("format.json"), b"{\"format\":2}").unwrap();
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    add(&mut a.study, 2);
    after(&clock, 0, &[&a]);
    let status = a.sync.status();
    assert_eq!(status.state, SyncState::NewerKata);
    assert_eq!(status.line, "Kata on another device is newer. Update Kata to keep syncing.");
    let written: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(written, ["format.json"], "nothing else written");
}

#[test]
fn a_full_disk_loses_nothing() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    a.knobs.full.store(true, Ordering::SeqCst);
    add(&mut a.study, 4);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.status().state, SyncState::DiskFull);
    assert_eq!(cards(&a.study), 4, "the library keeps every change");
    a.knobs.full.store(false, Ordering::SeqCst);
    a.sync.now();
    after(&clock, 0, &[&a]);
    let b = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&b]);
    assert_eq!(cards(&b.study), 4, "the next round published them");
}

#[test]
fn round_progress_counts_up_to_what_the_folder_claims() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    add(&mut a.study, 40);
    a.sync.now();
    after(&clock, 0, &[&a]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let b = device(&root, &clock, WATCHING);
    b.knobs.slow_ms.store(30, Ordering::SeqCst);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let until = Instant::now() + Duration::from_secs(5);
            while b.sync.rounds() == 0 && Instant::now() < until {
                if let SyncState::Syncing { applied, claimed } = b.sync.status().state {
                    seen.lock().unwrap().push((applied, claimed));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
    });
    b.sync.settle();
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty(), "progress was shown");
    let (_, claimed) = seen[0];
    assert!(claimed > 0);
    assert!(seen.iter().all(|&(applied, c)| c == claimed && applied <= claimed), "{seen:?}");
    assert_eq!(cards(&b.study), 40);
}

#[test]
fn no_path_reaches_the_page() {
    let (_keep, root) = shared_root("a-folder-only-this-machine-knows");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    let mut sent = Vec::new();
    after(&clock, 0, &[&a]);
    sent.push(serde_json::to_string(&a.sync.status()).unwrap());
    a.knobs.full.store(true, Ordering::SeqCst);
    add(&mut a.study, 1);
    a.sync.now();
    after(&clock, 0, &[&a]);
    sent.push(serde_json::to_string(&a.sync.status()).unwrap());
    a.knobs.full.store(false, Ordering::SeqCst);
    std::fs::remove_dir_all(&root).unwrap();
    a.sync.now();
    after(&clock, 0, &[&a]);
    sent.push(serde_json::to_string(&a.sync.status()).unwrap());
    for s in &sent {
        assert!(!s.contains("a-folder-only-this-machine-knows"), "{s}");
        assert!(!s.contains('/'), "{s}");
    }
}

#[test]
fn a_round_runs_on_focus() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    a.sync.focus();
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.rounds(), 2);
}

#[test]
fn a_change_in_the_folder_starts_a_round() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    a.sync.folder_changed();
    after(&clock, 249, &[&a]);
    assert_eq!(a.sync.rounds(), 1, "not until the folder settles");
    after(&clock, 1, &[&a]);
    assert_eq!(a.sync.rounds(), 2);
}

#[test]
fn nothing_runs_while_nothing_changes() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    for _ in 0..59 {
        after(&clock, 1_000, &[&a]);
    }
    assert_eq!(a.sync.rounds(), 1);
}

#[test]
fn a_safety_round_runs_every_60_seconds() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    after(&clock, 60_000, &[&a]);
    assert_eq!(a.sync.rounds(), 2);
    after(&clock, 60_000, &[&a]);
    assert_eq!(a.sync.rounds(), 3);
}

/// A round slowed to seconds by a slow folder.
fn slowed() -> (tempfile::TempDir, ManualClock, Device) {
    let (keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    after(&clock, 0, &[&a]);
    a.knobs.slow_ms.store(1_000, Ordering::SeqCst);
    add(&mut a.study, 2);
    a.sync.now();
    // The round is now under way on the service's thread.
    std::thread::sleep(Duration::from_millis(200));
    (keep, clock, a)
}

#[test]
fn study_never_waits_on_a_round() {
    let (_keep, _clock, mut a) = slowed();
    let started = Instant::now();
    a.study.today(&Day::utc(T0)).unwrap();
    add(&mut a.study, 1);
    assert!(started.elapsed() < Duration::from_millis(50), "{:?}", started.elapsed());
}

#[test]
fn a_relaunch_keeps_one_media_use_file() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    for _ in 0..3 {
        a.sync.now();
        after(&clock, 0, &[&a]);
        clock.advance(24 * 3_600_000);
        a = relaunch(&root, &clock, a);
    }
    a.sync.now();
    after(&clock, 0, &[&a]);
    let notes: Vec<_> =
        std::fs::read_dir(root.join("media-use")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(notes.len(), 1, "one note per install, however often it opens: {notes:?}");
}

#[test]
fn quitting_sends_a_write_still_waiting() {
    let (_keep, clock, mut a, b) = pair();
    after(&clock, 0, &[&a, &b]);
    add(&mut a.study, 2);
    a.sync.poke();
    a.sync.finish();
    b.sync.folder_changed();
    after(&clock, 250, &[&b]);
    assert_eq!(cards(&b.study), 2, "the last round carried them");
}

#[test]
fn stop_finishes_the_round_in_hand() {
    let (_keep, _clock, a) = slowed();
    let before = a.sync.rounds();
    a.sync.stop();
    assert_eq!(a.sync.rounds(), before + 1, "the round in hand finished");
}

/// A rewind pauses sync so no round's writer waits on it.
#[test]
fn pausing_finishes_the_round_in_hand_and_runs_none_until_resumed() {
    let (_keep, clock, mut a) = slowed();
    let before = a.sync.rounds();
    let paused = a.sync.pause();
    assert_eq!(a.sync.rounds(), before + 1, "the round in hand finished");
    add(&mut a.study, 1);
    a.sync.poke();
    a.sync.now();
    after(&clock, 120_000, &[&a]);
    assert_eq!(a.sync.rounds(), before + 1, "none while paused");
    drop(paused);
    after(&clock, 0, &[&a]);
    assert_eq!(a.sync.rounds(), before + 2, "what was asked runs once resumed");
}

const DAY: i64 = 24 * 60 * 60 * 1000;

#[test]
fn a_change_over_a_day_ahead_names_its_device_and_how_far() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let ahead = ManualClock::new(T0 + 3 * DAY);
    let a = device(&root, &clock, WATCHING);
    let mut b = device_writing_at(&root, &clock, &ahead, WATCHING);
    add(&mut b.study, 1);
    carry(&clock, &b, &a);
    let said = a.sync.status().clock_ahead.expect("said");
    assert_eq!(said.device, "another device");
    assert!((3 * DAY - 1_000..=3 * DAY).contains(&said.ahead_ms), "{}", said.ahead_ms);
    assert_eq!(b.sync.status().clock_ahead, None, "the device ahead isn't told of itself");
}

#[test]
fn a_change_under_a_day_ahead_says_nothing() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let ahead = ManualClock::new(T0 + 20 * 60 * 60 * 1000);
    let a = device(&root, &clock, WATCHING);
    let mut b = device_writing_at(&root, &clock, &ahead, WATCHING);
    add(&mut b.study, 1);
    carry(&clock, &b, &a);
    assert_eq!(cards(&a.study), 1);
    assert_eq!(a.sync.status().clock_ahead, None);
}

#[test]
fn a_clock_ahead_changes_nothing() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let ahead = ManualClock::new(T0 + 3 * DAY);
    let mut a = device(&root, &clock, WATCHING);
    let mut b = device_writing_at(&root, &clock, &ahead, WATCHING);
    let ids = add(&mut b.study, 2);
    carry(&clock, &b, &a);
    // Changes from both sides apply as dated, on both devices alike.
    a.study.edit_card(ids[0], vec![CardField::Front("Changed here".into())]).unwrap();
    add(&mut a.study, 1);
    carry(&clock, &a, &b);
    carry(&clock, &b, &a);
    for d in [&a, &b] {
        assert_eq!(cards(&d.study), 3);
        let shown = d.study.card(ids[0]).unwrap().unwrap();
        // An edit made after seeing a change takes effect, whatever the
        // clocks say (the core's rule for a slow device), on both alike.
        assert_eq!(shown.front, "Changed here");
    }
}

/// Decision 92: changes from before the last rewind that sync in later
/// come in on top, and the sync screen says so until a newer rewind.
#[test]
fn the_offline_device_note_shows_after_a_late_sync() {
    const HOUR: i64 = 60 * 60 * 1000;
    let (_keep, clock, mut a, mut b) = pair();
    let ids = add(&mut a.study, 2);
    carry(&clock, &a, &b);
    let point = a.study.rewind_points().unwrap().remove(0).key;
    clock.advance(HOUR);
    a.study.edit_card(ids[0], vec![CardField::Front("Changed on a".into())]).unwrap();
    // b, offline, writes before the rewind.
    b.study.edit_card(ids[1], vec![CardField::Extra("Note from b".into())]).unwrap();
    clock.advance(HOUR);
    a.study.rewind(&point, &|_, _| {}).unwrap();
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert!(!a.sync.status().offline_note, "nothing late yet");
    carry(&clock, &b, &a);
    assert_eq!(a.study.card(ids[1]).unwrap().unwrap().extra, "Note from b");
    assert!(a.sync.status().offline_note);
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert!(a.sync.status().offline_note, "said until a newer rewind");
    clock.advance(HOUR);
    let newest = a.study.rewind_points().unwrap().remove(0).key;
    a.study.edit_card(ids[0], vec![CardField::Front("Again".into())]).unwrap();
    clock.advance(HOUR);
    a.study.rewind(&newest, &|_, _| {}).unwrap();
    a.sync.now();
    after(&clock, 0, &[&a]);
    assert!(!a.sync.status().offline_note, "a newer rewind starts afresh");
}

#[test]
fn a_card_deleted_elsewhere_is_set_aside_when_next_used() {
    let (_keep, clock, mut a, mut b) = pair();
    let ids = add(&mut a.study, 2);
    carry(&clock, &a, &b);
    let asked = front(ids[0]);
    b.study.delete(EntityRef::Card(ids[0])).unwrap();
    carry(&clock, &b, &a);
    let answered = a.study.review(asked, Grade::Good, StudyMode::Flip, 3_000);
    assert!(matches!(answered, Err(kata_core::CoreError::NotFound(_))), "{answered:?}");
    assert_eq!(cards(&a.study), 1, "the count of what's left stays true");
}

#[test]
fn a_typed_card_changed_elsewhere_shows_the_change() {
    let (_keep, clock, mut a, mut b) = pair();
    let deck = a.study.create_deck("Typed", None).unwrap();
    let card = NewCard {
        kind: CardKind::Typed,
        front: "Capital of a made-up land?".into(),
        back: "Nowhere".into(),
        extra: String::new(),
        tags: vec![],
    };
    let id = a.study.add_card(deck, card).unwrap();
    carry(&clock, &a, &b);
    b.study.edit_card(id, vec![CardField::Back("Nowhere at all, in a long answer".into())]).unwrap();
    carry(&clock, &b, &a);
    let shown = a.study.card(id).unwrap().unwrap();
    assert_eq!(shown.back, "Nowhere at all, in a long answer", "the change is shown");
}

#[test]
fn a_card_suspended_elsewhere_keeps_the_answer_given() {
    let (_keep, clock, mut a, mut b) = pair();
    let ids = add(&mut a.study, 1);
    carry(&clock, &a, &b);
    let asked = front(ids[0]);
    b.study.edit_card(ids[0], vec![CardField::Suspended(true)]).unwrap();
    carry(&clock, &b, &a);
    a.study.review(asked, Grade::Good, StudyMode::Flip, 3_000).unwrap();
    carry(&clock, &a, &b);
    for d in [&a, &b] {
        assert!(d.study.card(ids[0]).unwrap().unwrap().suspended);
        let deck = &d.study.decks(&Day::utc(T0)).unwrap()[0];
        assert_eq!(deck.reviewed_today, 1);
    }
}

#[test]
fn deck_modes_recheck_after_a_round() {
    let (_keep, clock, mut a, mut b) = pair();
    let ids = add(&mut a.study, 1);
    a.study
        .edit_card(ids[0], vec![CardField::Back("An answer far too long to type out at all, ".repeat(4))])
        .unwrap();
    carry(&clock, &a, &b);
    let typed = |lib: &Library| {
        let query = StudyQuery {
            scope: Scope::All,
            mode: StudyMode::Typed,
            day: Day::utc(T0),
            cards: None,
            ask: Ask::AllDue,
        };
        lib.study(&query, None, 10).unwrap().prompts.len()
    };
    assert_eq!(typed(&a.study), 0);
    b.study.edit_card(ids[0], vec![CardField::Back("Short".into())]).unwrap();
    carry(&clock, &b, &a);
    assert_eq!(typed(&a.study), 1, "typing is offered once the round brings a short answer");
}

#[test]
fn the_folder_chosen_is_kept_and_resumed_on_opening() {
    use kata_app::sync::app::SyncHandle;
    use kata_app::sync::folder_choice::{FolderChoice, SyncSettings};
    let data = tempfile::tempdir().unwrap();
    let shared = tempfile::tempdir().unwrap();
    let study = Library::open(&data.path().join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    let handle = SyncHandle::default();
    handle.opened(data.path(), study.device());
    assert_eq!(handle.status().state, SyncState::Off);
    handle.choose(shared.path()).unwrap();
    let status = handle.status();
    let name = shared.path().file_name().map(|n| format!("{} \u{203a} Kata", n.to_string_lossy()));
    assert_eq!(status.folder, name);
    assert!(shared.path().join("Kata").is_dir(), "sync files go in a Kata folder inside");
    handle.stop();
    // Opened again: the choice is kept, and sync starts on it.
    let again = SyncHandle::default();
    again.opened(data.path(), study.device());
    assert_ne!(again.status().state, SyncState::Off);
    again.device_only().unwrap();
    assert_eq!(again.status().state, SyncState::Off);
    let kept = SyncSettings::load(data.path()).unwrap();
    assert_eq!(kept.choice, Some(FolderChoice::DeviceOnly));
}

#[test]
fn joining_a_folder_fills_the_library_with_progress() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    add(&mut a.study, 40);
    a.sync.now();
    after(&clock, 0, &[&a]);
    // Slow from the first round, which starts at once: set after, a quick
    // round could finish before there was progress to see.
    let knobs = Knobs::default();
    knobs.slow_ms.store(30, Ordering::SeqCst);
    let b = start_in(tempfile::tempdir().unwrap(), &root, &clock, &clock, WATCHING, knobs);
    let fresh = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    assert!(
        first_launch(SyncSettings::load(b.dir.path()).unwrap().choice.as_ref(), &fresh).unwrap(),
        "a new device asks where cards live"
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let until = Instant::now() + Duration::from_secs(5);
            while b.sync.rounds() == 0 && Instant::now() < until {
                if let SyncState::Syncing { applied, claimed } = b.sync.status().state {
                    seen.lock().unwrap().push((applied, claimed));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
    });
    b.sync.settle();
    assert!(seen.lock().unwrap().iter().any(|&(applied, claimed)| claimed > 0 && applied <= claimed));
    assert_eq!(cards(&b.study), 40);
    assert!(
        !first_launch(SyncSettings::load(b.dir.path()).unwrap().choice.as_ref(), &b.study).unwrap(),
        "a filled library never asks again"
    );
}

#[test]
fn a_device_that_was_in_a_folder_before_keeps_its_choice() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = SyncSettings::load(dir.path()).unwrap();
    settings.choose(FolderChoice::Path(PathBuf::from("/made/up/Shared")));
    settings.save(dir.path()).unwrap();
    // Its library is still empty: the folder hadn't reached it yet.
    let empty = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let back = SyncSettings::load(dir.path()).unwrap();
    assert!(!first_launch(back.choice.as_ref(), &empty).unwrap());
    assert_eq!(back.choice, Some(FolderChoice::Path(PathBuf::from("/made/up/Shared"))));
    let mut only_here = back;
    only_here.choose(FolderChoice::DeviceOnly);
    assert!(!first_launch(only_here.choice.as_ref(), &empty).unwrap());
}

#[test]
fn no_network_still_reaches_home() {
    let (_keep, root) = shared_root("made-up-provider");
    let clock = ManualClock::new(T0);
    let mut a = device(&root, &clock, WATCHING);
    add(&mut a.study, 5);
    a.sync.now();
    after(&clock, 0, &[&a]);
    // iCloud offline: every change file is still a placeholder on this device.
    let mut placed = 0;
    for entry in walk(&root) {
        let name = entry.file_name().unwrap().to_string_lossy().into_owned();
        if entry.is_file() && name != "format.json" && !name.starts_with('.') {
            std::fs::rename(&entry, entry.with_file_name(format!(".{name}.icloud"))).unwrap();
            placed += 1;
        }
    }
    assert!(placed > 0);
    let b = device(&root, &clock, WATCHING);
    b.sync.settle();
    let status = b.sync.status();
    assert_eq!(status.state, SyncState::Waiting, "{}", status.line);
    assert_eq!(status.line, "Waiting for changes from your other devices to arrive");
    assert_eq!(cards(&b.study), 0);
    assert!(b.study.decks(&Day::utc(T0)).is_ok(), "the library opens for Home");
}

/// Every file under `dir`, folders walked.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn settings_that_cant_be_read_arent_written_over_by_a_round() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let (_keep, root) = shared_root("unreadable");
    let clock = ManualClock::new(T0);
    let mut kept = SyncSettings::load(dir.path()).unwrap();
    kept.choose(FolderChoice::Path(root.parent().unwrap().to_path_buf()));
    kept.save(dir.path()).unwrap();
    let file = dir.path().join("sync.json");
    let before = std::fs::read(&file).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let d = start_in(dir, &root, &clock, &clock, WATCHING, Knobs::default());
    d.sync.settle();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(root.join("format.json").is_file(), "the round ran");
    assert_eq!(std::fs::read(&file).unwrap(), before, "the choice and install are still there");
    d.sync.stop();
}

/// A clock that counts how often it is read: a worker that spins reads it
/// every millisecond.
struct Counting {
    inner: ManualClock,
    reads: Arc<AtomicU64>,
}

impl kata_core::clock::WallClock for Counting {
    fn now_ms(&self) -> i64 {
        self.reads.fetch_add(1, Ordering::SeqCst);
        kata_core::clock::WallClock::now_ms(&self.inner)
    }
}

#[test]
fn a_paused_worker_with_a_write_owed_waits_rather_than_spins() {
    let dir = tempfile::tempdir().unwrap();
    let (_keep, root) = shared_root("spin");
    let clock = ManualClock::new(T0);
    let reads = Arc::new(AtomicU64::new(0));
    let file = dir.path().join("library.kata");
    let study = Library::open(&file, Box::new(clock.clone())).unwrap();
    let sync = SyncService::start(Parts {
        library: Library::open(&file, Box::new(clock.clone())).unwrap(),
        folder: Some(Picked {
            folder: Box::new(LocalFolder::new(root.clone())),
            name: "Kata sync".into(),
            may_lag: true,
            unreachable: false,
        }),
        data_dir: dir.path().to_path_buf(),
        unsaved: None,
        study_writer: Some(study.device()),
        timing: WATCHING,
        clock: SharedClock(Arc::new(Counting { inner: clock.clone(), reads: Arc::clone(&reads) })),
        on_changes: None,
    });
    sync.settle();
    let held = sync.pause();
    sync.poke();
    sync.settle();
    // The write is due now, but the pause holds it.
    clock.advance(10_000);
    sync.settle();
    let before = reads.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    let during = reads.load(Ordering::SeqCst) - before;
    drop(held);
    sync.stop();
    assert!(during < 20, "the clock was read {during} times in half a second");
}

/// Kept on this device only (and every restored library): a write owed has
/// nowhere to go, so the worker waits rather than looking again at once.
#[test]
fn a_device_only_worker_with_a_write_owed_waits_rather_than_spins() {
    let dir = tempfile::tempdir().unwrap();
    let clock = ManualClock::new(T0);
    let reads = Arc::new(AtomicU64::new(0));
    let file = dir.path().join("library.kata");
    let study = Library::open(&file, Box::new(clock.clone())).unwrap();
    let sync = SyncService::start(Parts {
        library: Library::open(&file, Box::new(clock.clone())).unwrap(),
        folder: None,
        data_dir: dir.path().to_path_buf(),
        unsaved: None,
        study_writer: Some(study.device()),
        timing: WATCHING,
        clock: SharedClock(Arc::new(Counting { inner: clock.clone(), reads: Arc::clone(&reads) })),
        on_changes: None,
    });
    sync.settle();
    sync.poke();
    sync.settle();
    clock.advance(10_000);
    sync.settle();
    let before = reads.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(500));
    let during = reads.load(Ordering::SeqCst) - before;
    sync.stop();
    assert!(during < 20, "the clock was read {during} times in half a second");
}

/// Settings just chosen that couldn't be saved are the ones used, not the
/// file's older ones, and are saved once they can be: by the next round, or
/// on quitting if none comes first.
#[test]
fn settings_that_couldnt_be_saved_are_used_and_saved_later() {
    for quits_first in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (_keep, root) = shared_root("unsaved");
        let clock = ManualClock::new(T0);
        let file = dir.path().join("library.kata");
        let study = Library::open(&file, Box::new(clock.clone())).unwrap();
        let mut older = SyncSettings::load(dir.path()).unwrap();
        older.choose(FolderChoice::Path(root.parent().unwrap().to_path_buf()));
        older.seen_format = true;
        older.save(dir.path()).unwrap();
        let chosen =
            SyncSettings { seen_format: false, within: Within::Child("kata".into()), ..older.clone() };
        // Where the settings are written first: in the way, so none are saved.
        let in_the_way = dir.path().join(".sync.json.new");
        std::fs::create_dir(&in_the_way).unwrap();
        let sync = SyncService::start(Parts {
            library: Library::open(&file, Box::new(clock.clone())).unwrap(),
            folder: Some(Picked {
                folder: Box::new(LocalFolder::new(root.clone())),
                name: "Kata sync".into(),
                may_lag: true,
                unreachable: false,
            }),
            data_dir: dir.path().to_path_buf(),
            unsaved: Some(chosen.clone()),
            study_writer: Some(study.device()),
            timing: WATCHING,
            clock: SharedClock(Arc::new(clock.clone())),
            on_changes: None,
        });
        sync.settle();
        assert_eq!(sync.status().state, SyncState::Synced, "the guard is down, as chosen");
        assert_eq!(SyncSettings::load(dir.path()).unwrap(), older);
        std::fs::remove_dir(&in_the_way).unwrap();
        if !quits_first {
            sync.now();
            sync.settle();
            let saved = SyncSettings::load(dir.path()).unwrap();
            assert_eq!(saved, SyncSettings { seen_format: true, ..chosen.clone() });
        }
        sync.stop();
        let saved = SyncSettings::load(dir.path()).unwrap();
        assert_eq!(saved, SyncSettings { seen_format: true, ..chosen }, "quits first: {quits_first}");
    }
}
