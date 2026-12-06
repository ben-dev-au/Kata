// SPDX-License-Identifier: AGPL-3.0-or-later
//! The open export format: a header line, then every event as one JSON
//! line, in writer and sequence order. A library can be rebuilt from it
//! alone, so it serves as the backup format too. See `docs/data-model.md`.

use std::fs::OpenOptions;
use std::io::{BufRead, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Library;
use crate::clock::WallClock;
use crate::error::{CoreError, Result};
use crate::event::Event;
use crate::untrusted;

/// The export format this build reads and writes.
pub const EXPORT_FORMAT: u32 = 1;

/// The most events applied per transaction while importing.
const IMPORT_CHUNK: usize = 10_000;

/// The most bytes of event lines applied per transaction while importing,
/// so few events are held decoded at once: a line of empty tags decodes to
/// about 20 times its size.
const IMPORT_CHUNK_BYTES: usize = 1024 * 1024;

/// The longest line an import reads, so a damaged file can't exhaust memory.
const MAX_LINE: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    kata_export: u32,
    events: u64,
}

impl Library {
    /// Write every event to `out` in the export format, returning how many.
    /// Reads one consistent view, even while another program writes.
    ///
    /// # Errors
    /// Database or write errors.
    pub fn export(&self, out: &mut dyn Write) -> Result<u64> {
        let tx = self.conn.unchecked_transaction()?;
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))?;
        let events = u64::try_from(count).unwrap_or(0);
        serde_json::to_writer(&mut *out, &Header { kata_export: EXPORT_FORMAT, events })?;
        out.write_all(b"\n")?;
        // Each stored body is the event's JSON on one line already.
        let mut stmt = tx.prepare("SELECT body FROM events ORDER BY device, seq")?;
        for body in stmt.query_map([], |r| r.get::<_, String>(0))? {
            out.write_all(body?.as_bytes())?;
            out.write_all(b"\n")?;
        }
        Ok(events)
    }

    /// Make a new library at `path` from an export. Refuses a path that
    /// exists. The library is made under a hidden name beside `path` and
    /// put at `path` only once whole, so an export that is damaged, cut
    /// short or from a newer Kata leaves nothing at `path`, and nor does an
    /// import stopped partway. A stopped import can leave its hidden file
    /// (`.<name>.<id>.importing`), which is safe to delete.
    ///
    /// # Errors
    /// `InvalidInput` for an existing file or an export that can't be used;
    /// database or read errors.
    pub fn import_export(path: &Path, wall: Box<dyn WallClock>, input: &mut dyn BufRead) -> Result<Self> {
        let exists = || CoreError::InvalidInput(format!("{} already exists", path.display()));
        if path.symlink_metadata().is_ok() {
            return Err(exists());
        }
        let name = path
            .file_name()
            .ok_or_else(|| CoreError::InvalidInput(format!("{} names no file", path.display())))?;
        let temp =
            path.with_file_name(format!(".{}.{}.importing", name.to_string_lossy(), uuid::Uuid::new_v4()));
        OpenOptions::new().write(true).create_new(true).open(&temp)?;
        let made = Self::open(&temp, wall).and_then(|mut library| {
            library.read_export(input)?;
            library.close_whole()
        });
        let wall = match made.and_then(|wall| place(&temp, path).map(|()| wall)) {
            Ok(wall) => wall,
            Err(e) => {
                for file in with_sidecars(&temp) {
                    let _ = std::fs::remove_file(file);
                }
                return Err(match e {
                    CoreError::Io(io) if io.kind() == ErrorKind::AlreadyExists => exists(),
                    e => e,
                });
            }
        };
        Self::open(path, wall)
    }

    /// Close the library with every change in its main file, none left in
    /// a file beside it, so the file alone can be moved. Gives back its
    /// clock.
    fn close_whole(self) -> Result<Box<dyn WallClock>> {
        // Leaving write-ahead logging writes the log into the file and
        // removes it. The library turns it on again when next opened.
        self.conn.pragma_update(None, "journal_mode", "DELETE")?;
        self.conn.close().map_err(|(_, e)| e)?;
        Ok(self.wall)
    }

    fn read_export(&mut self, input: &mut dyn BufRead) -> Result<()> {
        let bad = |why: &str| CoreError::InvalidInput(format!("not a usable export: {why}"));
        let head = line(input)?.ok_or_else(|| bad("empty"))?;
        untrusted::check_line(&head).map_err(bad)?;
        let version: serde_json::Value = serde_json::from_str(&head).map_err(|_| bad("no header"))?;
        if version
            .get("kata_export")
            .and_then(serde_json::Value::as_u64)
            .is_some_and(|v| v > u64::from(EXPORT_FORMAT))
        {
            return Err(bad("written by a newer Kata"));
        }
        let header: Header = serde_json::from_str(&head).map_err(|_| bad("unreadable header"))?;
        if header.kata_export != EXPORT_FORMAT {
            return Err(bad("a version no Kata writes"));
        }
        let mut read = 0u64;
        let mut chunk: Vec<Event> = Vec::new();
        let mut bytes = 0;
        // The library is new, so an event already stored was in the export
        // before: a damaged export, whatever its count says.
        let apply = |library: &mut Self, chunk: &[Event]| match library.apply_remote(chunk)? {
            report if report.duplicates > 0 => Err(bad("an event twice")),
            _ => Ok(()),
        };
        while let Some(text) = line(input)? {
            read += 1;
            if read > header.events {
                return Err(bad("more events than the header says"));
            }
            bytes += text.len();
            untrusted::check_line(&text).map_err(bad)?;
            chunk.push(serde_json::from_str(&text).map_err(|_| bad("a line that isn't an event"))?);
            if chunk.len() == IMPORT_CHUNK || bytes >= IMPORT_CHUNK_BYTES {
                apply(self, &chunk)?;
                chunk.clear();
                bytes = 0;
            }
        }
        if read != header.events {
            return Err(bad("fewer events than the header says"));
        }
        apply(self, &chunk)
    }
}

/// Put the whole file `temp` at `path`, never over a file there, and
/// remove `temp`. Linking refuses a name that exists; where a file system
/// can't link, it's renamed after a last look.
fn place(temp: &Path, path: &Path) -> Result<()> {
    match std::fs::hard_link(temp, path) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(e.into()),
        Err(_) if path.symlink_metadata().is_ok() => {
            return Err(std::io::Error::from(ErrorKind::AlreadyExists).into());
        }
        Err(_) => {
            std::fs::rename(temp, path)?;
            return Ok(());
        }
    }
    std::fs::remove_file(temp)?;
    Ok(())
}

/// The next whole line without its newline, `None` at the end. A last line
/// with no newline means the export was cut short.
fn line(input: &mut dyn BufRead) -> Result<Option<String>> {
    let mut text = String::new();
    let n = input.take(MAX_LINE).read_line(&mut text)?;
    if n == 0 {
        return Ok(None);
    }
    match text.strip_suffix('\n') {
        Some(whole) => Ok(Some(whole.to_owned())),
        None => Err(CoreError::InvalidInput("not a usable export: cut short".into())),
    }
}

/// The library file and the files SQLite may keep beside it.
fn with_sidecars(path: &Path) -> [PathBuf; 4] {
    let beside = |suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    [path.to_path_buf(), beside("-wal"), beside("-shm"), beside("-journal")]
}
