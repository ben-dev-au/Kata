// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's data folder, held by one Kata at a time. A second Kata opened
//! beside the first (`open -n`, or the binary run twice) can't hold it, so
//! it never writes the writes kept from quitting, nor keeps its own in the
//! same file; it shows that another copy has the library open instead.
//!
//! Held by two exclusive locks, each released by the system when the Kata
//! holding it ends, however it ends (a crash, or the app's own exit, which
//! drops nothing): one on a small file in the folder, and one on a file in
//! a folder on this machine's own disk, named by which folder the data
//! folder is on its disk (device and inode), so every spelling of its path
//! names one lock. That lock is taken in the app's cache folder and in the
//! system's temporary folder (`$TMPDIR`) too, which is always on this
//! machine: in a network home the cache folder may be on a disk that
//! takes no locks. Taking both, not the second only when the first fails,
//! means a lock failing for one Kata alone never lets two in. A lock that
//! fails in passing (no locks free just now) is tried again. Kata never
//! removes a lock file: removing one lets two holders in. A cleaner
//! emptying either folder can, so before each keep or replay each local
//! lock file is checked to be still the one held. One gone is taken
//! again; if another Kata took it first, this one stands down, as if
//! unguarded, until that Kata lets go: then the next check takes it back,
//! looking at most once a second, the folder's own lock asked as it was
//! when held. A local lock that can't be made or taken for a disk fault,
//! while opening or after, is tried again as often, until it is.
//!
//! On macOS `$TMPDIR` is a folder of each user's own, as the cache folder
//! is: two Katas of one user share both, and so are kept apart by them.
//! Two users sharing one data folder have neither in common, and are kept
//! apart only by the folder's own lock.
//!
//! The local lock keeps a second Kata on this machine out even where the
//! data folder's disk takes no locks (some network homes), and whichever
//! lock a flaky disk grants. Two machines using one network home at the
//! same moment are kept apart only by the folder's own lock, where the disk
//! takes one: SQLite itself isn't safe across machines there, so that case
//! is not guarded further.
//!
//! Where neither lock can be had, the library still opens unguarded: writes
//! left on quitting are kept in a file of this session's own, and nothing
//! kept is written until a Kata holds the folder. The local locks are tried
//! again, at most once a second, so this one may come to hold it.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// The lock file's name in the data folder; the `kata` command tries it to
/// learn whether Kata is open.
pub use kata_api::lock::LOCK_FILE;

/// How often a lock that fails is tried, and the pause before each retry.
const LOCK_TRIES: u32 = 3;
const LOCK_PAUSE: Duration = Duration::from_millis(50);

/// How often a Kata stood down looks again for the other to have let go.
const RETAKE_EVERY: Duration = Duration::from_secs(1);

/// What keeps other Katas out of the folder: each lock file held open,
/// closing it lets go.
#[derive(Debug, Default)]
struct Guard {
    #[allow(dead_code, reason = "held for its lock, never read")]
    folder: Option<File>,
    /// One in each local folder that takes a lock: taken again if its file
    /// is deleted, or all let go to another Kata.
    local: Mutex<Vec<LocalLock>>,
    /// Where the local locks were, once let go to another Kata: taken back
    /// once that one lets go of them.
    let_go: Mutex<LetGo>,
    /// Local locks that couldn't be made or taken (a disk fault), where
    /// another Kata held none: tried again, so a fault that clears never
    /// leaves the folder unheld for good.
    untaken: Mutex<LetGo>,
}

/// Local locks not held now, and when this one last looked to take them.
#[derive(Debug, Default)]
struct LetGo {
    paths: Vec<PathBuf>,
    looked: Option<Instant>,
}

/// The lock on this machine's own disk, and where its file is.
#[derive(Debug)]
struct LocalLock {
    file: File,
    path: PathBuf,
}

impl LocalLock {
    /// Whether the file at its path is still the one held: a file deleted
    /// and made again is another, which another Kata may hold.
    fn still_there(&self) -> bool {
        match (fs::metadata(&self.path), self.file.metadata()) {
            (Ok(there), Ok(held)) => same_file(&there, &held),
            _ => false,
        }
    }
}

/// Locks the folder's own file: the system's, or a test's, for a disk that
/// takes no locks.
type FolderLock = Box<dyn FnMut(&File) -> Result<(), TryLockError> + Send>;

