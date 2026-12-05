// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one library the app holds: opened once, on a background thread, so
//! the window shows at once; commands wait for it. If it can't be opened,
//! why is kept for the error screen, and the file is left as it was.

use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use kata_core::CoreError;
use kata_core::clock::SystemClock;
use kata_core::store::Library;
use rusqlite::ErrorCode;
use serde::Serialize;

use crate::commands::CommandError;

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

/// The library, once opened, shared by every command.
pub struct Shared {
    opening: Mutex<Opening>,
    opened: Condvar,
}

impl Default for Shared {
    fn default() -> Self {
        Self { opening: Mutex::new(Opening::Pending), opened: Condvar::new() }
    }
}

impl Shared {
    /// Keep what opening gave, and wake every command waiting for it.
    pub fn opened(&self, result: Result<Library, OpenFailed>) {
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

    /// A command that panicked mid-way leaves the library as SQLite does:
    /// each change is one transaction, so going on is safe.
    fn lock(&self) -> MutexGuard<'_, Opening> {
        self.opening.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
