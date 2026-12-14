// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder this device uses, kept in the app's data folder as
//! `sync.json`: never synced, since it names this device's own folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where this device syncs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderChoice {
    /// A folder on the Mac's own file system.
    Path(PathBuf),
    /// An iPhone folder, as a security-scoped bookmark.
    Bookmark(Vec<u8>),
    /// Chosen not to sync: the library stays on this device.
    DeviceOnly,
}

/// What `sync.json` holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSettings {
    /// This install's own id, made once.
    pub install: Uuid,
    /// None until a folder (or this device only) is chosen.
    pub choice: Option<FolderChoice>,
    /// The folder has held a `format.json` since it was chosen, so one that
    /// no longer does was emptied or swapped, and is never written to
    /// until the person says to use it.
    pub seen_format: bool,
}

const FILE: &str = "sync.json";

impl SyncSettings {
    /// The settings in `dir`; a missing or unreadable file gives fresh ones
    /// (a new install id, no folder), saved at once.
    ///
    /// # Errors
    /// Writing fresh settings failed.
    pub fn load(dir: &Path) -> io::Result<SyncSettings> {
        let read = fs::read(dir.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if let Some(settings) = read {
            return Ok(settings);
        }
        let fresh = SyncSettings { install: Uuid::now_v7(), choice: None, seen_format: false };
        fresh.save(dir)?;
        Ok(fresh)
    }

    /// Writes the settings whole: to a temporary name, then renamed over.
    ///
    /// # Errors
    /// I/O errors.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!(".{FILE}.new"));
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fs::write(&temp, bytes)?;
        fs::rename(&temp, dir.join(FILE))
    }

    /// A new folder chosen: it has never been seen holding a format.
    pub fn choose(&mut self, choice: FolderChoice) {
        self.choice = Some(choice);
        self.seen_format = false;
    }
}

/// A folder's display name, never its path: its last part.
#[must_use]
pub fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(|| "the sync folder".to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_load_makes_an_install_id_once() {
        let dir = tempfile::tempdir().unwrap();
        let first = SyncSettings::load(dir.path()).unwrap();
        let again = SyncSettings::load(dir.path()).unwrap();
        assert_eq!(first.install, again.install);
        assert_eq!(first.choice, None);
    }

    #[test]
    fn a_choice_is_kept_and_starts_unseen() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SyncSettings::load(dir.path()).unwrap();
        s.seen_format = true;
        s.choose(FolderChoice::Path(PathBuf::from("/made/up/Kata sync")));
        s.save(dir.path()).unwrap();
        let back = SyncSettings::load(dir.path()).unwrap();
        assert_eq!(back.choice, Some(FolderChoice::Path(PathBuf::from("/made/up/Kata sync"))));
        assert!(!back.seen_format);
    }

    #[test]
    fn a_damaged_file_starts_afresh() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), b"{ not json").unwrap();
        let s = SyncSettings::load(dir.path()).unwrap();
        assert_eq!(s.choice, None);
    }

    #[test]
    fn only_the_folders_name_is_shown() {
        assert_eq!(display_name(Path::new("/Users/someone/Library/Kata sync")), "Kata sync");
    }
}
