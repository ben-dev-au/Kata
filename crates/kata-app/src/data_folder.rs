// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's data folder, held by one Kata at a time. A second Kata opened
//! beside the first (`open -n`, or the binary run twice) can't hold it, so
//! it never writes the writes kept from quitting, nor keeps its own in the
//! same file; it shows that another copy has the library open instead.
//!
//! Held by an exclusive lock on a small file in the folder, released by
//! the system when the Kata holding it ends, however it ends. The file is
//! never removed: removing a lock file lets two holders in. A lock that
//! fails in passing (no locks free just now) is tried again.
//!
//! On a disk that takes no locks at all (some network homes) the folder is
//! held by a [`Lease`] instead. Where neither can be had, the library still
//! opens unguarded: writes left on quitting are kept in a file of this
//! session's own, and nothing kept is written until a Kata holds the folder.

use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::lease::{Lease, NotLeased};

/// The lock file's name in the data folder.
pub const LOCK_FILE: &str = "kata.lock";

/// The lease file's name in the data folder, on a disk that takes no locks.
pub const LEASE_FILE: &str = "kata.lease";

/// How often a lease is renewed. One left standing still for
/// [`crate::lease::STILL_BEATS`] beats is taken over.
pub const BEAT: Duration = Duration::from_secs(1);

/// How often a lock that fails is tried, and the pause before each retry.
const LOCK_TRIES: u32 = 3;
const LOCK_PAUSE: Duration = Duration::from_millis(50);

/// What keeps other Katas out of the folder.
#[derive(Debug)]
enum Guard {
    /// The lock file, held open: closing it lets go.
    Locked(#[allow(dead_code, reason = "held for its lock, never read")] File),
    Leased(Lease),
    /// Nothing: the disk takes neither locks nor a lease.
    None,
}

/// Syncs a folder's list of names in place of the disk's own sync: a
/// test's, which counts or fails it.
type SyncNames = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// The data folder, held by this Kata alone while this lives, unless
/// [`DataFolder::is_held`] says otherwise.
pub struct DataFolder {
    path: PathBuf,
    guard: Guard,
    sync: Option<SyncNames>,
}

impl fmt::Debug for DataFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataFolder")
            .field("path", &self.path)
            .field("guard", &self.guard)
            .finish_non_exhaustive()
    }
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
    /// Hold `path`, making it if need be.
    ///
    /// # Errors
    /// `Elsewhere` while another Kata holds it; `Disk` when the folder or
    /// its lock file can't be made.
    pub fn hold(path: &Path) -> Result<Self, NotHeld> {
        Self::hold_with(path, File::try_lock, BEAT)
    }

    /// As [`DataFolder::hold`], locking with `lock`, and renewing a lease
    /// every `beat`: for tests, a disk that takes no locks, and a quick one.
    ///
    /// # Errors
    /// As [`DataFolder::hold`].
    pub fn hold_with(
        path: &Path,
        mut lock: impl FnMut(&File) -> Result<(), TryLockError>,
        beat: Duration,
    ) -> Result<Self, NotHeld> {
        fs::create_dir_all(path).map_err(NotHeld::Disk)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join(LOCK_FILE))
            .map_err(NotHeld::Disk)?;
        let held = |guard| Ok(Self { path: path.to_path_buf(), guard, sync: None });
        let mut tries = 1;
        let why = loop {
            match lock(&file) {
                Ok(()) => return held(Guard::Locked(file)),
                Err(TryLockError::WouldBlock) => return Err(NotHeld::Elsewhere),
                Err(TryLockError::Error(e)) if tries == LOCK_TRIES => break e,
                Err(TryLockError::Error(_)) => {
                    thread::sleep(LOCK_PAUSE);
                    tries += 1;
                }
            }
        };
        eprintln!("kata: the data folder's disk takes no locks ({why}); holding it by a lease");
        match Lease::take(&path.join(LEASE_FILE), beat) {
            Ok(lease) => held(Guard::Leased(lease)),
            Err(NotLeased::Elsewhere) => Err(NotHeld::Elsewhere),
            Err(NotLeased::Disk(e)) => {
                eprintln!("kata: the data folder can't be held here ({e}); it opens unguarded");
                held(Guard::None)
            }
        }
    }

    /// Whether this Kata holds the folder alone: by its lock, or by a lease
    /// not taken over since. Only then is the file of kept writes read or
    /// written.
    #[must_use]
    pub fn is_held(&self) -> bool {
        match &self.guard {
            Guard::Locked(_) => true,
            Guard::Leased(lease) => lease.held(),
            Guard::None => false,
        }
    }

    /// As held, syncing its list of names with `sync` in place of the
    /// disk's: for tests, a sync that is counted, or that fails.
    #[must_use]
    pub fn syncing_with(self, sync: impl Fn(&Path) -> io::Result<()> + Send + Sync + 'static) -> Self {
        Self { sync: Some(Arc::new(sync)), ..self }
    }

    /// Where the folder is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Make the folder's list of names lasting, after a change to it: a
    /// rename or a removal.
    ///
    /// # Errors
    /// The disk's, when the folder can't be synced.
    pub fn sync_names(&self) -> io::Result<()> {
        match &self.sync {
            Some(sync) => sync(&self.path),
            None => sync_folder(&self.path),
        }
    }
}

/// Make `folder`'s list of names lasting: a rename is a change to it.
#[cfg(unix)]
fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Windows can't open a folder as a file; its renames are journalled.
#[cfg(not(unix))]
fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_be_opened_fails_its_sync() {
        let dir = tempfile::tempdir().unwrap();
        sync_folder(dir.path()).unwrap();
        assert!(sync_folder(&dir.path().join("missing")).is_err());
    }
}
