// SPDX-License-Identifier: AGPL-3.0-or-later
//! An opened package: entries are read by name or number, each through the
//! limits, and the bytes unpacked so far are counted across the whole file.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::unpack::{capped_copy, maybe_zstd};
use crate::{ImportError, Limits, PackageFiles};

/// However well an entry packs, it may always unpack to this much: a
/// small, sparse collection can pack tighter than the ratio allows.
const ALWAYS_ALLOWED: u64 = 1 << 20;

/// Entries that hold a file's data, never an attachment.
const DATA_FILES: [&str; 2] = ["data.json", "data.edn"];

impl PackageFiles {
    /// Opens the package at `path`; nothing is unpacked yet.
    ///
    /// # Errors
    ///
    /// [`ImportError::NotAPackage`] for a file that isn't a zip, and
    /// `TooLarge` for one over `limits.package_bytes`.
    pub fn open(path: &Path, limits: &Limits) -> Result<PackageFiles, ImportError> {
        let file = File::open(path)?;
        let package_len = file.metadata()?.len();
        if package_len > limits.package_bytes {
            return Err(ImportError::TooLarge { what: "over the file size Kata can read" });
        }
        let zip = zip::ZipArchive::new(file).map_err(|_| ImportError::NotAPackage)?;
        Ok(PackageFiles { zip, limits: *limits, package_len, unpacked: 0, by_name: false })
    }

    /// Opens a zip whose media are named entries, as Mochi's attachments
    /// are; the data files are never media.
    ///
    /// # Errors
    ///
    /// As [`PackageFiles::open`].
    pub fn open_attachments(path: &Path, limits: &Limits) -> Result<PackageFiles, ImportError> {
        Ok(PackageFiles { by_name: true, ..PackageFiles::open(path, limits)? })
    }

    /// Every entry's name and the size its header states (a guide only).
    pub(crate) fn entries(&mut self) -> Vec<(String, u64)> {
        (0..self.zip.len())
            .filter_map(|i| {
                self.zip.by_index_raw(i).ok().and_then(|e| Some((e.name().ok()?.to_string(), e.size())))
            })
            .collect()
    }

    /// The media file in entry `entry`, at most `max_bytes` once unpacked;
    /// `None` when the package has no such entry. An Anki package's are
    /// looked up by number only, so a name a note uses never picks one.
    ///
    /// # Errors
    ///
    /// `TooLarge` past `max_bytes` or the package's limits; `Damaged` when
    /// the entry can't be unpacked.
    pub fn media(&mut self, entry: &str, max_bytes: u64) -> Result<Option<Vec<u8>>, ImportError> {
        let allowed = if self.by_name { !DATA_FILES.contains(&entry) } else { is_entry_number(entry) };
        if !allowed {
            return Ok(None);
        }
        let mut out = Vec::new();
        Ok(self.unpack(entry, &mut out, max_bytes)?.map(|_| out))
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.zip.index_for_name(name).is_some()
    }

    /// Unpacks entry `name` into `out`, at most `max` bytes, within the
    /// ratio and the package's total. `None` when there is no such entry.
    pub(crate) fn unpack(
        &mut self,
        name: &str,
        out: &mut dyn Write,
        max: u64,
    ) -> Result<Option<u64>, ImportError> {
        let Some(index) = self.zip.index_for_name(name) else {
            return Ok(None);
        };
        let entry = self.zip.by_index(index).map_err(|e| ImportError::Damaged(e.to_string()))?;
        // The packed size is the header's word too, so it is held to the file's own length.
        let packed = entry.compressed_size().min(self.package_len).max(1);
        let by_ratio = packed.saturating_mul(self.limits.ratio).max(ALWAYS_ALLOWED);
        let left = self.limits.unpacked_bytes.saturating_sub(self.unpacked);
        let cap = by_ratio.min(left).min(max);
        let mut reader = maybe_zstd(entry)?;
        // An entry that fails part way still counts what it unpacked.
        Ok(Some(capped_copy(&mut reader, out, cap, &mut self.unpacked)?))
    }
}

/// A media entry's name: decimal digits, as both kinds of package number them.
pub(crate) fn is_entry_number(name: &str) -> bool {
    !name.is_empty() && name.len() <= 10 && name.bytes().all(|b| b.is_ascii_digit())
}
