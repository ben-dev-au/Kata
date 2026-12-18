// SPDX-License-Identifier: AGPL-3.0-or-later
//! Kata on the iPhone and Files: pick the sync folder, and keep access to
//! it through a security-scoped bookmark; and save a copy of an export
//! where the person chooses. Only Kata's Rust side calls this, never the
//! page, so no path or bookmark reaches the page. On other platforms it
//! registers nothing.

use std::path::PathBuf;

use serde::Deserialize;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::Runtime;

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_syncfolder);

/// A folder the person picked: a bookmark to keep, and where it is now.
#[derive(Debug, Clone, Deserialize)]
pub struct Picked {
    pub bookmark: Vec<u8>,
    pub path: PathBuf,
}

/// A kept bookmark made a folder again, with access held while Kata runs.
#[derive(Debug, Clone, Deserialize)]
pub struct Resolved {
    pub path: PathBuf,
    /// A new bookmark to keep, when the old one had gone stale.
    pub fresh: Option<Vec<u8>>,
}

/// What the picker gave back: a folder, or nothing when cancelled.
#[cfg(target_os = "ios")]
#[derive(Deserialize)]
#[serde(untagged)]
enum Picking {
    Picked(Picked),
    Cancelled {},
}

/// What Save to Files gave back: the name saved under, or nothing when
/// cancelled.
#[cfg(target_os = "ios")]
#[derive(Deserialize)]
#[serde(untagged)]
enum Saving {
    Saved { name: String },
    Cancelled {},
}

/// The plugin, kept in the app's state on the iPhone.
#[cfg(target_os = "ios")]
pub struct SyncFolder<R: Runtime>(tauri::plugin::PluginHandle<R>);

#[cfg(target_os = "ios")]
impl<R: Runtime> SyncFolder<R> {
    /// Shows Files' folder picker and waits; `None` when cancelled.
    ///
    /// # Errors
    /// The picker couldn't show, or access couldn't be kept.
    pub fn pick(&self) -> Result<Option<Picked>, String> {
        match self.0.run_mobile_plugin::<Picking>("pick", ()) {
            Ok(Picking::Picked(picked)) => Ok(Some(picked)),
            Ok(Picking::Cancelled {}) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The folder a kept bookmark names, with access held.
    ///
    /// # Errors
    /// The folder is gone, or the bookmark can't be read.
    pub fn resolve(&self, bookmark: &[u8]) -> Result<Resolved, String> {
        #[derive(serde::Serialize)]
        struct Args<'a> {
            bookmark: &'a [u8],
        }
        self.0.run_mobile_plugin("resolve", Args { bookmark }).map_err(|e| e.to_string())
    }

    /// Shows Files' Save to Files for a copy of the file at `path`, and
    /// waits; the name it was saved under, or `None` when cancelled.
    ///
    /// # Errors
    /// The picker couldn't show, or another is already open.
    pub fn export(&self, path: &std::path::Path) -> Result<Option<String>, String> {
        #[derive(serde::Serialize)]
        struct Args<'a> {
            path: &'a std::path::Path,
        }
        match self.0.run_mobile_plugin::<Saving>("export", Args { path }) {
            Ok(Saving::Saved { name }) => Ok(Some(name)),
            Ok(Saving::Cancelled {}) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The plugin; on the iPhone its handle is kept as `SyncFolder` state.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("syncfolder")
        .setup(|app, api| {
            #[cfg(target_os = "ios")]
            {
                use tauri::Manager as _;
                let handle = api.register_ios_plugin(init_plugin_syncfolder)?;
                app.manage(SyncFolder(handle));
            }
            #[cfg(not(target_os = "ios"))]
            let _ = (app, api);
            Ok(())
        })
        .build()
}
