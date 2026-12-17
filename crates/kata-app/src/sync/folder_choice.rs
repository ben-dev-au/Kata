// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder this device uses, kept in the app's data folder as
//! `sync.json`: never synced, since it names this device's own folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kata_core::store::Library;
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
    /// The settings in `dir`; a missing or damaged file gives fresh ones
    /// (a new install id, no folder), saved at once, the damaged file kept
    /// aside (`sync.json.damaged`, or `.damaged 2` and on).
    ///
    /// # Errors
    /// The file couldn't be read (it is left as it is), or writing fresh
    /// settings failed.
    pub fn load(dir: &Path) -> io::Result<SyncSettings> {
        let path = dir.join(FILE);
        match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(settings) => return Ok(settings),
                Err(_) => crate::data_folder::keep_aside(&path)?,
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let fresh = SyncSettings { install: Uuid::now_v7(), choice: None, seen_format: false };
        fresh.save(dir)?;
        Ok(fresh)
    }

    /// The choice kept in `dir`, writing nothing: a check that reads it
    /// beside sync starting never makes the file too.
    ///
    /// # Errors
    /// The file couldn't be read.
    pub fn kept_choice(dir: &Path) -> io::Result<Option<FolderChoice>> {
        match fs::read(dir.join(FILE)) {
            // Damaged: no choice, kept aside once sync starts.
            Ok(bytes) => Ok(serde_json::from_slice::<SyncSettings>(&bytes).ok().and_then(|s| s.choice)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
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

/// iCloud Drive's own folder, inside the home folder's `Library`.
const ICLOUD_DRIVE: &str = "Library/Mobile Documents/com~apple~CloudDocs";

/// A folder's display name, never its path: its last part, or "iCloud
/// Drive" for iCloud Drive's own folder.
#[must_use]
pub fn display_name(path: &Path) -> String {
    if path.ends_with(ICLOUD_DRIVE) {
        return "iCloud Drive".to_string();
    }
    path.file_name().map_or_else(|| "the sync folder".to_string(), |n| n.to_string_lossy().into_owned())
}

/// iCloud Drive's own folder on this Mac, under `home`; `None` when
/// iCloud Drive is off.
#[must_use]
pub fn icloud_drive(home: &Path) -> Option<PathBuf> {
    let drive = home.join(ICLOUD_DRIVE);
    drive.is_dir().then_some(drive)
}

/// Decision 70: the first launch asks where the cards live, once: while
/// no choice is kept (a folder, or this device only) and the library has
/// never held a change.
///
/// # Errors
/// The library couldn't be read.
pub fn first_launch(choice: Option<&FolderChoice>, library: &Library) -> kata_core::Result<bool> {
    Ok(choice.is_none() && library.change_mark()? == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_read_without_making_the_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(SyncSettings::kept_choice(dir.path()).unwrap(), None);
        assert!(!dir.path().join(FILE).exists(), "made only by sync starting");
        fs::write(dir.path().join(FILE), b"not settings").unwrap();
        assert_eq!(SyncSettings::kept_choice(dir.path()).unwrap(), None);
        assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), b"not settings", "left for sync to keep aside");
        let mut settings = SyncSettings::load(tempfile::tempdir().unwrap().path()).unwrap();
        settings.choose(FolderChoice::DeviceOnly);
        settings.save(dir.path()).unwrap();
        assert_eq!(SyncSettings::kept_choice(dir.path()).unwrap(), Some(FolderChoice::DeviceOnly));
    }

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
    fn a_file_that_cant_be_read_for_now_is_left_as_it_is() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let mut kept = SyncSettings::load(dir.path()).unwrap();
        kept.choose(FolderChoice::Path(PathBuf::from("/made/up/folder")));
        kept.save(dir.path()).unwrap();
        let file = dir.path().join(FILE);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        let read = SyncSettings::load(dir.path());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read.is_err(), "not taken for no settings");
        assert_eq!(SyncSettings::load(dir.path()).unwrap().choice, kept.choice, "the choice is still there");
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), b"{ not json").unwrap();
        SyncSettings::load(dir.path()).unwrap();
        assert_eq!(fs::read(dir.path().join("sync.json.damaged")).unwrap(), b"{ not json");
    }

    #[test]
    fn a_second_damaged_file_keeps_the_first() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), b"{ first").unwrap();
        SyncSettings::load(dir.path()).unwrap();
        fs::write(dir.path().join(FILE), b"{ second").unwrap();
        SyncSettings::load(dir.path()).unwrap();
        assert_eq!(fs::read(dir.path().join("sync.json.damaged")).unwrap(), b"{ first");
        assert_eq!(fs::read(dir.path().join("sync.json.damaged 2")).unwrap(), b"{ second");
    }

    #[test]
    fn only_the_folders_name_is_shown() {
        assert_eq!(display_name(Path::new("/Users/someone/Library/Kata sync")), "Kata sync");
    }

    #[test]
    fn icloud_drives_own_folder_is_named_icloud_drive() {
        assert_eq!(
            display_name(Path::new("/Users/someone/Library/Mobile Documents/com~apple~CloudDocs")),
            "iCloud Drive"
        );
    }

    #[test]
    fn icloud_drive_is_found_only_when_it_is_on() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(icloud_drive(home.path()), None);
        let drive = home.path().join("Library/Mobile Documents/com~apple~CloudDocs");
        fs::create_dir_all(&drive).unwrap();
        assert_eq!(icloud_drive(home.path()), Some(drive));
    }
}
