// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's data folder, held by one Kata at a time. A second Kata opened
//! beside the first (`open -n`, or the binary run twice) can't hold it, so
//! it never writes the writes kept from quitting, nor keeps its own in the
//! same file; it shows that another copy has the library open instead.
//!
//! Held by an exclusive lock on a small file in the folder, released by
//! the system when the Kata holding it ends, however it ends. The file is
//! never removed: removing a lock file lets two holders in.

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
    /// The folder or its lock file couldn't be made, or the disk can't lock.
    Disk(io::Error),
}

impl DataFolder {
    /// Hold `path`, making it if need be.
    ///
    /// # Errors
    /// `Elsewhere` while another Kata holds it; `Disk` otherwise.
    pub fn hold(path: &Path) -> Result<Self, NotHeld> {
        fs::create_dir_all(path).map_err(NotHeld::Disk)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.join(LOCK_FILE))
            .map_err(NotHeld::Disk)?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { path: path.to_path_buf(), _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(NotHeld::Elsewhere),
            Err(TryLockError::Error(e)) => Err(NotHeld::Disk(e)),
        }
    }

    /// Where the folder is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}
