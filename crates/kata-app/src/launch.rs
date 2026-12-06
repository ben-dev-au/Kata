// SPDX-License-Identifier: AGPL-3.0-or-later
//! Launch timing. Three marks, each timed from the app's start: the library
//! opened (or failed to), the first library command answered, and the first
//! screen painted, which the webview reports once. When all three are in, one
//! line goes to the launch log, in that order whatever order they came in:
//!
//! `at=<ms since 1970> library_open_ms=<n> first_answer_ms=<n> first_paint_ms=<n>`
//!
//! `scripts/launch-time.sh` reads these lines. Timing never fails a launch:
//! a log that can't be written is skipped.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use kata_render::RenderClock;

use crate::logging::{now_ms, open_capped};

/// The launch log's file name in the app's log folder.
pub const LAUNCH_LOG: &str = "launch.log";

/// How large the launch log may grow before it is set aside at the next
/// launch: about a thousand launches.
pub const LAUNCH_LOG_CAP: u64 = 64 * 1024;

/// A point in the launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The library opened, or failed to.
    LibraryOpen,
    /// The first library command answered, with data or an error.
    FirstAnswer,
    /// The first screen painted, as the webview reports it.
    FirstPaint,
}

/// The order marks are logged in, with each one's name in the line.
const MARKS: [(Mark, &str); 3] = [
    (Mark::LibraryOpen, "library_open_ms"),
    (Mark::FirstAnswer, "first_answer_ms"),
    (Mark::FirstPaint, "first_paint_ms"),
];

/// One launch's marks, logged once all are in.
pub struct Launch {
    clock: Box<dyn RenderClock>,
    log: std::path::PathBuf,
    /// Each mark's time, by its place in `MARKS`; `None` once logged.
    marks: Mutex<Option<[Option<Duration>; 3]>>,
}

impl Launch {
    /// Time a launch on `clock`, which starts at the app's start, logging to
    /// the launch log in `folder`.
    #[must_use]
    pub fn new(clock: Box<dyn RenderClock>, folder: &Path) -> Self {
        Self { clock, log: folder.join(LAUNCH_LOG), marks: Mutex::new(Some([None; 3])) }
    }

    /// Note `mark` now, if it is the first of its kind; with the last of the
    /// three, write the launch's line.
    pub fn mark(&self, mark: Mark) {
        let now = self.clock.now();
        let mut state = self.marks.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(marks) = state.as_mut() else { return };
        let Some(slot) = MARKS.iter().position(|(m, _)| *m == mark) else { return };
        marks[slot].get_or_insert(now);
        let Some(times) = marks.iter().copied().collect::<Option<Vec<Duration>>>() else { return };
        *state = None;
        drop(state);
        self.write(&times);
    }

    fn write(&self, times: &[Duration]) {
        let mut line = format!("at={}", now_ms());
        for ((_, name), time) in MARKS.iter().zip(times) {
            let _ = write!(line, " {name}={}", time.as_millis());
        }
        line.push('\n');
        if let Ok(mut file) = open_capped(&self.log, LAUNCH_LOG_CAP) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}
