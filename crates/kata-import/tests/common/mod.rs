// SPDX-License-Identifier: AGPL-3.0-or-later
//! Made-up packages for the readers' tests: a small zip writer that can
//! state any sizes it likes, and zstd frames of repeated bytes.

#![allow(dead_code)]
// Made-up packages are small; zip headers hold 16- and 32-bit sizes.
#![allow(clippy::cast_possible_truncation)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// Every entry of a package, by name, unpacked by the zip layer only.
pub fn entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

pub enum Method {
    Stored,
    Deflated,
}

pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    pub method: Method,
    /// The unpacked size the headers state; the true size when `None`.
    pub says: Option<u32>,
}

impl Entry {
    pub fn stored(name: &str, data: Vec<u8>) -> Entry {
        Entry { name: name.to_string(), data, method: Method::Stored, says: None }
    }
    pub fn deflated(name: &str, data: Vec<u8>) -> Entry {
        Entry { name: name.to_string(), data, method: Method::Deflated, says: None }
    }
}

/// A zip file of `entries`, written by hand so a test can make its headers lie.
pub fn zip(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let (method, packed): (u16, Vec<u8>) = match e.method {
            Method::Stored => (0, e.data.clone()),
            Method::Deflated => {
                let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
                z.write_all(&e.data).unwrap();
                (8, z.finish().unwrap())
            }
        };
        let crc = crc32fast::hash(&e.data);
        let size = e.says.unwrap_or(e.data.len() as u32);
        let offset = out.len() as u32;
        let name = e.name.as_bytes();
        let fixed = |sig: u32, v: &mut Vec<u8>| {
            v.extend(sig.to_le_bytes());
            if sig == 0x0201_4b50 {
                v.extend(20u16.to_le_bytes()); // made by
            }
            v.extend(20u16.to_le_bytes()); // needed to extract
            v.extend(0u16.to_le_bytes()); // flags
            v.extend(method.to_le_bytes());
            v.extend(0u32.to_le_bytes()); // time and date
            v.extend(crc.to_le_bytes());
            v.extend((packed.len() as u32).to_le_bytes());
            v.extend(size.to_le_bytes());
            v.extend((name.len() as u16).to_le_bytes());
            v.extend(0u16.to_le_bytes()); // extra
        };
        fixed(0x0403_4b50, &mut out);
        out.extend(name);
        out.extend(&packed);
        fixed(0x0201_4b50, &mut central);
        central.extend(0u16.to_le_bytes()); // comment
        central.extend(0u16.to_le_bytes()); // disk
        central.extend(0u16.to_le_bytes()); // internal attributes
        central.extend(0u32.to_le_bytes()); // external attributes
        central.extend(offset.to_le_bytes());
        central.extend(name);
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// One zstd frame that unpacks to `total` zero bytes, in 128 KB blocks of
/// one repeated byte each: 4 GB packs into about 128 KB. `says` puts a
/// content size in the frame's header, true or not.
pub fn zeros_zstd(total: u64, says: Option<u64>) -> Vec<u8> {
    const BLOCK: u64 = 128 * 1024;
    let mut out = vec![0x28, 0xb5, 0x2f, 0xfd];
    match says {
        // Window of 128 KB (exponent 7), no content size.
        None => out.extend([0x00, 0x38]),
        // An 8-byte content size, with a window descriptor.
        Some(n) => {
            out.extend([0xc0, 0x38]);
            out.extend(n.to_le_bytes());
        }
    }
    let mut left = total;
    while left > 0 {
        let size = left.min(BLOCK);
        left -= size;
        let last = u32::from(left == 0);
        let header = ((size as u32) << 3) | (1 << 1) | last;
        out.extend(&header.to_le_bytes()[..3]);
        out.push(0);
    }
    out
}

pub fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}
