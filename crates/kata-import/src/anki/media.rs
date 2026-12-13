// SPDX-License-Identifier: AGPL-3.0-or-later
//! The media list: each file's name, as notes use it, and the numbered
//! entry that holds it. Modern lists are zstd-packed protocol buffers
//! (one message per file: name, size); legacy ones are JSON objects from
//! entry number to name. A name is only ever a key here, never a path.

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
    if bytes.first() == Some(&b'{') {
        let map: BTreeMap<String, serde_json::Value> = serde_json::from_slice(&bytes)
            .map_err(|e| ImportError::Damaged(format!("the media list: {e}")))?;
        for (entry, name) in map {
            let Some(name) = name.as_str() else { continue };
            if !is_entry_number(&entry) || name.is_empty() {
                continue;
            }
            let size = files
                .zip
                .index_for_name(&entry)
                .and_then(|i| files.zip.by_index(i).ok())
                .map_or(0, |f| f.size());
            out.entry(name.to_string()).or_insert(MediaEntry { entry, size });
        }
        return Ok(out);
    }
    let fields = proto::fields(&bytes).ok_or_else(|| ImportError::Damaged("the media list".into()))?;
    let mut number = 0u64;
    for (field, value) in fields {
        let (1, Value::Bytes(file)) = (field, value) else { continue };
        let name = proto::text(file, 1);
        if !name.is_empty() {
            out.entry(name).or_insert(MediaEntry { entry: number.to_string(), size: proto::number(file, 2) });
        }
        number += 1;
    }
    Ok(out)
}