/// Syncs a folder's list of names in place of the disk's own sync: a
/// test's, which counts or fails it.
type SyncNames = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// The data folder, held by this Kata alone while this lives, unless
/// [`DataFolder::is_held`] says otherwise.
pub struct DataFolder {
    path: PathBuf,
    guard: Guard,
    sync: Option<SyncNames>,
    full: FullSync,
    /// How the folder's own file is locked, as it was when held.
    lock: Mutex<FolderLock>,
    /// How often a Kata stood down looks again for the other to let go.
    retake_every: Duration,
    /// Files in it this session leaves as they are, by name.
    left: Mutex<HashSet<String>>,
}

/// Asks the drive itself to write a file's bytes through: the system's
/// own, or a test's, which refuses as some network disks do.
type FullSync = Arc<dyn Fn(&File) -> io::Result<()> + Send + Sync>;

impl fmt::Debug for DataFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataFolder")
            .field("path", &self.path)
            .field("guard", &self.guard)
            .finish_non_exhaustive()
    }
}

/// Set the damaged file at `path` aside, beside it, as `<name>.damaged`, or
/// `<name>.damaged 2` and on if that is taken, so an earlier one kept
/// aside isn't replaced (short of 999 of them).
///
/// # Errors
/// When the file can't be renamed.
pub fn keep_aside(path: &Path) -> io::Result<()> {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let free = (1..=999_u32)
        .map(|n| if n == 1 { format!("{name}.damaged") } else { format!("{name}.damaged {n}") })
        .map(|kept| path.with_file_name(kept))
        .find(|kept| !kept.exists())
        .unwrap_or_else(|| path.with_file_name(format!("{name}.damaged")));
    fs::rename(path, free)
}

/// Why the folder couldn't be held.
#[derive(Debug)]
pub enum NotHeld {
    /// Another Kata holds it.
    Elsewhere,
    /// The folder or its lock file couldn't be made.
    Disk(io::Error),
}

impl DataFolder {
    /// Hold `path`, making it if need be, locking it here as well in
    /// `local`, a folder on this machine's own disk, and in the system's
    /// temporary folder.
    ///
    /// # Errors
    /// `Elsewhere` while another Kata holds it; `Disk` when the folder or
    /// its lock file can't be made.
    pub fn hold(path: &Path, local: &Path) -> Result<Self, NotHeld> {
        Self::hold_with(path, local, File::try_lock)
    }

    /// As [`DataFolder::hold`], locking the folder's own file with `lock`:
    /// for tests, a disk that takes no locks.
    ///
    /// # Errors
    /// As [`DataFolder::hold`].
    pub fn hold_with(
        path: &Path,
        local: &Path,
        lock: impl FnMut(&File) -> Result<(), TryLockError> + Send + 'static,
    ) -> Result<Self, NotHeld> {
        Self::hold_in(path, &[local, &std::env::temp_dir()], lock)
    }

