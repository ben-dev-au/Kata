// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images through the folder's `media/`. Each is named by its content, so a
//! copy is checked against its name before it is taken, and two devices
//! writing the same image write the same file. Only a name some card uses
//! (live, or deleted in the last 30 days) is taken or given, so an image
//! removed here isn't fetched again, nor given back once gone from the
//! folder (see `media_use`).

use std::collections::HashSet;
use std::fs;

use kata_core::store::Library;
use kata_core::store::media::{MEDIA_BYTES, MEDIA_DIR, holds, is_media_name};

use super::{FolderTransport, PATIENCE, Strikes, SyncError, SyncReport, count_wait, failed, is_passing};
use crate::folder::{Folder, Listed};

impl<F: Folder> FolderTransport<F> {
    /// Take in the folder's images this library lacks and, when `write`,
    /// copy in this library's images the folder lacks: each only if a card
    /// uses it. A copy that doesn't
    /// match its name (still arriving, or damaged) is waited on for a few
    /// rounds, then skipped every round and left where it is.
    ///
    /// # Errors
    /// Only a full folder, as for any write.
    pub(super) fn media(
        &mut self,
        library: &mut Library,
        write: bool,
        report: &mut SyncReport,
        round: &mut Strikes,
    ) -> Result<(), SyncError> {
        let Ok(local) = library.media_names() else {
            report.skipped += 1;
            return Ok(());
        };
        let local: HashSet<String> = local.into_iter().collect();
        let listed = match self.folder.list(MEDIA_DIR) {
            Ok(listed) => listed,
            Err(e) => {
                count_wait(is_passing(&e), report);
                return Ok(());
            }
        };
        let there: HashSet<&str> =
            listed.iter().map(|e| e.name.as_str()).filter(|name| is_media_name(name)).collect();
        let lacking: Vec<&Listed> =
            listed.iter().filter(|e| there.contains(e.name.as_str()) && !local.contains(&e.name)).collect();
        let extra: Vec<&String> = local.iter().filter(|name| !there.contains(name.as_str())).collect();
        if lacking.is_empty() && (extra.is_empty() || !write) {
            return Ok(());
        }
        // Read only when something differs: it reads every card.
        let Ok(used) = library.media_in_use() else {
            report.skipped += 1;
            return Ok(());
        };
        for entry in lacking.into_iter().filter(|e| used.contains(&e.name)) {
            self.take_media(library, entry, report, round);
        }
        if write {
            for name in extra.into_iter().filter(|name| used.contains(*name)) {
                give_media(&self.folder, library, name, report)?;
            }
        }
        Ok(())
    }

    /// Read one stored file (an image or text) from the folder and keep it if
    /// it matches its name.
    fn take_media(
        &mut self,
        library: &mut Library,
        entry: &Listed,
        report: &mut SyncReport,
        round: &mut Strikes,
    ) {
        let path = format!("{MEDIA_DIR}/{}", entry.name);
        let before = &self.memory.strikes;
        if !entry.ready {
            let _ = self.folder.request(&path);
            count_wait(round.waiting(before, &path, entry), report);
            return;
        }
        let limit = u64::try_from(MEDIA_BYTES).unwrap_or(u64::MAX);
        let bytes = match self.folder.read(&path, limit) {
            Ok(bytes) => bytes,
            // Not downloaded after all, or gone meanwhile.
            Err(e) if is_passing(&e) || e.kind() == std::io::ErrorKind::NotFound => {
                count_wait(round.waiting(before, &path, entry), report);
                return;
            }
            Err(_) => {
                count_wait(round.strike(before, &path) < PATIENCE, report);
                return;
            }
        };
        if !holds(&entry.name, &bytes) {
            count_wait(round.strike(before, &path) < PATIENCE, report);
            return;
        }
        if library.add_stored(&entry.name, &bytes).is_err() {
            report.skipped += 1;
        }
    }
}

/// Copy one of this library's stored files into the folder, if it still
/// matches its name.
fn give_media<F: Folder>(
    folder: &F,
    library: &Library,
    name: &str,
    report: &mut SyncReport,
) -> Result<(), SyncError> {
    let Some(bytes) = library.media_path(name).and_then(|path| fs::read(path).ok()) else {
        report.skipped += 1;
        return Ok(());
    };
    if !holds(name, &bytes) {
        report.skipped += 1;
        return Ok(());
    }
    match folder.create(&format!("{MEDIA_DIR}/{name}"), &bytes) {
        // Another device wrote it first: the same bytes, by its name.
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => failed(e, report),
    }
}
