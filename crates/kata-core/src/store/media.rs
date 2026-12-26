// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images, and fields too long to keep in a card, kept as files beside the
//! library, named by their content: the SHA-256 of the bytes and the type's
//! extension (`.txt` for text). A file is written once and never changed,
//! so two devices never disagree about one.

use std::borrow::Cow;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::Library;
use super::search::to_hex;
use crate::{CoreError, Result, svg};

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
    /// Kept cleaned of all that could run or load ([`svg::clean`]).
    Svg,
}

impl ImageKind {
    /// The type `bytes` start as, if it is one kept.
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
        } else if svg::is_one(bytes) {
            Some(Self::Svg)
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
            Self::Svg => "svg",
        }
    }
}

/// Whether `bytes` are an image that would be kept: of a kept type and, for
/// an SVG, one that can be read and drawn. One too large counts as well, so
/// it is refused for its size.
#[must_use]
pub fn is_kept(bytes: &[u8]) -> bool {
    match ImageKind::of(bytes) {
        Some(ImageKind::Svg) => bytes.len() > MEDIA_BYTES || svg::clean(bytes).is_some(),
        kind => kind.is_some(),
    }
}

/// The stored-file names `text` links to (`media/<name>`).
pub(crate) fn named_media(text: &str) -> impl Iterator<Item = &str> {
    named_media_at(text).map(|(_, name)| name)
}

/// The names [`named_media`] gives, each with where it starts.
fn named_media_at(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.match_indices("media/").filter_map(|(at, found)| {
        let start = at + found.len();
        let rest = &text[start..];
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).unwrap_or(rest.len());
        let name = rest[..end].trim_end_matches('.');
        is_media_name(name).then_some((start, name))
    })
}

/// `text` with each stored file's name left out.
pub(crate) fn without_names(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, name) in named_media_at(text) {
        out.push_str(&text[at..start]);
        at = start + name.len();
    }
    out.push_str(&text[at..]);
    out
}

/// The extension of a stored text file.
const TEXT: &str = "txt";

/// Whether `name` is a stored file's name exactly: 64 lower-case hex
/// digits, a dot and a kept image type's extension or `txt`. Nothing else
/// is ever a path.
#[must_use]
pub fn is_media_name(name: &str) -> bool {
    name_parts(name).is_some()
}

/// Whether `name` is a stored image's name: what may be shown as an image.
/// A text file never is; it is read only as plain text.
#[must_use]
pub fn is_image_name(name: &str) -> bool {
    name_parts(name).is_some_and(|extension| extension != TEXT)
}

/// A stored file's extension, if `name` is one's name exactly.
fn name_parts(name: &str) -> Option<&str> {
    let (hex, extension) = name.split_once('.')?;
    (hex.len() == 64
        && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && matches!(extension, "png" | "jpg" | "gif" | "webp" | "svg" | TEXT))
    .then_some(extension)
}

/// The file name text is kept under, `<sha-256>.txt`, if `bytes` are UTF-8.
#[must_use]
pub fn text_name_for(bytes: &[u8]) -> Option<String> {
    std::str::from_utf8(bytes).ok()?;
    Some(format!("{}.{TEXT}", to_hex(Sha256::digest(bytes))))
}

/// Whether `bytes` are the stored file `name`, checked by the kind its name
/// says: text that happens to start as an image does is still text. Sync
/// checks every copy with this.
#[must_use]
pub fn holds(name: &str, bytes: &[u8]) -> bool {
    let expected = match name_parts(name) {
        Some(TEXT) => text_name_for(bytes),
        Some(_) => name_for(bytes),
        None => None,
    };
    expected.as_deref() == Some(name)
}

/// The file name `bytes` are kept under, `<sha-256>.<ext>`, if they are an
/// image of a kept type. Sync checks a copy against its name with this.
#[must_use]
pub fn name_for(bytes: &[u8]) -> Option<String> {
    let kind = ImageKind::of(bytes)?;
    Some(format!("{}.{}", to_hex(Sha256::digest(bytes)), kind.extension()))
}

/// What [`Library::add_media`] keeps for `bytes`, and its name.
fn as_kept(bytes: &[u8]) -> Result<(String, Cow<'_, [u8]>)> {
    if bytes.len() > MEDIA_BYTES {
        return Err(CoreError::FieldTooLarge { limit: MEDIA_BYTES });
    }
    let refused = || CoreError::InvalidInput("only PNG, JPEG, GIF, WebP and SVG images are kept".into());
    let kept = if ImageKind::of(bytes) == Some(ImageKind::Svg) {
        Cow::Owned(svg::clean(bytes).ok_or_else(refused)?)
    } else {
        Cow::Borrowed(bytes)
    };
    // Writing `>` as `&gt;` can take one near the limit past it.
    if kept.len() > MEDIA_BYTES {
        return Err(CoreError::FieldTooLarge { limit: MEDIA_BYTES });
    }
    Ok((name_for(&kept).ok_or_else(refused)?, kept))
}