    /// As [`DataFolder::hold_with`], locking it here in each of `locals`
    /// only: for tests, a machine with no folder that takes a lock.
    ///
    /// # Errors
    /// As [`DataFolder::hold`].
    pub fn hold_in(
        path: &Path,
        locals: &[&Path],
        mut lock: impl FnMut(&File) -> Result<(), TryLockError> + Send + 'static,
    ) -> Result<Self, NotHeld> {
        fs::create_dir_all(path).map_err(NotHeld::Disk)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join(LOCK_FILE))
            .map_err(NotHeld::Disk)?;
        let folder = locked(file, &mut lock, LOCK_PAUSE).map_err(|()| NotHeld::Elsewhere)?;
        let (local, untaken) = local_locks(path, locals).map_err(|()| NotHeld::Elsewhere)?;
        let mut guard = Guard {
            folder,
            local: Mutex::new(local),
            let_go: Mutex::new(LetGo::default()),
            untaken: Mutex::new(LetGo { paths: untaken, looked: Some(Instant::now()) }),
        };
        if guard.folder.is_none() && guard.local.get_mut().unwrap_or_else(PoisonError::into_inner).is_empty()
        {
            eprintln!("kata: the data folder can't be locked here; it opens unguarded");
        }
        Ok(Self {
            path: path.to_path_buf(),
            guard,
            sync: None,
            full: Arc::new(File::sync_all),
            lock: Mutex::new(Box::new(lock)),
            retake_every: RETAKE_EVERY,
            left: Mutex::new(HashSet::new()),
        })
    }

    /// Whether this Kata holds the folder alone, by either lock. Only then
    /// is the file of kept writes read or written.
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.guard.folder.is_some() || self.local_held()
    }

    /// Whether this Kata let go of its locks here because another Kata
    /// took one, and waits for that one to let go: another copy has the
    /// folder, rather than no lock being had at all.
    #[must_use]
    pub fn stood_down(&self) -> bool {
        !self.guard.let_go.lock().unwrap_or_else(PoisonError::into_inner).paths.is_empty()
    }

    /// Whether a lock on this machine is held, its file still the one
    /// locked. One deleted (a cleaner emptying its folder) is taken again,
    /// unless another Kata took it first: then this one lets them all go,
    /// and takes them back once that one has let go of every one, looking
    /// at most once each [`RETAKE_EVERY`]. One that can't be made or taken
    /// for a disk fault is tried again as often, until it is. Asked under
    /// the guard's locks, so a lock failing in passing is tried again at
    /// once, never paused.
    fn local_held(&self) -> bool {
        let mut local = self.guard.local.lock().unwrap_or_else(PoisonError::into_inner);
        let mut let_go = self.guard.let_go.lock().unwrap_or_else(PoisonError::into_inner);
        let mut untaken = self.guard.untaken.lock().unwrap_or_else(PoisonError::into_inner);
        if !let_go.paths.is_empty() {
            if let_go.looked.is_some_and(|at| at.elapsed() < self.retake_every) {
                return false;
            }
            let_go.looked = Some(Instant::now());
            if !self.folder_lock_free() {
                return false;
            }
            let taken = let_go.paths.iter().map(|path| take_local(path, Duration::ZERO));
            let Ok(again) = taken.collect::<Result<Vec<_>, ()>>() else {
                return false;
            };
            eprintln!("kata: the other Kata let go of the data folder; this one holds it again");
            for (path, again) in std::mem::take(&mut let_go.paths).into_iter().zip(again) {
                match again {
                    Some(held) => local.push(held),
                    None => untaken.paths.push(path),
                }
            }
            *let_go = LetGo::default();
        }
        if !untaken.paths.is_empty() && untaken.looked.is_none_or(|at| at.elapsed() >= self.retake_every) {
            untaken.looked = Some(Instant::now());
            if self.folder_lock_free() {
                for path in std::mem::take(&mut untaken.paths) {
                    match take_local(&path, Duration::ZERO) {
                        Ok(Some(held)) => local.push(held),
                        Ok(None) => untaken.paths.push(path),
                        Err(()) => {
                            eprintln!(
                                "kata: another Kata holds the data folder's lock on this machine; this one stands down"
                            );
                            let mut paths: Vec<PathBuf> = local.drain(..).map(|held| held.path).collect();
                            paths.push(path);
                            paths.append(&mut untaken.paths);
                            *let_go = LetGo { paths, looked: Some(Instant::now()) };
                            return false;
                        }
                    }
                }
            }
        }
        let mut paths: Vec<PathBuf> = local.iter().map(|held| held.path.clone()).collect();
        let mut kept = Vec::with_capacity(local.len());
        for held in local.drain(..) {
            if held.still_there() {
                kept.push(held);
                continue;
            }
            eprintln!("kata: the data folder's lock on this machine was deleted; taking it again");
            let again =
                if self.folder_lock_free() { take_local(&held.path, Duration::ZERO) } else { Err(()) };
            match again {
                Ok(Some(again)) => kept.push(again),
                // Not made for a disk fault: tried again later.
                Ok(None) => {
                    untaken.paths.push(held.path);
                    untaken.looked = Some(Instant::now());
                }
                Err(()) => {
                    eprintln!(
                        "kata: another Kata took the data folder's lock on this machine; this one stands down"
                    );
                    paths.append(&mut untaken.paths);
                    *let_go = LetGo { paths, looked: Some(Instant::now()) };
                    return false;
                }
            }
        }
        *local = kept;
        !local.is_empty()
    }

    /// Whether no other Kata holds the folder's own lock, for taking the
    /// locks on this machine again: a deleted one made again is a new file,
    /// which proves nothing about who holds the folder. Where the folder's
    /// disk takes no locks, nothing says otherwise.
    fn folder_lock_free(&self) -> bool {
        let Ok(file) =
            File::options().create(true).truncate(false).write(true).open(self.path.join(LOCK_FILE))
        else {
            return true;
        };
        // Locked as it was when held, so a test's disk is its own here too.
        // Held only for the look, and let go at once. Asked only while this
        // Kata holds no lock on that file itself.
        let mut lock = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        locked(file, &mut *lock, Duration::ZERO).is_ok()
    }

    /// As held, syncing its list of names with `sync` in place of the
    /// disk's: for tests, a sync that is counted, or that fails.
    #[must_use]
    pub fn syncing_with(self, sync: impl Fn(&Path) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self { sync: Some(Arc::new(sync)), ..self }
    }

    /// As held, a Kata stood down looking again for the other to let go at
    /// most once each `every`, in place of each second: for tests, which
    /// look again at once.
    #[must_use]
    pub fn retaking_every(self, every: Duration) -> Self {
        Self { retake_every: every, ..self }
    }

    /// As held, asking the drive to write through with `full` in place of
    /// the system's: for tests, a disk that refuses, as some network disks
    /// do.
    #[must_use]
    pub fn full_sync_with(self, full: impl Fn(&File) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self { full: Arc::new(full), ..self }
    }

    /// Where the folder is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Leave the file `name` in the folder as it is for the rest of this
    /// session: `true` the first time.
    pub fn leave(&self, name: &str) -> bool {
        self.left.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_owned())
    }

    /// Whether this session leaves the file `name` as it is.
    #[must_use]
    pub fn leaves(&self, name: &str) -> bool {
        self.left.lock().unwrap_or_else(PoisonError::into_inner).contains(name)
    }

    /// Make `file`'s bytes lasting, the drive asked to write them through.
    /// A disk that refuses that (SMB and some network disks refuse macOS's
    /// `F_FULLFSYNC` as not supported) gets the system's plain sync
    /// instead, as SQLite falls back to. Any other error is a failure: the
    /// bytes may not be on the disk at all.
    ///
    /// # Errors
    /// The disk's.
    pub fn sync_file(&self, file: &File) -> io::Result<()> {
        match (self.full)(file) {
            Err(refused) if refuses_full_sync(&refused) => plain_sync(file).inspect(|()| {
                eprintln!("kata: the disk won't write through to the drive ({refused}); synced plainly");
            }),
            synced => synced,
        }
    }

    /// Make the folder's list of names lasting, after a change to it: a
    /// rename or a removal.
    ///
    /// # Errors
    /// The disk's, when the folder can't be synced.
    pub fn sync_names(&self) -> io::Result<()> {
        match &self.sync {
            Some(sync) => sync(&self.path),
            None if cfg!(unix) => self.sync_file(&File::open(&self.path)?),
            // Windows can't open a folder as a file; its renames are journalled.
            None => Ok(()),
        }
    }
}

