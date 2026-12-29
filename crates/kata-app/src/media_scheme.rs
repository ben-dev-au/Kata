// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `kata-media` scheme: the webview's only way to the library's images.
//! It answers for a stored image's exact file name and nothing else, so no
//! address a card holds can reach any other file.

use std::path::PathBuf;
use std::sync::Arc;

use kata_core::store::media::is_image_name;
use kata_core::svg;
use tauri::Manager;
use tauri::http::{Response, StatusCode, header};

use crate::import_session::Imports;
use crate::state::Shared;

/// The scheme's name. The webview reaches it as `kata-media://localhost/<name>`,
/// or `http://kata-media.localhost/<name>` where the system has no custom
/// schemes (Windows, Android).
pub const SCHEME: &str = "kata-media";

/// The response to a request for `path`, the address's path (`/<name>`).
/// `before` finds a picture of a file being imported, by the name it would
/// be kept under, for one the library doesn't hold.
#[must_use]
pub fn respond(
    shared: &Shared,
    before: impl FnOnce(&str) -> Option<PathBuf>,
    path: &str,
) -> Response<Vec<u8>> {
    let Some(name) = path.strip_prefix('/').filter(|name| is_image_name(name)) else {
        return not_found();
    };
    // Find the file with the library held; read it without.
    let kept = shared.with(|lib| Ok(lib.media_path(name))).ok().flatten();
    let Some(file) = kept.or_else(|| before(name)) else {
        return not_found();
    };
    let Ok(bytes) = std::fs::read(file) else {
        return not_found();
    };
    let kind = match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => return drawing(&bytes),
        _ => "image/webp",
    };
    Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        // Named by its content, so a name never shows other bytes.
        .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
        .body(bytes)
        .unwrap_or_else(|_| not_found())
}

/// An SVG, cleaned again: another device may have sent one that wasn't. The
/// page's own rules for images run nothing in it either, and should it ever
/// be opened as a page, its policy allows nothing but its own styles and
/// photos.
fn drawing(bytes: &[u8]) -> Response<Vec<u8>> {
    let Some(cleaned) = svg::clean(bytes) else { return not_found() };
    Response::builder()
        .header(header::CONTENT_TYPE, "image/svg+xml")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox",
        )
        // Asked for afresh, so a stricter cleaner covers it at once.
        .header(header::CACHE_CONTROL, "no-store")
        .body(cleaned)
        .unwrap_or_else(|_| not_found())
}

fn not_found() -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}

/// Serve the scheme for `builder`'s app, off the main thread: a request
/// made while the library is still opening waits for it.
#[must_use]
pub fn register<R: tauri::Runtime>(builder: tauri::Builder<R>, shared: &Arc<Shared>) -> tauri::Builder<R> {
    let shared = Arc::clone(shared);
    builder.register_asynchronous_uri_scheme_protocol(SCHEME, move |context, request, responder| {
        let shared = Arc::clone(&shared);
        let imports = context.app_handle().try_state::<Arc<Imports>>().map(|i| Arc::clone(&i));
        let path = request.uri().path().to_owned();
        std::thread::spawn(move || {
            let before = |name: &str| imports.and_then(|imports| imports.picture(name));
            responder.respond(respond(&shared, before, &path));
        });
    })
}
