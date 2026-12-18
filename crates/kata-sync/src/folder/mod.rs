// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder as sync sees it: a few file operations, so the same sync
//! code runs on the local file system (a Mac's or iPhone's, or a folder
//! elsewhere) and on a simulated cloud folder in tests.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod at;
mod path;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use at::AtFolder;
pub use path::PathFolder;

/// The sync folder on this system: on Apple's, reached through one handle
/// on its root (decision 38); elsewhere, by checked paths.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub type LocalFolder = AtFolder;
/// The sync folder on this system: on Apple's, reached through one handle
/// on its root (decision 38); elsewhere, by checked paths.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub type LocalFolder = PathFolder;

/// How old a temporary file must be before it counts as left by a crash.
/// Younger ones may be another device's, still being written.
pub(crate) const STALE_TEMPORARY: Duration = Duration::from_hours(24);

/// One entry in a folder listing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Listed {
    /// The entry's name (not its path).
    pub name: String,
    /// Whether it can be read now. A cloud provider can list a file before
    /// it has downloaded it; ask for it with `Folder::request`.
    pub ready: bool,
    /// Its size in bytes, as listed (0 for a folder).
    pub len: u64,
    /// Whether the provider says it is fetching the file now, so waiting
    /// for it costs no patience. Only a file not ready can be.
    pub downloading: bool,
}

/// The file operations sync needs. Paths are `/`-separated and relative to
/// the sync folder's `Kata` root; every method refuses a path that fails
/// `valid_path` with `InvalidInput`.
pub trait Folder: Send {
    /// A round of sync begins: what it reads and writes from here is one
    /// folder, the one the root's path names now. Rounds nest: one begun
    /// inside another is part of it, and reads the folder it holds. Required, so a folder
    /// that wraps another passes it on rather than dropping it.
    fn round_begins(&self);

    /// The round has ended (the outermost, when they nest): nothing of the
    /// folder is held until the next (a drive holding it can be ejected).
    /// A call between rounds reads the folder the root's path names at that
    /// call, and holds nothing. Required, like `round_begins`.
    fn round_ends(&self);

    /// The entries in `dir` (`""` for the top level), files and folders
    /// alike. A missing `dir` lists as empty. Hidden entries (names starting
    /// with `.`) are left out, but a provider's placeholder for a file not
    /// downloaded is listed under the file's name, not ready. So is a file
    /// the system keeps without its data, with its real size.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>>;

    /// Ask the provider to download `path`, where it can: `LocalFolder` asks
    /// iCloud Drive on a Mac. Does nothing where every file is already
    /// local, or where only the provider or the person can start a download.
    ///
    /// # Errors
    /// I/O errors, the provider's refusal, or `InvalidInput` for a path
    /// `valid_path` refuses or one through a link.
    fn request(&self, path: &str) -> io::Result<()>;

    /// The whole file. A file longer than `limit` bytes is refused with
    /// `InvalidData`, so a huge file in the folder can't exhaust memory.
    ///
    /// # Errors
    /// I/O errors, `InvalidData` past `limit`, or `InvalidInput`.
    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>>;

    /// Create `path` holding `bytes`, creating its folders as needed, but
    /// never the folder the root is in. Never overwrites: an existing file
    /// is `AlreadyExists`.
    ///
    /// # Errors
    /// I/O errors, `AlreadyExists`, or `InvalidInput`.
    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()>;

    /// Remove `path`. A file already gone is fine.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn remove(&self, path: &str) -> io::Result<()>;

    /// Remove the folder `dir` if it is empty. One gone, or holding
    /// anything, is fine and left as it is.
    ///
    /// # Errors
    /// I/O errors, or `InvalidInput` for a path `valid_path` refuses.
    fn remove_dir(&self, dir: &str) -> io::Result<()>;

    /// Where the folder is, the same from session to session, so what sync
    /// keeps about one folder is never taken for another's.
    fn place(&self) -> String;
}

