// SPDX-License-Identifier: AGPL-3.0-or-later
//! Anki packages (`.apkg`, `.colpkg`), modern and legacy, written from the
//! file format: a zip holding a SQLite collection (zstd-packed in modern
//! packages), a list of media names, and the media in numbered entries.

mod mask_file;
mod masks;
mod media;
mod path;
mod sqlite;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::{ImportError, Limits, Package, PackageFiles};

/// The collection's entry, newest format first. A modern package also
/// holds a legacy one, a stand-in asking older Anki to update.
const COLLECTIONS: [&str; 3] = ["collection.anki21b", "collection.anki21", "collection.anki2"];

/// Reads the package at `path`. The collection is unpacked into `scratch`
/// (never into memory) and read from there; nothing else is written.
///
/// # Errors
///
/// [`ImportError`] when the file isn't a package, breaks a limit, is
/// damaged, or can't be read; its message is for the person importing.
pub fn read(path: &Path, limits: &Limits, scratch: &Path) -> Result<Package, ImportError> {
    let mut files = PackageFiles::open(path, limits)?;
    let entry = COLLECTIONS.into_iter().find(|name| files.has(name)).ok_or(ImportError::NotAPackage)?;
    let db = scratch.join("collection.sqlite");
    let mut out = BufWriter::new(File::create(&db)?);
    files.unpack(entry, &mut out, u64::MAX)?;
    out.flush()?;
    drop(out);
    let media = media::list(&mut files)?;
    let mut package = sqlite::read(&db, limits)?;
    package.media = media;
    masks::join(&mut package, &mut files);
    package.name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Ok(package)
}
