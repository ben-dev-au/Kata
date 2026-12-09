// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's data folder, held by one Kata at a time. A second Kata opened
//! beside the first (`open -n`, or the binary run twice) can't hold it, so
//! it never writes the writes kept from quitting, nor keeps its own in the
//! same file; it shows that another copy has the library open instead.
//!
//! Held by an exclusive lock on a small file in the folder, released by
//! the system when the Kata holding it ends, however it ends. The file is
//! never removed: removing a lock file lets two holders in. On a disk that
//! takes no locks at all (some network homes) the library still opens, but
//! nothing is kept there or replayed from there.

use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The lock file's name in the data folder.
pub const LOCK_FILE: &str = "kata.lock";

/// Syncs a folder's list of names in place of the disk's own sync: a
/// test's, which counts or fails it.
type SyncNames = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// The data folder, held by this Kata alone while this lives.
pub struct DataFolder {
    path: PathBuf,
    _lock: File,
    sync: Option<SyncNames>,
}

impl fmt::Debug for DataFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataFolder").field("path", &self.path).finish_non_exhaustive()
    }
}

/// Why the folder couldn't be held.
#[derive(Debug)]
pub enum NotHeld {
    /// Another Kata holds it.
    Elsewhere,
    /// The folder's disk takes no locks (some network homes): the library
    /// may still be opened, but nothing is kept in or replayed from it.
    CantLock(io::Error),
    /// The folder or its lock file couldn't be made.
    Disk(io::Error),
}

impl DataFolder {
    /// Hold `path`, making it if need be.
    ///
    /// # Errors
    /// `Elsewhere` while another Kata holds it; `CantLock` where the disk
    /// takes no locks; `Disk` otherwise.
    pub fn hold(path: &Path) -> Result<Self, NotHeld> {
        Self::hold_with(path, File::try_lock)
    }

    /// As [`DataFolder::hold`], locking with `lock`: for tests, a disk that
    /// takes no locks.
    ///
    /// # Errors
    /// As [`DataFolder::hold`].
    pub fn hold_with(
        path: &Path,
        lock: impl FnOnce(&File) -> Result<(), TryLockError>,
    ) -> Result<Self, NotHeld> {
        fs::create_dir_all(path).map_err(NotHeld::Disk)?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join(LOCK_FILE))
            .map_err(NotHeld::Disk)?;
        match lock(&file) {
            Ok(()) => Ok(Self { path: path.to_path_buf(), _lock: file, sync: None }),
            Err(TryLockError::WouldBlock) => Err(NotHeld::Elsewhere),
            Err(TryLockError::Error(e)) => Err(NotHeld::CantLock(e)),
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
