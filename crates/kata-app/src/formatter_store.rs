// SPDX-License-Identifier: AGPL-3.0-or-later
//! Formatters downloaded once, kept in the app's data folder. Only the exact
//! pinned file is kept, and it is checked again each time it is read, so a
//! file changed on disk is never run.

use std::path::Path;

use sha2::{Digest, Sha256};

/// One downloadable file: its name, with its version, and its SHA-256.
#[derive(Debug, Clone, Copy)]
pub struct Pinned {
    pub file: &'static str,
    /// Lower-case hex.
    pub sha256: &'static str,
}

/// clang-format, for C, C++ and Java (decision 54), as `@wasm-fmt/clang-format` publishes it.
pub const CLANG_FORMAT: Pinned = Pinned {
    file: "clang-format-23.1.6.wasm",
    sha256: "a2b6132d30d6e64f12a1a84955a43190a51ce27d22d16ec5d9646a08b8b93de6",
};

/// Why a file wasn't kept.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not the pinned file.
    NotPinned,
    Disk(String),
}

/// `bytes`' SHA-256, as lower-case hex.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    Sha256::digest(bytes).iter().fold(String::with_capacity(64), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    })
}

/// Keep `bytes` in `dir` as `pin`'s file, if they are exactly it.
///
/// # Errors
/// `NotPinned` for any other bytes, nothing written; `Disk` if it can't be written.
pub fn keep(dir: &Path, pin: &Pinned, bytes: &[u8]) -> Result<(), Refused> {
    if sha256_hex(bytes) != pin.sha256 {
        return Err(Refused::NotPinned);
    }
    let disk = |e: std::io::Error| Refused::Disk(e.to_string());
    std::fs::create_dir_all(dir).map_err(disk)?;
    // Written whole, then named: a reader never sees half a file.
    let part = dir.join(format!("{}.part", pin.file));
    std::fs::write(&part, bytes).map_err(disk)?;
    std::fs::rename(&part, dir.join(pin.file)).map_err(disk)
}

/// `pin`'s file from `dir`, if it is there and still exactly it.
#[must_use]
pub fn read(dir: &Path, pin: &Pinned) -> Option<Vec<u8>> {
    let bytes = std::fs::read(dir.join(pin.file)).ok()?;
    (sha256_hex(&bytes) == pin.sha256).then_some(bytes)
}
