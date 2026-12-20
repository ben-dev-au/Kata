// SPDX-License-Identifier: AGPL-3.0-or-later
//! The libraries the app keeps in its data folder: the main one, and each
//! backup restored into a library of its own, in `libraries/<id>/` and
//! kept on this device only. The page knows them by ids handed out here
//! and looked up in this list; an id is never joined to a path.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kata_core::clock::WallClock;
use kata_core::store::Library;
use kata_sync::backup::{BackupKind, list_backups, reader};
use kata_sync::folder::Folder;
use kata_sync::format::MAX_FILE;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::commands::CommandError;
use crate::state::{LIBRARY_FILE, OpenFailed, OpenFailure, Shared, open_in};
use crate::sync::app::SyncHandle;
use crate::sync::folder_choice::{FolderChoice, SyncSettings};

/// The main library's id.
pub const MAIN: &str = "main";
/// The list of libraries, in the app's data folder.
const LIST_FILE: &str = "libraries.json";
/// Where restored libraries live, in the app's data folder.
const DIR: &str = "libraries";
const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Serialize, Deserialize, Default)]
struct List {
    /// The library open last; the main one when none.
    open: Option<Uuid>,
    restored: Vec<Restored>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Restored {
    id: Uuid,
    label: String,
}

/// A library, as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryInfo {
    pub id: String,
    pub label: String,
    pub open: bool,
}

/// A backup, as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    /// Handed back to restore it: the folder it is in, hashed, and its name.
    pub id: String,
    /// Its UTC date, `yyyy-mm-dd`.
    pub day: String,
    pub size: u64,
    /// Made by a device that didn't hold every change.
    pub partial: bool,
}

/// A backup restored into a library of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoredLibrary {
    pub id: String,
    pub label: String,
    /// Images its cards use that this device doesn't have.
    pub missing_images: u32,
}

/// The id of `folder`'s backup called `name`. Every folder names a day's
/// backup alike, so the id says which folder too: one listed before the sync
/// folder changed is never taken for the new folder's of that day.
fn backup_id(folder: &dyn Folder, name: &str) -> String {
    let mut hash = DefaultHasher::new();
    folder.place().hash(&mut hash);
    format!("{:016x} {name}", hash.finish())
}

/// The backups in `folder`'s `backups/`, newest first.
///
/// # Errors
/// `Failed` when the folder can't be listed.
pub fn backups(folder: &dyn Folder) -> Result<Vec<BackupInfo>, CommandError> {
    Ok(list_backups(folder)
        .map_err(failed)?
        .into_iter()
        .map(|b| BackupInfo {
            id: backup_id(folder, &b.name),
            day: b.day.to_string(),
            size: b.len,
            partial: b.kind == BackupKind::Partial,
        })
        .collect())
}

/// The libraries in the app's data folder `root`.
pub struct Libraries {
    root: PathBuf,
}

