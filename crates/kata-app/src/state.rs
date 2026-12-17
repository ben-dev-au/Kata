// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one library the app holds: opened once, on a background thread, so
//! the window shows at once; commands wait for it. If it can't be opened,
//! why is kept for the error screen, and the file is left as it was.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kata_core::CoreError;
use kata_core::clock::{SystemClock, WallClock};
use kata_core::store::Library;
use rusqlite::ErrorCode;
use serde::Serialize;

use crate::commands::CommandError;
use crate::logging;
use crate::quitting::Quitting;
use crate::writes::Writes;

/// The library's file name in the app's data folder.
pub use kata_api::LIBRARY_FILE;

/// Why the library couldn't be opened, in the words the screen explains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenFailure {
    /// Written by a newer Kata.
    Newer,
    /// Held by another program (another copy of Kata) past the wait.
    Locked,
    /// Not a library, or damaged.
    Damaged,
    /// The disk refused: full, gone, or no permission.
    Disk,
    /// Anything else: a fault while opening, or a library that opened but
    /// can't be read.
    Unknown,
}

/// The library couldn't be opened: why, and the folder it is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFailed {
    pub reason: OpenFailure,
    pub folder: String,
}

/// Open the library at `path`. Nothing is deleted or rewritten when it
/// can't be: the core refuses a newer file before writing.
///
/// # Errors
/// Why, and the folder, for the error screen.
pub fn open_library(path: &Path) -> Result<Library, OpenFailed> {
    Library::open(path, Box::new(SystemClock)).map_err(|e| OpenFailed {
        reason: classify(&e),
        folder: path.parent().map_or_else(String::new, |p| p.display().to_string()),
    })
}

/// Open the library in the app's data `folder`, making the folder if need
/// be, and give it a steady clock always and a render log in `logs` when
/// there is one: the clock bounds each render, log or not.
///
/// # Errors
/// `Disk` without a data folder, or one that can't be made; otherwise as
/// `open_library`.
pub fn open_in(folder: Option<&Path>, logs: Option<&Path>) -> Result<Library, OpenFailed> {
    let Some(folder) = folder else {
        return Err(OpenFailed { reason: OpenFailure::Disk, folder: String::new() });
    };
    fs::create_dir_all(folder)
        .map_err(|_| OpenFailed { reason: OpenFailure::Disk, folder: folder.display().to_string() })?;
    let mut lib = open_library(&folder.join(LIBRARY_FILE))?;
    logging::attach(&mut lib, logs);
    Ok(lib)
}

fn classify(e: &CoreError) -> OpenFailure {
    match e {
        CoreError::NewerSchema { .. } => OpenFailure::Newer,
        CoreError::Sqlite(rusqlite::Error::SqliteFailure(failure, _)) => match failure.code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => OpenFailure::Locked,
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => OpenFailure::Damaged,
            _ => OpenFailure::Disk,
        },
        _ => OpenFailure::Disk,
    }
}

enum Opening {
    Pending,
    /// Boxed: a library is large, and the other states are small.
    Open(Box<Library>),
    Failed(OpenFailed),
}

/// The library, once opened, shared by every command, and the queue of
/// writes waiting for it.
pub struct Shared {
    opening: Mutex<Opening>,
    opened: Condvar,
    /// How many are waiting to take the library now, told when one has.
    asking: Mutex<usize>,
    asked: Condvar,
    pub(crate) writes: Writes,
    pub(crate) quitting: Quitting,
    /// A library is being opened in the open one's place, or restored.
    changing_libraries: AtomicBool,
    /// Which library is open: odd while one opens in another's place,
    /// moving on as each switch begins and again as it ends.
    era: AtomicU64,
    /// When a queued answer was given.
    pub(crate) clock: Box<dyn WallClock + Sync>,
}

impl Default for Shared {
    fn default() -> Self {
        Self::with_clock(Box::new(SystemClock))
    }
}

/// A switch under way: see [`Shared::switching_era`].
pub(crate) struct Era<'a> {
    shared: &'a Shared,
    /// The library opened is in place: a new era. Else the switch changed
    /// nothing, and the era goes back to what it was, so commands asked for
    /// before it still reach the library open.
    pub(crate) placed: bool,
}

