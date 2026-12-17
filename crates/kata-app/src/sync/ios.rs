// SPDX-License-Identifier: AGPL-3.0-or-later
//! The iPhone's sync folder, through the syncfolder plugin: Files' picker,
//! and the kept bookmark made a folder again at launch. Rust reads and
//! writes the folder by its path, as on the Mac.

use std::io;

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_syncfolder::{Picked, SyncFolder};

use super::app::{Bookmarks, Resolved};

/// Bookmarks resolved by the plugin.
pub struct IosBookmarks<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Bookmarks for IosBookmarks<R> {
    fn resolve(&self, bookmark: &[u8]) -> io::Result<Resolved> {
        let resolved = self.0.state::<SyncFolder<R>>().resolve(bookmark).map_err(io::Error::other)?;
        Ok(Resolved { path: resolved.path, fresh: resolved.fresh })
    }
}

/// Files' folder picker; `None` when the person closes it.
///
/// # Errors
/// When it couldn't show, or the folder picked couldn't be kept as a
/// bookmark: said, not taken for the person closing it.
pub fn pick<R: Runtime>(app: &AppHandle<R>) -> io::Result<Option<Picked>> {
    app.state::<SyncFolder<R>>().pick().map_err(io::Error::other)
}
