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

/// Bytes read to tell whether a file may be an image.
const SNIFF_BYTES: usize = 4096;

pub(super) fn store(ctx: &Ctx<'_>, params: &Value) -> Result<Value, String> {
    let name = params.get("filename").and_then(Value::as_str).filter(|n| !n.trim().is_empty());
    let name = name.ok_or("storeMediaFile needs a `filename`.")?;
    match keep(ctx, name, params) {
        Ok(Some(link)) => ctx.door.names().remember(name, link),
        Ok(None) => ctx.door.names().forget(name),
        Err(why) => {
            ctx.door.names().forget(name);
            return Err(why);
        }
    }
    Ok(Value::from(name))
}

/// The link the image sent as `name` is kept under, or `None` for one not
/// kept.
fn keep(ctx: &Ctx<'_>, name: &str, params: &Value) -> Result<Option<String>, String> {
    let bytes = if let Some(data) = params.get("data").and_then(Value::as_str) {
        crate::base64::decode(data).ok_or("`data` isn't base64.")?
    } else if let Some(path) = params.get("path").and_then(Value::as_str) {
        if !ctx.reads_paths {
            return Err("Kata reads files by path only for apps holding the key, not for a web page: send the image's bytes as data.".into());
        }
        let Some(bytes) = read_image(Path::new(path))? else { return Ok(None) };
        bytes
    } else if params.get("url").is_some() {
        return Err("Kata doesn't fetch files from the web: send the image's bytes as data.".into());
    } else {
        return Err("storeMediaFile needs `data` or a `path`.".into());
    };
    if !is_kept(&bytes) {
        return Ok(None);
    }
    match ctx.call(Request::AddMedia { name: name.to_owned(), bytes })? {
        Response::Media { link } => Ok(Some(link)),
        _ => Err("Kata gave an answer it shouldn't have.".into()),
    }
}

/// Whether a file starting with `head` may be an SVG whose first element
/// comes later: any amount of space and comments may come before it.
fn may_be_a_drawing(head: &[u8]) -> bool {
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    matches!(head.trim_ascii_start().first(), None | Some(b'<'))
}

/// The image at `path`, or `None` for a file that isn't one (read no further
/// than it takes to tell).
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
    if ImageKind::of(&head).is_none() && !may_be_a_drawing(&head) {
        return Ok(None);
    }
    let mut bytes = head;
    // One byte past the limit, so an image too large is told apart.
    file.take((MEDIA_BYTES + 1 - bytes.len()) as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if ImageKind::of(&bytes).is_none() {
        return Ok(None);
    }
    if bytes.len() > MEDIA_BYTES {
        return Err(crate::request::ApiError::TooLarge { field: crate::FieldName::Image }.to_string());
    }
    Ok(Some(bytes))
}