impl Drop for Era<'_> {
    fn drop(&mut self) {
        if self.placed {
            self.shared.era.fetch_add(1, Ordering::SeqCst);
        } else {
            self.shared.era.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// A change to the libraries under way: see [`Shared::changing_libraries`].
pub struct LibrariesChanging(Arc<Shared>);

impl Drop for LibrariesChanging {
    fn drop(&mut self) {
        self.0.changing_libraries.store(false, Ordering::SeqCst);
    }
}

impl Shared {
    /// Queued answers are timed by `clock`.
    #[must_use]
    pub fn with_clock(clock: Box<dyn WallClock + Sync>) -> Self {
        Self {
            opening: Mutex::new(Opening::Pending),
            opened: Condvar::new(),
            asking: Mutex::new(0),
            asked: Condvar::new(),
            writes: Writes::default(),
            quitting: Quitting::begun_at(clock.now_ms()),
            changing_libraries: AtomicBool::new(false),
            era: AtomicU64::new(0),
            clock,
        }
    }

    /// The one change to the libraries under way (opening one in the open
    /// one's place, or restoring one) until the returned guard is dropped:
    /// a second, which would read or replace the library mid-change, is
    /// refused rather than waiting.
    ///
    /// # Errors
    /// `Failed` while another is under way.
    pub fn changing_libraries(self: &Arc<Self>) -> Result<LibrariesChanging, CommandError> {
        if self.changing_libraries.swap(true, Ordering::SeqCst) {
            return Err(CommandError::Failed {
                message: "Kata is opening or restoring a library; try again once it has".into(),
            });
        }
        Ok(LibrariesChanging(Arc::clone(self)))
    }

    /// The one way to settle the library: whoever opens it holds this, and
    /// a fault that drops it unfinished still settles it as failed, so no
    /// command waits for ever.
    #[must_use]
    pub fn opener(self: &Arc<Self>) -> Opener {
        Opener(Some(Arc::clone(self)))
    }

    /// Keep what opening gave, and wake every command waiting for it.
    fn opened(&self, result: Result<Library, OpenFailed>) {
        *self.lock() = match result {
            Ok(lib) => Opening::Open(Box::new(lib)),
            Err(failed) => Opening::Failed(failed),
        };
        self.opened.notify_all();
    }

    /// Run `f` on the library, waiting for it to open.
    ///
    /// # Errors
    /// `OpenFailed` if it couldn't be opened; otherwise `f`'s own.
    pub fn with<T>(
        &self,
        f: impl FnOnce(&mut Library) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let mut opening = self.lock();
        while matches!(*opening, Opening::Pending) {
            opening = self.opened.wait(opening).unwrap_or_else(PoisonError::into_inner);
        }
        match &mut *opening {
            Opening::Open(lib) => f(lib),
            Opening::Failed(failed) => Err(CommandError::OpenFailed(failed.clone())),
            Opening::Pending => unreachable!("waited above"),
        }
    }

    /// Which library is open, as a number a command notes when it begins:
    /// see [`Shared::same_era`].
    #[must_use]
    pub fn era(&self) -> u64 {
        self.era.load(Ordering::SeqCst)
    }

    /// For a command begun in `era`, run inside [`Shared::with`]: refused
    /// if a switch began since, or was under way when it began, so it never
    /// reaches a library other than the one open when it was asked for.
    ///
    /// # Errors
    /// `Failed` when the library open has changed or is changing.
    pub fn same_era(&self, era: u64) -> Result<(), CommandError> {
        if era % 2 == 1 || self.era() != era {
            return Err(CommandError::Failed {
                message: "Kata opened another library meanwhile; the page goes to it".into(),
            });
        }
        Ok(())
    }

    /// A switch begins: odd until the returned guard is dropped, then a
    /// new era if it put the library opened in place, else the one before.
    pub(crate) fn switching_era(&self) -> Era<'_> {
        self.era.fetch_add(1, Ordering::SeqCst);
        Era { shared: self, placed: false }
    }

    /// Wait for any command at work on the library open now, then put
    /// what `ready` gives in its place, holding the library throughout:
    /// nothing reaches either library meanwhile.
    pub fn replace_once(&self, ready: impl FnOnce() -> Library) {
        let mut opening = self.lock();
        *opening = Opening::Open(Box::new(ready()));
        drop(opening);
        self.opened.notify_all();
    }

    /// A command that panicked mid-way leaves the library as SQLite does:
    /// each change is one transaction, so going on is safe.
    fn lock(&self) -> MutexGuard<'_, Opening> {
        *self.count_asking() += 1;
        let opening = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
        *self.count_asking() -= 1;
        self.asked.notify_all();
        opening
    }

    fn count_asking(&self) -> MutexGuard<'_, usize> {
        self.asking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Between one long run of writes and the next, let whoever is waiting
    /// for the library take it first: a lock let go and at once taken
    /// again is seldom taken by another meanwhile. Briefly: past that, the
    /// writes go on.
    pub(crate) fn make_way(&self) {
        let asking = self.count_asking();
        drop(
            self.asked
                .wait_timeout_while(asking, Duration::from_millis(50), |asking| *asking > 0)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// How many are waiting to take the library now.
    #[cfg(test)]
    fn asking(&self) -> usize {
        *self.count_asking()
    }
}

/// Settles the shared library once: with what opening gave, or, if dropped
/// unfinished (a panic while opening), as an `Unknown` failure.
pub struct Opener(Option<Arc<Shared>>);

impl Opener {
    /// Settle the library with what opening gave.
    pub fn finish(mut self, result: Result<Library, OpenFailed>) {
        if let Some(shared) = self.0.take() {
            shared.opened(result);
        }
    }
}

impl Drop for Opener {
    fn drop(&mut self) {
        if let Some(shared) = self.0.take() {
            shared.opened(Err(OpenFailed { reason: OpenFailure::Unknown, folder: String::new() }));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// The time this thread has spent running.
    fn spent() -> Duration {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Duration::new(t.tv_sec.unsigned_abs(), u32::try_from(t.tv_nsec).unwrap_or(0))
    }

    #[test]
    fn making_way_waits_without_keeping_a_core_busy() {
        let shared = Arc::new(Shared::default());
        // Held for longer than making way waits, by a write between reads.
        let held = shared.opening.lock().unwrap();
        let asker = {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || drop(shared.lock()))
        };
        while shared.asking() == 0 {
            std::thread::yield_now();
        }
        let (began, before) = (Instant::now(), spent());
        shared.make_way();
        let (waited, busy) = (began.elapsed(), spent().saturating_sub(before));
        drop(held);
        asker.join().unwrap();
        assert!(waited >= Duration::from_millis(40), "made way for {waited:?}");
        assert!(busy < waited / 10, "busy {busy:?} of {waited:?}");
    }
}
