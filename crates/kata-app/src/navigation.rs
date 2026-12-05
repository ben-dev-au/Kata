// SPDX-License-Identifier: AGPL-3.0-or-later
//! Keep the webview on Kata's own pages. A link in a card never loads a
//! site in Kata's window, whatever got past the sanitisers.

use tauri::Url;

/// Where the dev build's frontend is served (`tauri.conf.json`, `devUrl`).
const DEV_PORT: u16 = 1420;

/// Whether the window may load `url`: only the bundled frontend (served as
/// `tauri://localhost` on Apple platforms and Linux, and as
/// `http(s)://tauri.localhost` on Windows and Android), and the dev server in
/// dev builds.
#[must_use]
pub fn may_navigate(url: &Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost")) => true,
        ("http", Some("localhost")) => cfg!(debug_assertions) && url.port() == Some(DEV_PORT),
        _ => false,
    }
}

/// The plugin that applies [`may_navigate`] to every navigation.
#[must_use]
pub fn guard<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("navigation").on_navigation(|_, url| may_navigate(url)).build()
}