impl Libraries {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Libraries { root: root.to_path_buf() }
    }

    /// The list as kept; a missing or unreadable one is the main library alone.
    fn load(&self) -> List {
        match std::fs::read(self.root.join(LIST_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("kata: the list of libraries couldn't be read: {e}");
                List::default()
            }),
            Err(_) => List::default(),
        }
    }

    /// The list to change and save back. A missing one is the main library
    /// alone, and a damaged one too, kept aside (`libraries.json.damaged`, or `.damaged 2` and on);
    /// one that can't be read now is an error, so nothing is saved over it.
    fn load_to_change(&self) -> io::Result<List> {
        let path = self.root.join(LIST_FILE);
        match std::fs::read(&path) {
            Ok(bytes) => {
                if let Ok(list) = serde_json::from_slice(&bytes) {
                    return Ok(list);
                }
                crate::data_folder::keep_aside(&path)?;
                Ok(List::default())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(List::default()),
            Err(e) => Err(e),
        }
    }

    fn save(&self, list: &List) -> io::Result<()> {
        let path = self.root.join(LIST_FILE);
        let part = self.root.join(format!("{LIST_FILE}.part"));
        std::fs::write(&part, serde_json::to_vec_pretty(list).map_err(io::Error::other)?)?;
        std::fs::rename(&part, &path)
    }

    fn folder(&self, id: Uuid) -> PathBuf {
        self.root.join(DIR).join(id.to_string())
    }

    /// The main library first, then each restored one, oldest first. The
    /// one in `open`, the folder held now, is marked open; with none, the
    /// one the list names.
    #[must_use]
    pub fn list(&self, open: Option<&Path>) -> Vec<LibraryInfo> {
        let list = self.load();
        let listed = self.open_id();
        let is_open = |id: &str, folder: &Path| open.map_or(id == listed, |open| open == folder);
        std::iter::once(LibraryInfo {
            id: MAIN.into(),
            label: "Your library".into(),
            open: is_open(MAIN, &self.root),
        })
        .chain(list.restored.into_iter().map(|r| {
            let id = r.id.to_string();
            LibraryInfo { open: is_open(&id, &self.folder(r.id)), id, label: r.label }
        }))
        .collect()
    }

    /// The folder of the library `id`, if it is one in the list.
    #[must_use]
    pub fn folder_of(&self, id: &str) -> Option<PathBuf> {
        if id == MAIN {
            return Some(self.root.clone());
        }
        let id = Uuid::try_parse(id).ok()?;
        self.load().restored.iter().any(|r| r.id == id).then(|| self.folder(id))
    }

    /// The library open last, while it is still there; else the main one.
    #[must_use]
    pub fn open_id(&self) -> String {
        self.load()
            .open
            .map(|id| id.to_string())
            .filter(|id| self.folder_of(id).is_some_and(|folder| folder.join(LIBRARY_FILE).is_file()))
            .unwrap_or_else(|| MAIN.into())
    }

    /// The folder of the library to open.
    #[must_use]
    pub fn open_folder(&self) -> PathBuf {
        self.folder_of(&self.open_id()).unwrap_or_else(|| self.root.clone())
    }

    fn set_open(&self, id: &str) -> io::Result<()> {
        let mut list = self.load_to_change()?;
        list.open = Uuid::try_parse(id).ok();
        self.save(&list)
    }

    /// Restore the backup `id` (as listed in `folder`) into a new library
    /// of its own, kept on this device only. The images its cards use are
    /// linked from `from`'s where this device has them, so removing them
    /// there leaves `from`'s; any it lacks are counted.
    ///
    /// # Errors
    /// `BadId` for a backup that isn't listed there now; `Unreadable` for one that
    /// can't be read yet or doesn't read whole; `Failed` for this device's
    /// own faults (the list, the disk) and when the library can't be made.
    pub fn restore(
        &self,
        folder: &dyn Folder,
        id: &str,
        from: &Library,
        wall: Box<dyn WallClock>,
    ) -> Result<RestoredLibrary, CommandError> {
        // One round: the backup read is from the folder listed, and nothing
        // of it is held once read.
        folder.round_begins();
        let found = list_backups(folder).map_err(failed).and_then(|listed| {
            let backup = listed
                .into_iter()
                .find(|b| backup_id(folder, &b.name) == id)
                .ok_or_else(|| CommandError::BadId { id: id.into() })?;
            let path = format!("backups/{}", backup.name);
            if !backup.ready {
                // Listed by the provider but not downloaded: ask for it, and say so.
                let _ = folder.request(&path);
                return Err(CommandError::Unreadable { message: "the backup hasn't downloaded yet".into() });
            }
            let bytes = folder.read(&path, MAX_FILE).map_err(|e| read_failure(&e))?;
            Ok((backup, bytes))
        });
        folder.round_ends();
        let (backup, bytes) = found?;
        let mut list = self.load_to_change().map_err(failed)?;
        let new = Uuid::now_v7();
        let place = self.folder(new);
        let made = (|| {
            std::fs::create_dir_all(&place).map_err(failed)?;
            let library = Library::import_export(&place.join(LIBRARY_FILE), wall, &mut reader(&bytes[..]))
                .map_err(import_failure)?;
            let mut settings = SyncSettings::load(&place).map_err(failed)?;
            settings.choose(FolderChoice::DeviceOnly);
            settings.save(&place).map_err(failed)?;
            link_images(&library, from, &place)
        })();
        let missing_images = match made {
            Ok(missing) => missing,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&place);
                return Err(e);
            }
        };
        let label = unique_label(&list, &format!("Backup of {}", date_words(&backup.day.to_string())));
        list.restored.push(Restored { id: new, label: label.clone() });
        if let Err(e) = self.save(&list) {
            // Unlisted, it could never be opened or removed.
            let _ = std::fs::remove_dir_all(&place);
            return Err(failed(e));
        }
        Ok(RestoredLibrary { id: new.to_string(), label, missing_images })
    }
}