/// Whether `path` is safe to use inside the sync folder: one to three parts,
/// each 1 to 200 bytes (leaving room for a temporary name within the usual
/// 255), none hidden (starting with `.`, which also rules out `.` and `..`),
/// and no control characters, `\` or `:`. Anything that could leave the
/// folder or name a temporary file is refused.
#[must_use]
pub fn valid_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    (1..=3).contains(&parts.len())
        && parts.iter().all(|part| {
            (1..=200).contains(&part.len())
                && !part.starts_with('.')
                && !part.chars().any(|c| c.is_control() || c == '\\' || c == ':')
        })
}

pub(crate) fn checked(path: &str) -> io::Result<&str> {
    if valid_path(path) {
        Ok(path)
    } else {
        Err(io::Error::new(ErrorKind::InvalidInput, format!("not a sync folder path: {path:?}")))
    }
}

/// Whether a failed hard link means the file system has none, rather than
/// a real failure (no space, no folder, an I/O error).
pub(crate) fn no_hard_links(e: &io::Error) -> bool {
    // EPERM: what Linux file systems without hard links return.
    const EPERM: i32 = 1;
    e.kind() == ErrorKind::Unsupported || (cfg!(unix) && e.raw_os_error() == Some(EPERM))
}

/// Make the folder `dir`, whose parent is there. One already there is
/// fine; a name taken by anything else (a file, a link to nowhere) is
/// reported as missing.
pub(crate) fn make_dir(dir: &Path) -> io::Result<()> {
    match fs::create_dir(dir) {
        Ok(()) => Ok(()),
        Err(_) if dir.is_dir() => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            Err(io::Error::new(ErrorKind::NotFound, format!("{} is not a folder", dir.display())))
        }
        Err(e) => Err(e),
    }
}

/// The file an iCloud placeholder (`.name.icloud`) stands in for.
pub(crate) fn placeholder(name: &str) -> Option<&str> {
    let file = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    (!file.is_empty() && !file.starts_with('.')).then_some(file)
}

/// The Mac's mark (`SF_DATALESS` in `sys/stat.h`) on a file kept without its
/// data: an iCloud file not downloaded, where no placeholder is made.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) const SF_DATALESS: u32 = 0x4000_0000;

/// Whether a file's flags say the file system keeps it without its data.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) fn kept_without_data(flags: u32) -> bool {
    flags & SF_DATALESS != 0
}

/// Whether the file `meta` describes can be read now, without waiting for a
/// download. Only Apple's systems keep files without their data;
/// elsewhere, yes.
pub(crate) fn readable_now(meta: &fs::Metadata) -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        #[cfg(target_os = "ios")]
        use std::os::ios::fs::MetadataExt;
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::MetadataExt;
        !kept_without_data(meta.st_flags())
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        let _ = meta;
        true
    }
}

/// Whether the provider says it is fetching the file at `path` now. Only
/// iCloud Drive on a Mac or iPhone can say; elsewhere, no.
pub(crate) fn provider_is_fetching(path: &Path) -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    return crate::icloud::downloading(path);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        let _ = path;
        false
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::kept_without_data;

    /// The flags from the Mac's `sys/stat.h` that sit beside the dataless
    /// mark and must not be taken for it.
    const OTHER_FLAGS: [u32; 7] = [0x20, 0x8000, 0x1_0000, 0x2_0000, 0x8_0000, 0x80_0000, 0x8000_0000];

    #[test]
    fn only_the_dataless_mark_means_a_file_is_kept_without_its_data() {
        assert!(kept_without_data(0x4000_0000));
        assert!(!kept_without_data(0));
        for flag in OTHER_FLAGS {
            assert!(!kept_without_data(flag), "flag {flag:#x} taken for dataless");
            assert!(kept_without_data(flag | 0x4000_0000), "flag {flag:#x} hid the mark");
        }
    }
}
