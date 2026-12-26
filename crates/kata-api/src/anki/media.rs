// SPDX-License-Identifier: AGPL-3.0-or-later
//! `storeMediaFile`: images (PNG, JPEG, GIF, WebP, SVG, told by their bytes)
//! are kept and their name remembered for the fields that follow; sounds
//! and videos are accepted and not kept, as Kata keeps none. A `url` is
//! refused: Kata fetches nothing from the web.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use kata_core::store::media::is_kept;
use kata_core::store::{ImageKind, MEDIA_BYTES};
use serde_json::Value;

use super::envelope::Ctx;
use crate::request::{Request, Response};

/// Bytes read to tell whether a file is an image: enough for what may come
/// before an SVG's first element.
const SNIFF_BYTES: usize = 4096;

pub(super) fn store(ctx: &Ctx<'_>, params: &Value) -> Result<Value, String> {
    let name = params.get("filename").and_then(Value::as_str).filter(|n| !n.trim().is_empty());
    let name = name.ok_or("storeMediaFile needs a `filename`.")?;
    let bytes = if let Some(data) = params.get("data").and_then(Value::as_str) {
        crate::base64::decode(data).ok_or("`data` isn't base64.")?
    } else if let Some(path) = params.get("path").and_then(Value::as_str) {
        if !ctx.reads_paths {
            return Err("Kata reads files by path only for apps holding the key, not for a web page: send the image's bytes as data.".into());
        }
        match read_image(Path::new(path))? {
            Some(bytes) => bytes,
            None => return Ok(Value::from(name)),
        }
    } else if params.get("url").is_some() {
        return Err("Kata doesn't fetch files from the web: send the image's bytes as data.".into());
    } else {
        return Err("storeMediaFile needs `data` or a `path`.".into());
    };
    if is_kept(&bytes) {
        let Response::Media { link } = ctx.call(Request::AddMedia { name: name.to_owned(), bytes })? else {
            return Err("Kata gave an answer it shouldn't have.".into());
        };
        ctx.door.names().remember(name, link);
    }
    Ok(Value::from(name))
}

/// The image at `path`, or `None` for a file that isn't one (not read).
fn read_image(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if !path.is_absolute() {
        return Err("Kata needs the file's full path.".into());
    }
    // A pipe or a device would hold this request open waiting for bytes.
    let what = std::fs::metadata(path).map_err(|e| format!("Kata can't read that file: {e}."))?;
    if !what.is_file() {
        return Err("Kata can't read that: it isn't a file.".into());
    }
    let mut file = File::open(path).map_err(|e| format!("Kata can't read that file: {e}."))?;
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    (&mut file).take(SNIFF_BYTES as u64).read_to_end(&mut head).map_err(|e| e.to_string())?;
    if ImageKind::of(&head).is_none() {
        return Ok(None);
    }
    let mut bytes = head;
    // One byte past the limit, so an image too large is told apart.
    file.take((MEDIA_BYTES + 1 - bytes.len()) as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > MEDIA_BYTES {
        return Err(crate::request::ApiError::TooLarge { field: crate::FieldName::Image }.to_string());
    }
    Ok(Some(bytes))
}