/// Link each image `restored`'s cards use from `from`, copying where a
/// link can't be made; returns how many `from` doesn't have.
fn link_images(restored: &Library, from: &Library, place: &Path) -> Result<u32, CommandError> {
    let media = place.join(kata_core::store::media::MEDIA_DIR);
    let mut missing = 0;
    for name in restored.media_in_use()? {
        if restored.media_path(&name).is_some() {
            continue;
        }
        let Some(source) = from.media_path(&name) else {
            missing += 1;
            continue;
        };
        std::fs::create_dir_all(&media).map_err(failed)?;
        let target = media.join(&name);
        if std::fs::hard_link(&source, &target).is_err() {
            std::fs::copy(&source, &target).map_err(failed)?;
        }
    }
    Ok(missing)
}

/// `label`, or with a number after it when a library has it already.
fn unique_label(list: &List, label: &str) -> String {
    let taken = |l: &str| list.restored.iter().any(|r| r.label == l);
    if !taken(label) {
        return label.into();
    }
    // One more than there are restored libraries is always free.
    (2..=list.restored.len() + 1)
        .map(|n| format!("{label} ({n})"))
        .find(|l| !taken(l))
        .unwrap_or_else(|| label.into())
}

/// `2026-12-14` as "14 Dec 2026".
fn date_words(day: &str) -> String {
    let mut parts = day.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else { return day.into() };
    let month = m.parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1)));
    match (d.parse::<u32>(), month) {
        (Ok(d), Some(month)) => format!("{d} {month} {y}"),
        _ => day.into(),
    }
}

/// What else works on the open library, for a switch to stand aside.
#[derive(Default, Clone, Copy)]
pub struct OpenWith<'a> {
    /// Kept with the main library: they answer other apps only while it
    /// is the one open.
    pub connections: Option<&'a crate::connections::Connections>,
    /// The screen's imports: none may write across a switch.
    pub imports: Option<&'a crate::import_session::Imports>,
    /// How long to wait for a `kata` command at work on the library
    /// switched to; the usual time when `None`. Tests shorten it.
    pub commands_time: Option<std::time::Duration>,
}

/// Close the open library and open `id` in its place, with sync started
/// again on it, under its own writer. Refused while writes wait, as they
/// were made in the library open now. `local` is a folder on this
/// machine's own disk the new library's folder is locked in as well.
/// `with` says what else works on it.
///
/// # Errors
/// `BadId` for a library that isn't in the list; `AnswersWaiting` while
/// writes wait; `OpenFailed` when it can't be opened (the open library
/// stays open).
pub fn switch(
    shared: &Arc<Shared>,
    sync: &Arc<SyncHandle>,
    libraries: &Libraries,
    id: &str,
    local: &Path,
    logs: Option<&Path>,
    with: &OpenWith<'_>,
) -> Result<(), CommandError> {
    let connections = with.connections;
    let folder = libraries.folder_of(id).ok_or_else(|| CommandError::BadId { id: id.into() })?;
    let _one = shared.changing_libraries()?;
    // Already open: by the folder held, as the list may not name it if it
    // couldn't record an earlier switch.
    if shared.open_folder().map_or_else(|| libraries.open_id() == id, |open| open == folder) {
        return Ok(());
    }
    // A restored library is its file: one gone (removed by hand) isn't
    // made again empty, as opening would. The main library may be new.
    if id != MAIN && !folder.join(LIBRARY_FILE).is_file() {
        return Err(CommandError::OpenFailed(OpenFailed {
            reason: OpenFailure::Damaged,
            folder: folder.display().to_string(),
        }));
    }
    // Nothing is taken from here until it is open, as it would be written
    // to whichever library is open by then.
    let _no_writes = shared.taking_no_writes().map_err(|waiting| CommandError::AnswersWaiting {
        answers: waiting.answers + waiting.undos,
        elsewhere: false,
        unlocked: 0,
    })?;
    // A screen import writes to the library open now: not across a switch,
    // and one planned before it must be planned again.
    let _no_imports = with.imports.map(crate::import_session::Imports::claim).transpose().map_err(|_| {
        CommandError::NotYet {
            message: "an import is still running; open the library once it has finished".into(),
        }
    })?;
    // Commands from the page asked for before now, or from now until it is
    // open, are refused rather than reaching the other library.
    let mut era = shared.switching_era();
    // Held first, beside the library open now (which stays held, open and
    // syncing if this fails), so no `kata` command begins on it directly.
    let held = Shared::hold(&folder, local).map_err(CommandError::OpenFailed)?;
    // One already at work on it finishes before it opens: opening clears
    // what a write left half done, such as an image being added. One that
    // doesn't in time refuses the switch, letting the folder go.
    shared.wait_to_switch(&folder, with.commands_time.unwrap_or(crate::quitting::COMMANDS_TIME))?;
    let mut library = open_in(Some(&folder), logs).map_err(CommandError::OpenFailed)?;
    sync.closing();
    // Connections answer for the main library only, so they stop before
    // it is let go, and start again once it is open.
    let main = connections.filter(|c| c.folder() == folder);
    if let Some(connections) = connections.filter(|c| shared.open_folder().as_deref() == Some(c.folder())) {
        connections.holding(false);
    }
    // The library open now is let go only as this one takes its place,
    // once any command at work on it is done.
    shared.replace_once(|| {
        shared.use_folder(held);
        shared.replay_kept(&mut library);
        library
    });
    era.placed = true;
    if let Some(connections) = main {
        connections.holding(true);
    }
    // It is open now, so it syncs, and the page goes to it, even if the
    // list can't record it (the next launch then opens the one listed).
    if let Err(e) = libraries.set_open(id) {
        eprintln!("kata: the library opened couldn't be recorded as open: {e}");
    }
    crate::start_sync(shared, sync, &folder);
    Ok(())
}

