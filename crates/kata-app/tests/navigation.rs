// SPDX-License-Identifier: AGPL-3.0-or-later
//! The webview never leaves Kata's own pages: a card link that got past
//! both sanitisers and the frontend's guard still can't load a site.

use kata_app::navigation::may_navigate;
use tauri::Url;

fn may(url: &str) -> bool {
    may_navigate(&Url::parse(url).expect("a URL"))
}

#[test]
fn kata_pages_load() {
    assert!(may("tauri://localhost/"));
    assert!(may("tauri://localhost/index.html#x"));
    assert!(may("http://tauri.localhost/"));
    assert!(may("https://tauri.localhost/"));
}

#[test]
fn nothing_else_loads() {
    for url in [
        "https://example.com/",
        "http://example.com/",
        "tauri://example.com/",
        "https://tauri.localhost.example.com/",
        "https://localhost/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,x",
        "mailto:a@example.com",
        "http://localhost:4173/",
    ] {
        assert!(!may(url), "{url}");
    }
}

#[test]
fn the_dev_server_loads_only_in_dev_builds() {
    assert_eq!(may("http://localhost:1420/"), cfg!(debug_assertions));
}
