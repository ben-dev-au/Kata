// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images through the folder's `media/`. Each is named by its content, so a
//! copy is checked against its name before it is taken, and two devices
//! writing the same image write the same file. Nothing here deletes one: an
//! image no card uses stays until the person cleans up (Phase 11).

use std::collections::HashSet;
use std::fs;

use kata_core::store::Library;
use kata_core::store::media::{MEDIA_BYTES, MEDIA_DIR, is_media_name, name_for};

use super::{FolderTransport, PATIENCE, Strikes, SyncError, SyncReport, count_wait, failed, is_passing};
use crate::folder::{Folder, Listed};

impl<F: Folder> FolderTransport<F> {
    /// Take in the folder's images this library lacks and, when `write`,
    /// copy in this library's images the folder lacks. A copy that doesn't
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
        let mut there = HashSet::with_capacity(listed.len());
        for entry in &listed {
            if !is_media_name(&entry.name) {
                continue;
            }
            there.insert(entry.name.as_str());
            if !local.contains(&entry.name) {
                self.take_media(library, entry, report, round);
            }
        }
        if write {
            for name in local.iter().filter(|name| !there.contains(name.as_str())) {
                give_media(&self.folder, library, name, report)?;
            }
        }
        Ok(())
    }

    /// Read one image from the folder and keep it if it matches its name.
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
        if name_for(&bytes).as_deref() != Some(entry.name.as_str()) {
            count_wait(round.strike(before, &path) < PATIENCE, report);
            return;
        }
        if library.add_media(&bytes).is_err() {
            report.skipped += 1;
        }
    }
}

/// Copy one of this library's images into the folder, if its file still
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
    if name_for(&bytes).as_deref() != Some(name) {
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