/// A backup that couldn't be read from the folder: `Unreadable` when it
/// may be readable soon (not downloaded yet, or cut short), else `Failed`.
fn read_failure(e: &io::Error) -> CommandError {
    if kata_sync::transport::is_passing(e) || e.kind() == io::ErrorKind::UnexpectedEof {
        CommandError::Unreadable { message: format!("the backup can't be read yet: {e}") }
    } else {
        failed(e)
    }
}

/// A backup read that couldn't be made into a library: `Unreadable` when
/// the backup itself doesn't read whole, `Failed` for this device's own
/// faults (a full disk, a database write).
fn import_failure(e: kata_core::CoreError) -> CommandError {
    use kata_core::CoreError as E;
    let damaged = match &e {
        E::Json(_) | E::InvalidInput(_) => true,
        // The gzip reader says a damaged stream is invalid input or data.
        E::Io(io) => matches!(
            io.kind(),
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof
        ),
        _ => false,
    };
    if damaged {
        CommandError::Unreadable { message: format!("the backup doesn't read whole: {e}") }
    } else {
        failed(e)
    }
}

fn failed(e: impl std::fmt::Display) -> CommandError {
    CommandError::Failed { message: e.to_string() }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    fn unreadable(e: &CommandError) -> bool {
        matches!(e, CommandError::Unreadable { .. })
    }

    /// "It may still be downloading" only for a backup not there yet or that
    /// doesn't read whole; a fault of this device's disk is "Try again".
    #[test]
    fn a_restore_names_unreadable_only_what_the_backup_itself_caused() {
        use io::{Error, ErrorKind};
        for kind in
            [ErrorKind::TimedOut, ErrorKind::WouldBlock, ErrorKind::Interrupted, ErrorKind::UnexpectedEof]
        {
            assert!(unreadable(&read_failure(&Error::from(kind))), "reading: {kind:?}");
        }
        for kind in [ErrorKind::PermissionDenied, ErrorKind::NotFound] {
            assert!(!unreadable(&read_failure(&Error::from(kind))), "reading: {kind:?}");
        }
        let damaged = [
            kata_core::CoreError::Io(Error::from(ErrorKind::InvalidData)),
            kata_core::CoreError::Io(Error::from(ErrorKind::UnexpectedEof)),
            kata_core::CoreError::Io(Error::new(ErrorKind::InvalidInput, "corrupt gzip stream")),
            kata_core::CoreError::InvalidInput("not an export".into()),
            kata_core::CoreError::Json(serde_json::from_str::<u8>("x").unwrap_err()),
        ];
        for e in damaged {
            let shown = e.to_string();
            assert!(unreadable(&import_failure(e)), "importing: {shown}");
        }
        let disk = [
            kata_core::CoreError::Io(Error::from(ErrorKind::StorageFull)),
            kata_core::CoreError::Io(Error::from(ErrorKind::PermissionDenied)),
            kata_core::CoreError::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
                None,
            )),
        ];
        for e in disk {
            let shown = e.to_string();
            assert!(!unreadable(&import_failure(e)), "importing: {shown}");
        }
    }

    #[test]
    fn an_open_isnt_recorded_over_a_list_that_cant_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let libraries = Libraries::new(dir.path());
        let id = Uuid::now_v7();
        libraries
            .save(&List { open: None, restored: vec![Restored { id, label: "Restored".into() }] })
            .unwrap();
        let file = dir.path().join(LIST_FILE);
        let before = std::fs::read(&file).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        let refused = libraries.set_open(&id.to_string());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(refused.is_err(), "not taken for an empty list");
        assert_eq!(std::fs::read(&file).unwrap(), before, "the restored library is still listed");
    }
}
