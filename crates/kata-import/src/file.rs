// SPDX-License-Identifier: AGPL-3.0-or-later
//! A file to import: its kind, told by its name's extension, and its
//! contents read into a source to plan from. The app's Import screen and the
//! local API read files the same way.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use kata_core::store::SourceState;

use crate::apply::LibraryAccess;
use crate::notes::{self, NotesSource};
use crate::text::{self, TextSource};
use crate::{ImportError, Limits, Package, anki, mochi, plan, xlsx};

/// The files Kata reads, by extension.
pub const EXTENSIONS: &[&str] = &["apkg", "colpkg", "mochi", "csv", "tsv", "txt", "xlsx", "md"];

/// The words for a file Kata doesn't read.
pub const NOT_A_FORMAT: &str = "Kata can't read this kind of file. Choose an Anki package (.apkg or .colpkg), a Mochi file (.mochi), CSV, TSV or text, an Excel sheet (.xlsx) or Markdown notes (.md).";

/// The kinds of file Kata reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Anki,
    Mochi,
    Text,
    Excel,
    Notes,
}

impl Format {
    /// The kind of file `name` is, by its extension; `None` for one Kata
    /// doesn't read.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "apkg" | "colpkg" => Some(Self::Anki),
            "mochi" => Some(Self::Mochi),
            "csv" | "tsv" | "txt" => Some(Self::Text),
            "xlsx" => Some(Self::Excel),
            "md" => Some(Self::Notes),
            _ => None,
        }
    }
}

/// A file as read, kept for planning again.
pub enum Source {
    Package(Box<Package>),
    Text(TextSource),
    Notes(NotesSource),
}

/// Reads the file at `path`, of kind `format`, named after `name` (the file
/// the person chose, which a copy at `path` may not be). An Anki package
/// unpacks into `scratch`.
///
/// # Errors
/// The reader's own, in words for the person importing it.
pub fn read(
    path: &Path,
    name: &str,
    format: Format,
    limits: &Limits,
    scratch: &Path,
) -> Result<Source, ImportError> {
    let named = |mut package: Package| {
        package.name = text::stem(name);
        Source::Package(Box::new(package))
    };
    Ok(match format {
        Format::Anki => named(anki::read(path, limits, scratch)?),
        Format::Mochi => named(mochi::read(path, limits)?),
        Format::Excel => {
            let mut source = xlsx::read(path, limits)?;
            source.name = text::stem(name);
            Source::Text(source)
        }
        Format::Text => Source::Text(text::read(&read_capped(path, limits.text_bytes)?, name)),
        Format::Notes => {
            let markdown = String::from_utf8(read_capped(path, limits.text_bytes)?).map_err(|_| {
                ImportError::Unsupported("This file isn't text Kata can read (it isn't UTF-8).".into())
            })?;
            Source::Notes(notes::read(&markdown, name))
        }
    })
}

/// The file's bytes, refused past `cap`.
///
/// # Errors
/// `TooLarge` past `cap`; `Io` when it can't be read.
pub fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>, ImportError> {
    if fs::metadata(path)?.len() > cap {
        return Err(ImportError::TooLarge { what: "the file" });
    }
    // Read to one byte past the cap: a file grown since it was measured is
    // still refused.
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(fs::File::open(path)?, cap.saturating_add(1)),
        &mut bytes,
    )?;
    if bytes.len() as u64 > cap {
        return Err(ImportError::TooLarge { what: "the file" });
    }
    Ok(bytes)
}

/// The library's cards from rows of the file named `name`, by their key;
/// none for pasted text.
///
/// # Errors
/// The library's own.
pub fn known_rows<L: LibraryAccess>(
    library: &L,
    name: &str,
) -> kata_core::Result<HashMap<String, SourceState>> {
    let Some(prefix) = plan::row_prefix(name) else { return Ok(HashMap::new()) };
    library.with(|lib| lib.sources(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_whole_up_to_its_cap_whatever_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("one.txt");
        fs::write(&path, b"x").unwrap();
        assert_eq!(read_capped(&path, 1).unwrap(), b"x");
        assert_eq!(read_capped(&path, u64::MAX).unwrap(), b"x", "the largest cap too");
        assert!(matches!(read_capped(&path, 0), Err(ImportError::TooLarge { .. })));
    }
}
