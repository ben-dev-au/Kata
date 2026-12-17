// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connections, as kept in Kata's folder (`connections.json`): whether the
//! local server is on, its port, its key and the addresses that need none.
//! Readable only by you: the `kata` command reads the key from here.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file's name in Kata's folder.
pub const CONFIG_FILE: &str = "connections.json";

/// AnkiConnect's port, which its tools try first.
pub const DEFAULT_PORT: u16 = 8765;

/// Bytes in a key; written as twice as many hex digits.
const KEY_BYTES: usize = 32;

const HEX: &[u8; 16] = b"0123456789abcdef";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Whether the server listens.
    pub on: bool,
    pub port: u16,
    pub key: String,
    /// Addresses (an `Origin` such as `app://obsidian.md`) that may connect
    /// without the key.
    pub allowed: Vec<String>,
}

impl Config {
    /// Off, on AnkiConnect's port, with a fresh key and no address listed.
    ///
    /// # Errors
    /// When the system has no randomness to give.
    pub fn fresh() -> io::Result<Self> {
        Ok(Self { on: false, port: DEFAULT_PORT, key: new_key()?, allowed: Vec::new() })
    }

    /// The connections kept in `folder`; fresh ones (not saved) when none
    /// are kept.
    ///
    /// # Errors
    /// A file that can't be read, or doesn't hold connections.
    pub fn load(folder: &Path) -> io::Result<Self> {
        match fs::read(folder.join(CONFIG_FILE)) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::fresh(),
            Err(e) => Err(e),
        }
    }

    /// Keeps these connections in `folder`: written whole beside the file,
    /// readable only by you, then put in its place, so a crash never leaves
    /// half a file.
    ///
    /// # Errors
    /// When it can't be written.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let path = folder.join(CONFIG_FILE);
        let next = folder.join(format!("{CONFIG_FILE}.next"));
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&next)?;
        #[cfg(unix)]
        {
            // A file left by an earlier build may have been made wider.
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(&serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        file.sync_all()?;
        fs::rename(next, path)
    }
}

/// A new key: 32 random bytes in hex.
///
/// # Errors
/// When the system has no randomness to give.
pub fn new_key() -> io::Result<String> {
    let mut bytes = [0u8; KEY_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes
        .iter()
        .flat_map(|b| [char::from(HEX[usize::from(b >> 4)]), char::from(HEX[usize::from(b & 15)])])
        .collect())
}
