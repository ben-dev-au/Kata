// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether Kata is open: while it runs it holds a lock on a file in its
//! folder, which the system lets go however Kata ends, a crash included.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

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
/// however the process ends). `None` on a disk that takes no locks: there
/// nothing says Kata is open either, and the command goes on as it did
/// before turns were taken.
///
/// # Errors
/// When the file can't be made.
pub fn direct_turn(folder: &Path) -> io::Result<Option<File>> {
    direct_turn_with(folder, File::lock_shared)
}

/// As [`direct_turn`], taking the turn with `lock`: for tests, a disk that
/// takes no locks.
///
/// # Errors
/// As [`direct_turn`].
pub fn direct_turn_with(
    folder: &Path,
    lock: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<Option<File>> {
    let file = direct_file(folder)?;
    Ok(lock(&file).is_ok().then_some(file))
}

/// How waiting for the commands at work went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// None was at work.
    Not,
    /// Every one finished.
    Finished,
    /// One was still at work when the wait ran out: stopped, say, or
    /// writing to a reader that never reads.
    StillAtWork,
}

/// How often a wait looks again.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// Waits, for at most `most`, until no command works on the library in
/// `folder` directly. New turns are taken only after a command checks
/// that Kata is closed, so once this returns with Kata holding its lock,
/// none begins.
///
/// # Errors
/// When the file can't be made, or the disk takes no locks.
pub fn wait_for_direct(folder: &Path, most: Duration) -> io::Result<Waited> {
    wait_for_direct_noting(folder, most, || ())
}

/// As [`wait_for_direct`], calling `waiting` once if a command is found at
/// work, before waiting for it.
///
/// # Errors
/// As [`wait_for_direct`].
pub fn wait_for_direct_noting(folder: &Path, most: Duration, waiting: impl FnOnce()) -> io::Result<Waited> {
    let file = direct_file(folder)?;
    let started = Instant::now();
    let mut waiting = Some(waiting);
    let mut waited = false;
    loop {
        match file.try_lock() {
            Ok(()) => {
                file.unlock()?;
                return Ok(if waited { Waited::Finished } else { Waited::Not });
            }
            Err(TryLockError::WouldBlock) if started.elapsed() >= most => return Ok(Waited::StillAtWork),
            Err(TryLockError::WouldBlock) => {
                waited = true;
                if let Some(waiting) = waiting.take() {
                    waiting();
                }
                std::thread::sleep(LOOK_EVERY);
            }
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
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
        let long = Duration::from_secs(60);
        assert_eq!(wait_for_direct(dir.path(), long).unwrap(), Waited::Not, "no turn held: no wait");
        let first = direct_turn(dir.path()).unwrap().unwrap();
        let second = direct_turn(dir.path()).unwrap().unwrap();
        let (told, waited) = mpsc::channel();
        let (noted, noticed) = mpsc::channel();
        let folder = dir.path().to_owned();
        let kata = std::thread::spawn(move || {
            let waiting = move || noted.send(()).unwrap();
            told.send(wait_for_direct_noting(&folder, long, waiting).unwrap()).unwrap();
        });
        noticed.recv_timeout(long).expect("Kata found the turns held");
        drop(first);
        assert!(waited.recv_timeout(Duration::from_millis(300)).is_err(), "and waits for the last");
        drop(second);
        assert_eq!(waited.recv_timeout(Duration::from_secs(5)), Ok(Waited::Finished));
        kata.join().unwrap();
    }

    #[test]
    fn on_a_disk_that_takes_no_locks_a_command_goes_on_without_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let refused = |_: &File| Err(io::Error::from(io::ErrorKind::Unsupported));
        assert!(direct_turn_with(dir.path(), refused).unwrap().is_none());
        assert!(direct_turn(dir.path()).unwrap().is_some(), "a disk that takes them gives one");
    }

    #[test]
    fn a_turn_held_too_long_is_waited_for_only_so_long() {
        let dir = tempfile::tempdir().unwrap();
        let _stuck = direct_turn(dir.path()).unwrap().unwrap();
        let started = std::time::Instant::now();
        assert_eq!(wait_for_direct(dir.path(), Duration::from_millis(200)).unwrap(), Waited::StillAtWork);
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
