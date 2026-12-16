// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether Kata is open: while it runs it holds a lock on a file in its
//! folder, which the system lets go however Kata ends, a crash included.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

/// The lock file's name in Kata's folder.
pub const LOCK_FILE: &str = "kata.lock";

/// The file imports from the library opened directly take turns on, one
/// process at a time.
pub const IMPORT_LOCK_FILE: &str = "import.lock";

/// The file the `kata` command and the MCP server hold a shared turn on
/// while they work on the library directly, Kata being closed. Kata waits
/// for every such turn to end before it opens the library, so nothing
/// begun with Kata closed carries on once Kata is open (with Connections
/// off, say, or beside an import of its own).
pub const DIRECT_LOCK_FILE: &str = "direct.lock";

/// A turn to work on the library in `folder` directly: shared with other
/// commands, waited on by Kata. Held until dropped (the system lets go
/// however the process ends).
///
/// # Errors
/// When the file can't be made, or the disk takes no locks.
pub fn direct_turn(folder: &Path) -> io::Result<File> {
    let file = direct_file(folder)?;
    file.lock_shared()?;
    Ok(file)
}

/// Waits until no command works on the library in `folder` directly;
/// whether it had to. New turns are taken only after a command checks
/// that Kata is closed, so once this returns with Kata holding its lock,
/// none begins.
///
/// # Errors
/// When the file can't be made, or the disk takes no locks.
pub fn wait_for_direct(folder: &Path) -> io::Result<bool> {
    let file = direct_file(folder)?;
    let waited = match file.try_lock() {
        Ok(()) => false,
        Err(TryLockError::WouldBlock) => {
            file.lock()?;
            true
        }
        Err(TryLockError::Error(e)) => return Err(e),
    };
    file.unlock()?;
    Ok(waited)
}

fn direct_file(folder: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).truncate(false).write(true).open(folder.join(DIRECT_LOCK_FILE))
}

/// Whether a Kata holds the folder now. Asking takes a shared lock for a
/// moment and lets go at once: Kata's own is exclusive, so two commands
/// asking together never take each other for Kata.
#[must_use]
pub fn kata_is_open(folder: &Path) -> bool {
    let Ok(file) = File::open(folder.join(LOCK_FILE)) else { return false };
    match file.try_lock_shared() {
        Ok(()) => {
            drop(file.unlock());
            false
        }
        Err(TryLockError::WouldBlock) => true,
        // A disk that takes no locks: nothing says Kata is open.
        Err(TryLockError::Error(_)) => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn kata_waits_for_every_direct_turn_and_turns_share() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!wait_for_direct(dir.path()).unwrap(), "no turn held: no wait");
        let first = direct_turn(dir.path()).unwrap();
        let second = direct_turn(dir.path()).unwrap();
        let (told, waited) = mpsc::channel();
        let folder = dir.path().to_owned();
        let kata = std::thread::spawn(move || told.send(wait_for_direct(&folder).unwrap()).unwrap());
        assert!(waited.recv_timeout(Duration::from_millis(300)).is_err(), "waits while turns are held");
        drop(first);
        assert!(waited.recv_timeout(Duration::from_millis(300)).is_err(), "and for the last");
        drop(second);
        assert_eq!(waited.recv_timeout(Duration::from_secs(5)), Ok(true));
        kata.join().unwrap();
    }
}
