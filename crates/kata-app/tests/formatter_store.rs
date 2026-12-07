// SPDX-License-Identifier: AGPL-3.0-or-later
//! A downloaded formatter is kept only if it is exactly the pinned file, and
//! read back only while it still is.

use kata_app::formatter_store::{self, Pinned};

const FILE: &str = "made-up-1.0.wasm";

fn pin_for(bytes: &[u8]) -> String {
    formatter_store::sha256_hex(bytes)
}

#[test]
fn clang_is_kept_only_when_its_hash_matches() {
    let dir = tempfile::tempdir().unwrap();
    let hash = pin_for(b"formatter");
    let pin = Pinned { file: FILE, sha256: Box::leak(hash.into_boxed_str()) };
    // Nothing kept yet.
    assert_eq!(formatter_store::read(dir.path(), &pin), None);
    // A wrong file is refused and nothing is written.
    assert!(formatter_store::keep(dir.path(), &pin, b"something else").is_err());
    assert_eq!(std::fs::read_dir(dir.path()).map_or(0, Iterator::count), 0);
    // The right one is kept and read back.
    formatter_store::keep(dir.path(), &pin, b"formatter").unwrap();
    assert_eq!(formatter_store::read(dir.path(), &pin), Some(b"formatter".to_vec()));
    // Changed on disk since: no longer read.
    std::fs::write(dir.path().join(pin.file), b"tampered").unwrap();
    assert_eq!(formatter_store::read(dir.path(), &pin), None);
}

#[test]
fn the_pinned_clang_format_names_its_version() {
    assert!(formatter_store::CLANG_FORMAT.file.starts_with("clang-format-"));
    assert_eq!(formatter_store::CLANG_FORMAT.sha256.len(), 64);
    assert!(
        formatter_store::CLANG_FORMAT
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
}

#[test]
fn the_app_and_the_webview_pin_the_same_file() {
    let download = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../app/src/editor/formatters/download.ts"
    ))
    .unwrap_or_default();
    let pin = formatter_store::CLANG_FORMAT;
    assert!(download.contains(&format!("CLANG_SHA256 = \"{}\"", pin.sha256)), "hash differs");
    let version = pin.file.trim_start_matches("clang-format-").trim_end_matches(".wasm");
    assert!(
        download.contains(&format!("@wasm-fmt/clang-format@{version}/clang-format.wasm")),
        "version differs"
    );
}