/// The path [`Library::add_media`] would give for `bytes`, writing nothing;
/// none for what it would refuse.
#[must_use]
pub fn stored_as(bytes: &[u8]) -> Option<String> {
    as_kept(bytes).ok().map(|(name, _)| format!("media/{name}"))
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

/// The file opened so its modified time can be set: on Unix the owner may
/// set it through a read-only handle, so a read-only file is stamped too;
/// Windows needs a handle that may write its attributes.
fn stampable(path: &Path) -> std::io::Result<fs::File> {
    if cfg!(unix) { fs::File::open(path) } else { fs::File::options().write(true).open(path) }
}

impl Library {
    /// Keep the image `bytes` and return its path relative to the library,
    /// `media/<sha-256>.<ext>`. The same bytes again give the same path and
    /// write nothing. An SVG is kept cleaned, and named by what is kept. The
    /// file is written under a temporary name, synced,
    /// then renamed, so a crash never leaves half an image under a real name.
    ///
    /// # Errors
    /// `FieldTooLarge` past [`MEDIA_BYTES`]; `InvalidInput` for a type not
    /// kept, or a library with no folder (one in memory); `Io` if the file
    /// can't be written.
    pub fn add_media(&mut self, bytes: &[u8]) -> Result<String> {
        let (name, kept) = as_kept(bytes)?;
        self.keep(&name, &kept)
    }

    /// Keep `text`, a field too long for a card, and return its path
    /// relative to the library, `media/<sha-256>.txt`, as `add_media` keeps
    /// an image.
    ///
    /// # Errors
    /// As [`Library::add_media`], past [`MEDIA_BYTES`] or with no folder.
    pub fn add_text(&mut self, text: &str) -> Result<String> {
        if text.len() > MEDIA_BYTES {
            return Err(CoreError::FieldTooLarge { limit: MEDIA_BYTES });
        }
        let name = text_name_for(text.as_bytes()).unwrap_or_default();
        self.keep(&name, text.as_bytes())
    }

    /// Keep a stored file another device made, if `bytes` are what its name
    /// says ([`holds`]). An SVG is kept as it came, or its name would be
    /// wrong; it is cleaned each time it is shown.
    ///
    /// # Errors
    /// `InvalidInput` if they aren't; otherwise as [`Library::add_media`].
    pub fn add_stored(&mut self, name: &str, bytes: &[u8]) -> Result<String> {
        if bytes.len() > MEDIA_BYTES {
            return Err(CoreError::FieldTooLarge { limit: MEDIA_BYTES });
        }
        if !holds(name, bytes) {
            return Err(CoreError::InvalidInput(format!("the file doesn't match its name {name}")));
        }
        self.keep(name, bytes)
    }

    /// Writes `bytes` as `name` unless that file is already there.
    fn keep(&self, name: &str, bytes: &[u8]) -> Result<String> {
        let Some(dir) = &self.media_dir else {
            return Err(CoreError::InvalidInput("this library keeps no images".into()));
        };
        let path = dir.join(name);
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
        // Stamped with this library's clock, new or kept again, so a file a
        // card may be about to name isn't taken for unused for a day
        // (`unused_media`). Best effort: unstamped, it is only listed sooner.
        if let Ok(ms) = u64::try_from(self.wall.now_ms())
            && let Ok(file) = stampable(&path)
        {
            let _ = file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms));
        }
        Ok(format!("{MEDIA_DIR}/{name}"))
    }

    /// Where the stored file `name` is, if `name` is a stored file's name
    /// exactly and the file is there. Text files included: anything that
    /// shows images checks [`is_image_name`] first.
    #[must_use]
    pub fn media_path(&self, name: &str) -> Option<PathBuf> {
        if !is_media_name(name) {
            return None;
        }
        let path = self.media_dir.as_ref()?.join(name);
        path.is_file().then_some(path)
    }

    /// Where the stored file `name` lives, whether or not it is there, so
    /// the caller can tell a missing file from one that can't be read.
    pub(crate) fn media_file(&self, name: &str) -> Option<PathBuf> {
        is_media_name(name).then(|| self.media_dir.as_ref().map(|dir| dir.join(name))).flatten()
    }

    /// Every stored file's name, images and text, sorted.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_links_are_found_in_text() {
        let name = format!("{}.png", "a".repeat(64));
        let text = format!("See ![](media/{name}). And media/notone.png and media/{name}");
        assert_eq!(named_media(&text).collect::<Vec<_>>(), [name.as_str(), name.as_str()]);
    }
}
