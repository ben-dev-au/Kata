// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images kept as files beside the library, named by their content: the
//! SHA-256 of the bytes and the type's extension. A file is written once
//! and never changed, so two devices never disagree about one.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::Library;
use super::search::to_hex;
use crate::{CoreError, Result};

/// The largest image kept, in bytes.
pub const MEDIA_BYTES: usize = 20 * 1024 * 1024;

/// The folder beside the library that holds its images.
pub const MEDIA_DIR: &str = "media";

/// The image types kept. The type is read from the bytes, never a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageKind {
    /// The type `bytes` start as, if it is one kept. SVG is not: it can
    /// carry scripts.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    /// The extension a stored file of this type ends with.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }
}

/// Whether `name` is a stored image's file name exactly: 64 lower-case hex
/// digits, a dot and a kept type's extension. Nothing else is ever a path.
#[must_use]
pub fn is_media_name(name: &str) -> bool {
    let Some((hex, extension)) = name.split_once('.') else {
        return false;
    };
    hex.len() == 64
        && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && matches!(extension, "png" | "jpg" | "gif" | "webp")
}

/// The file name `bytes` are kept under, `<sha-256>.<ext>`, if they are an
/// image of a kept type. Sync checks a copy against its name with this.
#[must_use]
pub fn name_for(bytes: &[u8]) -> Option<String> {
    let kind = ImageKind::of(bytes)?;
    Some(format!("{}.{}", to_hex(Sha256::digest(bytes)), kind.extension()))
}

/// Whether `name` is a temporary file a write left behind.
fn is_temporary(name: &str) -> bool {
    // Written by `add_media` only, always in lower case.
    name.starts_with('.') && Path::new(name).extension().is_some_and(|e| e == "tmp")
}

/// Remove what writes cut short left in `dir`. Run when a library opens.
pub(super) fn tidy(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(is_temporary) {
            // Best effort: one left behind is tried again next time.
            let _ = fs::remove_file(entry.path());
        }
    }
}

impl Library {
    /// Keep the image `bytes` and return its path relative to the library,
    /// `media/<sha-256>.<ext>`. The same bytes again give the same path and
    /// write nothing. The file is written under a temporary name, synced,
    /// then renamed, so a crash never leaves half an image under a real name.
    ///
    /// # Errors
    /// `FieldTooLarge` past [`MEDIA_BYTES`]; `InvalidInput` for a type not
    /// kept, or a library with no folder (one in memory); `Io` if the file
    /// can't be written.
    pub fn add_media(&mut self, bytes: &[u8]) -> Result<String> {
        if bytes.len() > MEDIA_BYTES {
            return Err(CoreError::FieldTooLarge { limit: MEDIA_BYTES });
        }
        let name = name_for(bytes)
            .ok_or_else(|| CoreError::InvalidInput("only PNG, JPEG, GIF and WebP images are kept".into()))?;
        let Some(dir) = &self.media_dir else {
            return Err(CoreError::InvalidInput("this library keeps no images".into()));
        };
        let path = dir.join(&name);
        if !path.exists() {
            fs::create_dir_all(dir)?;
            let temporary = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
            let written = (|| {
                let mut file = fs::File::create(&temporary)?;
                file.write_all(bytes)?;
                file.sync_all()?;
                fs::rename(&temporary, &path)
            })();
            if written.is_err() {
                let _ = fs::remove_file(&temporary);
            }
            written?;
            // The rename itself survives a crash once the folder is synced.
            // Best effort, as in sync: the image is kept by now, and Windows
            // can't sync a folder at all.
            if let Ok(folder) = fs::File::open(dir) {
                let _ = folder.sync_all();
            }
        }
        Ok(format!("{MEDIA_DIR}/{name}"))
    }

    /// Where the stored image `name` is, if `name` is a stored image's file
    /// name exactly and the file is there.
    #[must_use]
    pub fn media_path(&self, name: &str) -> Option<PathBuf> {
        if !is_media_name(name) {
            return None;
        }
        let path = self.media_dir.as_ref()?.join(name);
        path.is_file().then_some(path)
    }

    /// Every stored image's file name, sorted.
    ///
    /// # Errors
    /// `Io` if the folder exists but can't be read.
    pub fn media_names(&self) -> Result<Vec<String>> {
        let Some(dir) = &self.media_dir else {
            return Ok(Vec::new());
        };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_media_name(name))
            .collect();
        names.sort_unstable();
        Ok(names)
    }
}