/// `file`, locked with `lock`, tried again after `pause` if it fails in
/// passing: `None` if it can't be locked at all; `Err` while another Kata
/// holds it.
fn locked(
    file: File,
    mut lock: impl FnMut(&File) -> Result<(), TryLockError>,
    pause: Duration,
) -> Result<Option<File>, ()> {
    let mut tries = 1;
    loop {
        match lock(&file) {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) if tries == LOCK_TRIES => return Err(()),
            Err(TryLockError::Error(e)) if tries == LOCK_TRIES => {
                eprintln!("kata: a lock on the data folder couldn't be taken: {e}");
                return Ok(None);
            }
            // Held: by another Kata, or by a `kata` command asking for a
            // moment whether Kata is open; asked again before saying which.
            Err(TryLockError::WouldBlock | TryLockError::Error(_)) => {
                if !pause.is_zero() {
                    thread::sleep(pause);
                }
                tries += 1;
            }
        }
    }
}

/// The locks for the data folder at `path` in each of `locals`, on this
/// machine's own disk, and where those that couldn't be made or taken
/// would be, to try again later. A folder named twice (the temporary
/// folder standing in for the cache) is locked once: a second lock on one
/// file would find it taken.
fn local_locks(path: &Path, locals: &[&Path]) -> Result<(Vec<LocalLock>, Vec<PathBuf>), ()> {
    let name = match lock_name(path) {
        Ok(name) => name,
        Err(e) => {
            eprintln!("kata: the data folder's lock on this machine couldn't be named: {e}");
            return Ok((Vec::new(), Vec::new()));
        }
    };
    let (mut taken, mut untaken): (Vec<LocalLock>, Vec<PathBuf>) = (Vec::new(), Vec::new());
    let mut seen = Vec::new();
    for local in locals {
        let folder = fs::canonicalize(local).unwrap_or_else(|_| local.to_path_buf());
        if seen.contains(&folder) {
            continue;
        }
        let path = folder.join(&name);
        match take_local(&path, LOCK_PAUSE)? {
            Some(held) => taken.push(held),
            None => untaken.push(path),
        }
        seen.push(folder);
    }
    Ok((taken, untaken))
}

