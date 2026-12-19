// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync folder this device uses, kept in the app's data folder as
//! `sync.json`: never synced, since it names this device's own folder.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kata_core::store::Library;
use kata_sync::folder::LocalFolder;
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
    /// Where in the folder chosen sync keeps its files, settled as it was
    /// chosen. Absent from settings kept before there was a choice: those
    /// devices go on in the folder called `Kata` inside it.
    #[serde(default)]
    pub within: Within,
}

/// Where in the folder chosen sync keeps its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Within {
    /// In that folder itself.
    Itself,
    /// In the folder of this name inside it. Kept by its name, so another
    /// that turns up later, spelled another way, is never taken for it: it
    /// may hold other cards.
    Child(String),
}

impl Default for Within {
    fn default() -> Self {
        Within::Child(ROOT.into())
    }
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
        let fresh = SyncSettings::fresh();
        fresh.save(dir)?;
        Ok(fresh)
    }

    /// Settings with a new install id and no folder chosen.
    #[must_use]
    pub fn fresh() -> SyncSettings {
        SyncSettings { install: Uuid::now_v7(), choice: None, seen_format: false, within: Within::default() }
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

    /// A new folder chosen: it has never been seen holding a format, and
    /// the sync folder is the `Kata` folder inside it.
    pub fn choose(&mut self, choice: FolderChoice) {
        self.choice = Some(choice);
        self.seen_format = false;
        self.within = Within::default();
    }
}

/// The sync folder's own name, inside the folder picked.
const ROOT: &str = "Kata";

/// The sync folder: the folder picked, or the one in it that sync keeps its
/// files in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncFolder {
    root: PathBuf,
    /// The folder picked is the sync folder itself.
    is_picked: bool,
    to_be_made: bool,
}

impl SyncFolder {
    /// `folder`, as picked now. One called `Kata` (however it is cased) is
    /// the sync folder itself; any other holds a `Kata` folder. So a device
    /// given the shared folder and one given the `Kata` folder in it sync in
    /// the same place.
    #[must_use]
    pub fn picked(folder: &Path) -> SyncFolder {
        if folder.file_name().is_some_and(is_kata) {
            SyncFolder { root: folder.to_path_buf(), is_picked: true, to_be_made: false }
        } else {
            SyncFolder::inside(folder)
        }
    }

    /// The `Kata` folder in `folder`, under the name it has now, or a new one.
    fn inside(folder: &Path) -> SyncFolder {
        let root = kata_in(folder).ok().flatten().unwrap_or_else(|| folder.join(ROOT));
        SyncFolder { root, is_picked: false, to_be_made: true }
    }

    /// `folder`, as `settings` kept it: the same place in it, whatever else
    /// is there now. One that has held a `format.json` isn't made again, as
    /// it may only not be listed yet.
    #[must_use]
    pub fn kept(folder: &Path, settings: &SyncSettings) -> SyncFolder {
        match &settings.within {
            Within::Itself => SyncFolder { root: folder.to_path_buf(), is_picked: true, to_be_made: false },
            Within::Child(name) => {
                SyncFolder { root: folder.join(name), is_picked: false, to_be_made: !settings.seen_format }
            }
        }
    }

    /// The same choice made afresh, the person having said to use a folder
    /// that is gone: made again under the name it had, or, for one inside
    /// the folder picked, the `Kata` folder there now if it was only renamed.
    ///
    /// # Errors
    /// The folder it goes in can't be reached or written to now, or holds
    /// something else in its place, so the choice is to stay as it is.
    pub fn made_again(&self) -> io::Result<SyncFolder> {
        if let Some(folder) = self.root.parent().filter(|_| !self.is_picked)
            && let Some(root) = kata_in(folder)?
        {
            return Ok(SyncFolder { root, ..self.clone() });
        }
        match fs::create_dir(&self.root) {
            Err(e) if !self.root.symlink_metadata().is_ok_and(|there| there.is_dir()) => Err(e),
            _ => Ok(self.clone()),
        }
    }

    /// Where it is in the folder picked, to keep.
    #[must_use]
    pub fn within(&self) -> Within {
        match self.root.file_name() {
            Some(name) if !self.is_picked => Within::Child(name.to_string_lossy().into_owned()),
            _ => Within::Itself,
        }
    }

    /// Its files, as sync reads and writes them.
    #[must_use]
    pub fn files(&self) -> LocalFolder {
        let root = self.root.clone();
        if self.is_picked { LocalFolder::picked(root) } else { LocalFolder::new(root) }
    }

    /// Whether to make the sync folder before the first round: only a new
    /// one, inside the folder picked. Any other that is gone is said to be
    /// missing.
    #[must_use]
    pub fn to_be_made(&self) -> bool {
        self.to_be_made
    }

    /// The sync folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The sync folder's display name, never its path: its own name after
    /// the folder it is in, the same whichever of the two was picked.
    #[must_use]
    pub fn name(&self) -> String {
        match self.root.parent() {
            Some(parent) => format!("{} \u{203a} {}", display_name(parent), display_name(&self.root)),
            None => display_name(&self.root),
        }
    }
}

/// Whether `name` is the sync folder's, however it is cased.
fn is_kata(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(ROOT)
}

