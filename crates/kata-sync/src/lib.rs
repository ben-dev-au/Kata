// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync through a folder that a cloud provider keeps in step between
//! devices (iCloud Drive, Dropbox, any synced folder).

pub mod backup;
pub mod folder;
pub mod format;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod icloud;
pub mod transport;

pub use transport::{FolderTransport, RoundProgress, SyncError, SyncReport, Transport};
