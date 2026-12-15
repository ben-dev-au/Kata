// SPDX-License-Identifier: AGPL-3.0-or-later
//! The media list: each file's name, as notes use it, and the numbered
//! entry that holds it. Modern lists are zstd-packed protocol buffers
//! (one message per file: name, size); legacy ones are JSON objects from
//! entry number to name. A name is only ever a key here, never a path,
//! and one whose entry the package lacks is left out, so it is missing.

use std::collections::BTreeMap;

use crate::files::is_entry_number;
use crate::proto::{self, Value};
use crate::{ImportError, MediaEntry, PackageFiles};

/// A media list larger than this is not a media list.
const MAX_LIST: u64 = 64 << 20;

pub(super) fn list(files: &mut PackageFiles) -> Result<BTreeMap<String, MediaEntry>, ImportError> {
    let mut bytes = Vec::new();
    if files.unpack("media", &mut bytes, MAX_LIST)?.is_none() {
        return Ok(BTreeMap::new());
    }
    let mut out = BTreeMap::new();
    if bytes.iter().find(|b| !b" \t\r\n".contains(*b)) == Some(&b'{') {
        let map: BTreeMap<String, serde_json::Value> = serde_json::from_slice(&bytes)
            .map_err(|e| ImportError::Damaged(format!("the media list: {e}")))?;
        for (entry, name) in map {
            let Some(name) = name.as_str() else { continue };
            if !is_entry_number(&entry) || name.is_empty() {
                continue;
            }
            let Some(size) =
                files.zip.index_for_name(&entry).map(|i| files.zip.by_index(i).map_or(0, |f| f.size()))
            else {
                continue;
            };
            out.entry(name.to_string()).or_insert(MediaEntry { entry, size });
        }
        return Ok(out);
    }
    let damaged = |_| ImportError::Damaged("the media list".into());
    // Each file's record is numbered by its place in the list, whether or not its entry is there.
    let mut number = 0u64;
    for field in proto::fields(&bytes) {
        let (1, Value::Bytes(file)) = field.map_err(damaged)? else { continue };
        let name = proto::text(file, 1).map_err(damaged)?;
        let size = proto::number(file, 2).map_err(damaged)?;
        let entry = number.to_string();
        number += 1;
        if !name.is_empty() && files.has(&entry) {
            out.entry(name).or_insert(MediaEntry { entry, size });
        }
    }
    Ok(out)
}