/// The `Kata` folder in `folder`, under the name it has: one made by hand
/// as `kata` is used, so where names are told apart by case (an iPhone) no
/// second one is made beside it. `None` when there is none.
///
/// # Errors
/// The folder can't be listed now, so nothing is known of what it holds.
fn kata_in(folder: &Path) -> io::Result<Option<PathBuf>> {
    let found: Vec<PathBuf> = fs::read_dir(folder)?
        .flatten()
        .filter(|entry| is_kata(&entry.file_name()) && entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    let exact = found.iter().find(|path| path.file_name().is_some_and(|name| name == ROOT));
    Ok(exact.or(found.first()).cloned())
}

/// `folder`, or where it leads if it is a link: sync refuses a sync folder
/// that is a link, so one picked is followed once, here.
///
/// # Errors
/// A link that leads nowhere.
pub fn followed(folder: &Path) -> io::Result<PathBuf> {
    if fs::symlink_metadata(folder).is_ok_and(|meta| meta.file_type().is_symlink()) {
        fs::canonicalize(folder)
    } else {
        Ok(folder.to_path_buf())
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
    fn a_folder_called_kata_is_the_sync_folder_itself() {
        for (picked, root, name) in [
            ("/made/up/Drive", "/made/up/Drive/Kata", "Drive \u{203a} Kata"),
            ("/made/up/Drive/Kata", "/made/up/Drive/Kata", "Drive \u{203a} Kata"),
            ("/made/up/Drive/kata", "/made/up/Drive/kata", "Drive \u{203a} kata"),
            ("/made/up/Kata sync", "/made/up/Kata sync/Kata", "Kata sync \u{203a} Kata"),
            (
                "/made/up/Library/Mobile Documents/com~apple~CloudDocs/Kata",
                "/made/up/Library/Mobile Documents/com~apple~CloudDocs/Kata",
                "iCloud Drive \u{203a} Kata",
            ),
        ] {
            let folder = SyncFolder::picked(Path::new(picked));
            assert_eq!(folder.root(), Path::new(root), "{picked}");
            assert_eq!(folder.name(), name, "{picked}");
        }
    }

    /// The name is kept, so the folder is the same one whatever is there
    /// when Kata opens again; settings from before it was kept mean `Kata`.
    #[test]
    fn a_kept_folder_is_the_one_it_was_picked_as() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("kata")).unwrap();
        let mut settings = SyncSettings::fresh();
        for picked in [dir.path().to_path_buf(), dir.path().join("kata")] {
            let picked_folder = SyncFolder::picked(&picked);
            settings.within = picked_folder.within();
            let written = serde_json::to_vec(&settings).unwrap();
            let read: SyncSettings = serde_json::from_slice(&written).unwrap();
            assert_eq!(read, settings);
            assert_eq!(SyncFolder::kept(&picked, &read).root(), picked_folder.root());
        }
        let before = serde_json::json!({ "install": Uuid::nil(), "choice": null, "seenFormat": true });
        let before: SyncSettings = serde_json::from_value(before).unwrap();
        let kept = SyncFolder::kept(dir.path(), &before);
        assert_eq!(kept.root(), dir.path().join("Kata"));
        assert!(!kept.to_be_made(), "it has been used, so it is never made again");
    }

    #[test]
    fn a_folder_chosen_again_is_found_under_its_new_spelling() {
        let dir = tempfile::tempdir().unwrap();
        let folder = SyncFolder::picked(dir.path());
        assert_eq!(folder.root(), dir.path().join("Kata"));
        fs::create_dir(dir.path().join("kata")).unwrap();
        assert_eq!(folder.made_again().unwrap().root(), dir.path().join("kata"));
    }

    #[test]
    fn a_folder_whose_drive_is_away_isnt_chosen_again() {
        let dir = tempfile::tempdir().unwrap();
        let away = dir.path().join("Drive");
        for folder in [SyncFolder::picked(&away), SyncFolder::picked(&away.join("kata"))] {
            assert_eq!(folder.made_again().unwrap_err().kind(), io::ErrorKind::NotFound);
            assert!(!away.exists());
            fs::create_dir(&away).unwrap();
            assert_eq!(folder.made_again().unwrap(), folder, "made under the name it had");
            assert!(folder.root().is_dir());
            fs::remove_dir_all(&away).unwrap();
        }
    }

    /// A link whose target is away is in the way, not the folder.
    #[cfg(unix)]
    #[test]
    fn a_folder_with_something_else_in_its_place_isnt_chosen_again() {
        let dir = tempfile::tempdir().unwrap();
        let folder = SyncFolder::picked(dir.path());
        std::os::unix::fs::symlink(dir.path().join("away"), folder.root()).unwrap();
        assert_eq!(folder.made_again().unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }

    /// What it holds isn't known, so none is made that may sit beside it.
    #[cfg(unix)]
    #[test]
    fn a_folder_in_one_that_cant_be_listed_isnt_chosen_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = SyncFolder::picked(dir.path());
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o300)).unwrap();
        let again = folder.made_again();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(again.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(!folder.root().exists());
    }

    #[test]
    fn only_a_folder_called_kata_is_taken_for_one() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("kata"), b"a file").unwrap();
        assert_eq!(SyncFolder::picked(dir.path()).root(), dir.path().join("Kata"));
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
