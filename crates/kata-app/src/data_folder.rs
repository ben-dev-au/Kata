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

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// The lock file's name in the data folder.
pub const LOCK_FILE: &str = "kata.lock";

/// The data folder, held by this Kata alone while this lives.
#[derive(Debug)]
pub struct DataFolder {
    path: PathBuf,
    _lock: File,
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
            Ok(()) => Ok(Self { path: path.to_path_buf(), _lock: file }),
            Err(TryLockError::WouldBlock) => Err(NotHeld::Elsewhere),
            Err(TryLockError::Error(e)) => Err(NotHeld::CantLock(e)),
        }
    }

    /// Where the folder is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}
