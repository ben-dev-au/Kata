// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether Kata is open: while it runs it holds a lock on a file in its
//! folder, which the system lets go however Kata ends, a crash included.

use std::fs::{File, TryLockError};
use std::path::Path;

/// The lock file's name in Kata's folder.
pub const LOCK_FILE: &str = "kata.lock";

/// Whether a Kata holds the folder now. Asking takes the lock for a moment
/// and lets go at once.
#[must_use]
pub fn kata_is_open(folder: &Path) -> bool {
    let Ok(file) = File::open(folder.join(LOCK_FILE)) else { return false };
    match file.try_lock() {
        Ok(()) => {
            drop(file.unlock());
            false
        }
        Err(TryLockError::WouldBlock) => true,
        // A disk that takes no locks: nothing says Kata is open.
        Err(TryLockError::Error(_)) => false,
    }
}
