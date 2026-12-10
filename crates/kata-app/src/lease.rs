// SPDX-License-Identifier: AGPL-3.0-or-later
//! A lease on the data folder, for a disk that takes no locks (some network
//! homes): a small file made only if none stands, holding the holder's own
//! id and a count it raises every beat while it runs. It is removed when
//! the holder lets go.
//!
//! A holder that stopped without letting go (a crash, a power cut) leaves
//! the file. Another Kata finding one watches it for several beats: if the
//! count never moves, the holder is gone, and the file is taken over. No
//! clock is compared, so two machines sharing a home can't disagree about
//! the time; only whether the file changed is read.
//!
//! A holder that finds the file no longer names it (taken over while it was
//! asleep, say) has lost the lease, and says so from then on.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// How many beats a lease must stand still to be taken as left behind.
pub const STILL_BEATS: u32 = 5;

/// Why a lease couldn't be had.
#[derive(Debug)]
pub enum NotLeased {
    /// Another Kata's lease still beats.
    Elsewhere,
    /// No lease file can be made or read here.
    Disk(io::Error),
}

/// A lease held: beats until dropped, then lets go.
#[derive(Debug)]
pub struct Lease {
    path: PathBuf,
    mine: String,
    lost: Arc<AtomicBool>,
    stop: Option<Sender<()>>,
    beating: Option<JoinHandle<()>>,
}

impl Lease {
    /// Take the lease at `path`, beating every `beat`: at once if none
    /// stands, or once one found stands still for [`STILL_BEATS`] beats.
    ///
    /// # Errors
    /// `Elsewhere` while another holder beats; `Disk` when the file can't
    /// be made or read.
    pub fn take(path: &Path, beat: Duration) -> Result<Self, NotLeased> {
        match Self::make(path, beat) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made.map_err(NotLeased::Disk),
        }
        let before = fs::read(path);
        thread::sleep(beat * STILL_BEATS);
        match (before, fs::read(path)) {
            // Its holder let go meanwhile.
            (_, Err(e)) if e.kind() == io::ErrorKind::NotFound => {}
            // Stood still: its holder is gone.
            (Ok(before), Ok(after)) if before == after => match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(NotLeased::Disk(e)),
                _ => {}
            },
            (_, Ok(_)) => return Err(NotLeased::Elsewhere),
            (_, Err(e)) => return Err(NotLeased::Disk(e)),
        }
        // Another Kata taking it over at the same moment makes it first.
        Self::make(path, beat).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => NotLeased::Elsewhere,
            _ => NotLeased::Disk(e),
        })
    }

    fn make(path: &Path, beat: Duration) -> io::Result<Self> {
        let mut file = File::options().write(true).create_new(true).open(path)?;
        let mine = uuid::Uuid::new_v4().to_string();
        file.write_all(format!("{mine} 0\n").as_bytes())?;
        file.sync_all()?;
        let lost = Arc::new(AtomicBool::new(false));
        let (stop, stopped) = mpsc::channel::<()>();
        let beating = {
            let (path, mine, lost) = (path.to_path_buf(), mine.clone(), Arc::clone(&lost));
            thread::Builder::new().name("kata-lease".into()).spawn(move || {
                let mut count: u64 = 0;
                while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(beat) {
                    count += 1;
                    if !beat_once(&path, &mine, count) {
                        eprintln!("kata: the data folder's lease was taken over; nothing more is kept there");
                        lost.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            })?
        };
        Ok(Self { path: path.to_path_buf(), mine, lost, stop: Some(stop), beating: Some(beating) })
    }

    /// Whether the lease is still this holder's.
    #[must_use]
    pub fn held(&self) -> bool {
        !self.lost.load(Ordering::SeqCst)
    }
}

/// Raise the count in the lease file at `path`, if it still names `mine`:
/// `false` once it doesn't. A count that can't be written is tried again
/// next beat; meanwhile the lease may look left behind and be taken over,
/// which the next beat finds.
fn beat_once(path: &Path, mine: &str, count: u64) -> bool {
    if !names(path, mine) {
        return false;
    }
    if let Err(e) = fs::write(path, format!("{mine} {count}\n")) {
        eprintln!("kata: the data folder's lease couldn't be renewed: {e}");
    }
    true
}

/// Whether the lease file at `path` names `mine` as its holder.
fn names(path: &Path, mine: &str) -> bool {
    fs::read_to_string(path).is_ok_and(|text| text.split_whitespace().next() == Some(mine))
}

impl Drop for Lease {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(beating) = self.beating.take() {
            let _ = beating.join();
        }
        if names(&self.path, &self.mine) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEAT: Duration = Duration::from_millis(40);

    #[test]
    fn a_lease_beats_while_held_and_goes_when_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lease");
        let lease = Lease::take(&path, BEAT).unwrap();
        let first = fs::read(&path).unwrap();
        thread::sleep(BEAT * 3);
        assert_ne!(fs::read(&path).unwrap(), first, "it beats");
        assert!(matches!(Lease::take(&path, BEAT), Err(NotLeased::Elsewhere)));
        drop(lease);
        assert!(!path.exists());
        drop(Lease::take(&path, BEAT).unwrap());
    }

    #[test]
    fn a_lease_left_standing_still_is_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lease");
        fs::write(&path, "a-kata-that-stopped 7\n").unwrap();
        let lease = Lease::take(&path, BEAT).unwrap();
        assert!(lease.held());
        assert!(names(&path, &lease.mine));
    }

    #[test]
    fn a_lease_taken_over_is_lost_and_left_to_its_new_holder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lease");
        let lease = Lease::take(&path, BEAT).unwrap();
        fs::write(&path, "another-kata 0\n").unwrap();
        thread::sleep(BEAT * 3);
        assert!(!lease.held());
        drop(lease);
        assert_eq!(fs::read_to_string(&path).unwrap(), "another-kata 0\n");
    }
}