/// Lock the file at `path`, making it and its folder if need be, tried
/// again after `pause` if it fails in passing: `None` if it can't be made
/// or locked, `Err` while another Kata holds it.
fn take_local(path: &Path, pause: Duration) -> Result<Option<LocalLock>, ()> {
    let made = path.parent().map_or(Ok(()), fs::create_dir_all);
    let file = made.and_then(|()| File::options().create(true).truncate(false).write(true).open(path));
    match file {
        Ok(file) => {
            Ok(locked(file, File::try_lock, pause)?.map(|file| LocalLock { file, path: path.to_path_buf() }))
        }
        Err(e) => {
            eprintln!("kata: the data folder's lock on this machine couldn't be made: {e}");
            Ok(None)
        }
    }
}

/// The local lock's name for the data folder at `path`: which folder it is
/// on its disk, so every spelling of the path (a link, or macOS's
/// `/System/Volumes/Data` firmlinks) names one lock.
#[cfg(unix)]
fn lock_name(path: &Path) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt as _;
    let folder = fs::metadata(path)?;
    Ok(format!("kata-{:x}-{:x}.lock", folder.dev(), folder.ino()))
}

/// Where the disk gives no inode in stable Rust, the canonical path names
/// the lock.
#[cfg(not(unix))]
fn lock_name(path: &Path) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let named = fs::canonicalize(path)?;
    let hash = Sha256::digest(named.as_os_str().as_encoded_bytes());
    Ok(hash.iter().take(16).fold(String::from("kata-"), |mut name, b| {
        let _ = write!(name, "{b:02x}");
        name
    }) + ".lock")
}

/// Whether `a` and `b` describe one file.
#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// Without inodes, a file at the path is taken as the one held.
#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    true
}

/// Whether `error` is a disk refusing macOS's `F_FULLFSYNC` as one it
/// doesn't take, as SMB and some network disks do.
#[cfg(target_os = "macos")]
fn refuses_full_sync(error: &io::Error) -> bool {
    use rustix::io::Errno;
    Errno::from_io_error(error)
        .is_some_and(|errno| [Errno::NOTSUP, Errno::NOTTY, Errno::INVAL].contains(&errno))
}

/// Elsewhere a full sync is the system's plain one: nothing to fall back to.
#[cfg(not(target_os = "macos"))]
fn refuses_full_sync(_error: &io::Error) -> bool {
    false
}

/// The system's plain sync: the bytes reach the drive, maybe not past
/// its cache.
#[cfg(target_os = "macos")]
fn plain_sync(file: &File) -> io::Result<()> {
    rustix::fs::fsync(file).map_err(io::Error::from)
}

#[cfg(not(target_os = "macos"))]
fn plain_sync(file: &File) -> io::Result<()> {
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_holding_the_lock_for_a_moment_doesnt_stop_kata_opening() {
        let dir = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path()).unwrap();
        File::create(dir.path().join(LOCK_FILE)).unwrap();
        // A `kata` command asking whether Kata is open, as Kata starts.
        let probe = File::open(dir.path().join(LOCK_FILE)).unwrap();
        probe.try_lock_shared().unwrap();
        let letting_go = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            drop(probe);
        });
        let held = DataFolder::hold_in(dir.path(), &[local.path()], File::try_lock);
        letting_go.join().unwrap();
        assert!(held.is_ok(), "a moment's probe isn't another Kata");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_be_opened_fails_its_sync() {
        let dir = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        let held = DataFolder::hold_in(dir.path(), &[local.path()], File::try_lock).unwrap();
        held.sync_names().unwrap();
        fs::remove_dir_all(dir.path()).unwrap();
        assert!(held.sync_names().is_err());
    }
}
