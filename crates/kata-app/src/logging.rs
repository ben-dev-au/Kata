// SPDX-License-Identifier: AGPL-3.0-or-later
//! Render timing and the render log (decision 12). At launch the library
//! gets a steady clock, so a field still being judged near its time limit
//! shows as text, and a log that takes one line per slow or fallen-back
//! field: when, the card's id, which field, how long, and what fell back.
//! Never card text: a report carries none.
//!
//! The log is held to a size, since a planted folder can make every card
//! fall back. Past its cap it writes one closing line and stops; a log at
//! its cap at launch is set aside (`render.log.1`, replacing the last one),
//! so two at most are kept.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kata_core::store::{FieldReport, Library, RenderLog, RenderedField};
use kata_render::{Fallback, RenderClock};

/// The log's file name in the app's log folder.
pub const LOG_FILE: &str = "render.log";

/// About how large the log may grow before it stops: some thousands of
/// lines, enough to find any cause.
pub const LOG_CAP: u64 = 1024 * 1024;

/// Give `library` a steady clock, and a render log in `folder`. Without a
/// log folder, or one that can't be made, the clock is still given, and
/// nothing is logged.
pub fn attach(library: &mut Library, folder: Option<&Path>) {
    library.time_renders(Box::new(SteadyClock::default()));
    if let Some(folder) = folder.filter(|folder| fs::create_dir_all(folder).is_ok()) {
        library.log_renders(Box::new(RenderFileLog::open(&folder.join(LOG_FILE), LOG_CAP)));
    }
}

/// Time since the app started, from the system's monotonic clock.
pub(crate) struct SteadyClock(Instant);

impl Default for SteadyClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl RenderClock for SteadyClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

/// The render log file. Writing never fails a render: a line that can't be
/// written is dropped.
pub struct RenderFileLog {
    state: Mutex<Option<Open>>,
}

struct Open {
    file: File,
    /// Bytes in the file, written or found.
    len: u64,
    cap: u64,
}

impl RenderFileLog {
    /// Open the log at `path` to add to, holding it to about `cap` bytes.
    /// One at or over `cap` is set aside first. A log that can't be opened
    /// logs nothing.
    #[must_use]
    pub fn open(path: &Path, cap: u64) -> Self {
        Self { state: Mutex::new(open(path, cap).ok()) }
    }
}

fn open(path: &Path, cap: u64) -> io::Result<Open> {
    let file = open_capped(path, cap)?;
    let len = file.metadata()?.len();
    Ok(Open { file, len, cap })
}

/// Open the log at `path` to add to. One at or over `cap` bytes is set
/// aside first, as `<path>.1`, replacing the last one, so two at most are
/// kept.
///
/// # Errors
/// I/O errors setting it aside or opening it.
pub(crate) fn open_capped(path: &Path, cap: u64) -> io::Result<File> {
    if fs::metadata(path).is_ok_and(|m| m.len() >= cap) {
        let mut aside = path.as_os_str().to_owned();
        aside.push(".1");
        fs::rename(path, aside)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

impl RenderLog for RenderFileLog {
    fn field(&self, report: &FieldReport) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(open) = state.as_mut() else { return };
        let full = open.len >= open.cap;
        let line = if full {
            format!("at={} stopped: the log is full; later fields are not logged\n", now_ms())
        } else {
            line(report)
        };
        if open.file.write_all(line.as_bytes()).is_err() || full {
            // Stop at the closing line, or at the first write the disk refuses.
            *state = None;
            return;
        }
        open.len += line.len() as u64;
    }
}

/// One line for `report`, with no card text.
fn line(report: &FieldReport) -> String {
    let took = report.took.map_or_else(|| "unknown".to_owned(), |t| t.as_millis().to_string());
    format!(
        "at={} card={} field={} took_ms={took} fallback={} timed_out={}\n",
        now_ms(),
        report.card,
        field_name(report.field),
        fallback_name(report.fallback),
        report.timed_out,
    )
}

fn field_name(field: RenderedField) -> String {
    match field {
        RenderedField::Front => "front".to_owned(),
        RenderedField::Back => "back".to_owned(),
        RenderedField::Extra => "extra".to_owned(),
        RenderedField::Choice(n) => format!("choice_{n}"),
    }
}

const fn fallback_name(fallback: Fallback) -> &'static str {
    match fallback {
        Fallback::None => "none",
        Fallback::RawHtmlAsText => "raw_html_as_text",
        Fallback::PlainText => "plain_text",
    }
}

/// Milliseconds since 1970, or 0 if the clock is before it.
pub(crate) fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())
}
