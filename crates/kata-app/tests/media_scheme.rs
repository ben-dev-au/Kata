// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `kata-media` scheme serves the library's own images and nothing else.

use std::sync::Arc;

use kata_app::media_scheme::respond;
use kata_app::state::{Shared, open_library};

/// The smallest valid PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
    0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

#[test]
fn the_scheme_serves_only_named_media() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open_library(&dir.path().join("library.kata")).unwrap();
    let stored = lib.add_media(PNG).unwrap();
    let name = stored.strip_prefix("media/").unwrap().to_owned();
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(lib));

    let found = respond(&shared, |_| None, &format!("/{name}"));
    assert_eq!(found.status(), 200);
    assert_eq!(found.body(), PNG);
    assert_eq!(found.headers()["content-type"], "image/png");
    assert_eq!(found.headers()["x-content-type-options"], "nosniff");

    let hex = name.strip_suffix(".png").unwrap();
    for path in [
        "/../library.kata".to_owned(),
        "/library.kata".to_owned(),
        format!("/..%2F{name}"),
        format!("/media%2F{name}"),
        format!("/{}.png", hex.to_uppercase()),
        format!("/{name}?x=1"),
        format!("//{name}"),
        format!("/{}.png", "0".repeat(64)),
        "/".to_owned(),
        String::new(),
    ] {
        let response = respond(&shared, |_| None, &path);
        assert_eq!(response.status(), 404, "{path}");
        assert!(response.body().is_empty(), "{path}");
    }
}

/// A drawing another device sent may hold anything: it is kept under the
/// name its bytes give, and shown cleaned.
#[test]
fn a_drawing_is_cleaned_each_time_it_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open_library(&dir.path().join("library.kata")).unwrap();
    let sent =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"><script>x</script><rect/></svg>";
    let broken = b"<svg><g></svg>";
    let names = [&sent[..], broken].map(|bytes| {
        let name = kata_core::store::media::name_for(bytes).unwrap();
        lib.add_stored(&name, bytes).unwrap();
        name
    });
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(lib));
    let shown = respond(&shared, |_| None, &format!("/{}", names[0]));
    assert_eq!(shown.status(), 200);
    assert_eq!(shown.headers()["content-type"], "image/svg+xml");
    assert_eq!(shown.headers()["cache-control"], "no-store");
    let policy = shown.headers()["content-security-policy"].to_str().unwrap();
    assert!(policy.starts_with("default-src 'none'") && policy.ends_with("sandbox"), "{policy}");
    assert_eq!(shown.body(), b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>");
    assert_eq!(respond(&shared, |_| None, &format!("/{}", names[1])).status(), 404);
}

/// A field kept as a text file is read only as plain text, through its own
/// command; the scheme never serves it, as an image or otherwise.
#[test]
fn the_scheme_never_serves_a_text_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open_library(&dir.path().join("library.kata")).unwrap();
    let stored = lib.add_text("<script>made-up words</script>").unwrap();
    let name = stored.strip_prefix("media/").unwrap().to_owned();
    assert!(lib.media_path(&name).is_some(), "it is stored");
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Ok(lib));
    let response = respond(&shared, |_| None, &format!("/{name}"));
    assert_eq!(response.status(), 404);
    assert_eq!(response.body(), &Vec::<u8>::new());
}
