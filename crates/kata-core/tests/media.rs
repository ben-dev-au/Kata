// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images stored once beside the library, named by their content.

mod common;

use std::path::Path;

use common::T0;
use kata_core::CoreError;
use kata_core::clock::ManualClock;
use kata_core::store::{Library, MEDIA_BYTES};

/// The smallest valid PNG: a 1 by 1 transparent pixel.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
    0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn open(dir: &Path) -> Library {
    Library::open(&dir.join("library.kata"), Box::new(ManualClock::new(T0))).unwrap()
}

/// A stored path's extension, exactly as written (always lower case).
fn extension(path: &str) -> &str {
    Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("")
}

fn jpeg() -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00];
    bytes.extend_from_slice(b"made-up picture");
    bytes
}

/// Once the image has its real name it is kept, so a folder that can't be
/// synced afterwards (Windows can't sync a folder at all) doesn't turn the
/// add into a failure. Here the folder can be written into but not read.
#[cfg(unix)]
#[test]
fn an_image_kept_is_not_a_failure_when_its_folder_cant_be_synced() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    lib.add_media(PNG).unwrap();
    let media = dir.path().join("media");
    std::fs::set_permissions(&media, std::fs::Permissions::from_mode(0o300)).unwrap();
    let added = lib.add_media(&jpeg());
    std::fs::set_permissions(&media, std::fs::Permissions::from_mode(0o700)).unwrap();
    let name = added.unwrap();
    assert_eq!(std::fs::read(dir.path().join(&name)).unwrap(), jpeg());
}

#[test]
fn an_image_is_stored_by_its_content() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    let name = lib.add_media(PNG).unwrap();
    // `media/` then 64 hex digits of the SHA-256 and the type's extension.
    let hex = name.strip_prefix("media/").unwrap().strip_suffix(".png").unwrap();
    assert_eq!(hex.len(), 64);
    assert!(hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')), "{hex}");
    let file = name.strip_prefix("media/").unwrap();
    let path = lib.media_path(file).unwrap();
    assert_eq!(path, dir.path().join("media").join(file));
    assert_eq!(std::fs::read(path).unwrap(), PNG);
    assert_eq!(lib.media_names().unwrap(), vec![file.to_owned()]);
}

#[test]
fn the_same_image_twice_is_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    let first = lib.add_media(PNG).unwrap();
    let path = dir.path().join(&first);
    let written = std::fs::metadata(&path).unwrap().modified().unwrap();
    let second = lib.add_media(PNG).unwrap();
    assert_eq!(first, second);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), written, "not written again");
    let other = lib.add_media(&jpeg()).unwrap();
    assert_eq!(extension(&other), "jpg");
    assert_eq!(lib.media_names().unwrap().len(), 2);
}

#[test]
fn the_type_comes_from_the_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    // A PNG is a PNG whatever it was called; the name was never given.
    assert_eq!(extension(&lib.add_media(PNG).unwrap()), "png");
    let gif = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec();
    assert_eq!(extension(&lib.add_media(&gif).unwrap()), "gif");
    let mut webp = b"RIFF\x1a\x00\x00\x00WEBPVP8L".to_vec();
    webp.extend_from_slice(&[0; 12]);
    assert_eq!(extension(&lib.add_media(&webp).unwrap()), "webp");
    let refused = [
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><g></svg>".to_vec(),
        b"<html><svg></svg></html>".to_vec(),
        b"just some text, renamed .png".to_vec(),
        b"RIFF\x1a\x00\x00\x00WAVEfmt ".to_vec(),
        Vec::new(),
    ];
    for bytes in refused {
        assert!(matches!(lib.add_media(&bytes), Err(CoreError::InvalidInput(_))), "{bytes:?}");
    }
    assert_eq!(lib.media_names().unwrap().len(), 3);
}

#[test]
fn a_drawing_is_kept_without_its_scripts_and_named_by_what_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    let svg =
        |inside: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{inside}<rect x=\"1\"/></svg>");
    let stored = lib.add_media(svg("<script>alert(1)</script>").as_bytes()).unwrap();
    assert_eq!(extension(&stored), "svg");
    let name = stored.strip_prefix("media/").unwrap();
    let kept = std::fs::read(lib.media_path(name).unwrap()).unwrap();
    assert_eq!(kept, svg("").as_bytes());
    assert_eq!(lib.add_media(svg("").as_bytes()).unwrap(), stored, "the same drawing is the same file");
    assert!(kata_core::store::media::holds(name, &kept), "another device takes it");
    // Under the limit as given and past it once written anew.
    let long = svg(&format!("<text>{}</text>", ">".repeat(MEDIA_BYTES / 2)));
    assert!(matches!(lib.add_media(long.as_bytes()), Err(CoreError::FieldTooLarge { .. })));
}

#[test]
fn twenty_megabytes_and_one_byte_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    let mut bytes = PNG.to_vec();
    bytes.resize(MEDIA_BYTES, 0);
    assert!(lib.add_media(&bytes).is_ok(), "exactly the limit is kept");
    bytes.push(0);
    assert!(matches!(lib.add_media(&bytes), Err(CoreError::FieldTooLarge { limit }) if limit == MEDIA_BYTES));
}

#[test]
fn a_name_outside_the_pattern_is_never_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    let name = lib.add_media(PNG).unwrap();
    let file = name.strip_prefix("media/").unwrap().to_owned();
    let hex = file.strip_suffix(".png").unwrap();
    std::fs::write(dir.path().join("x.png"), PNG).unwrap();
    for bad in [
        "../x.png".to_owned(),
        "../library.kata".to_owned(),
        hex.to_uppercase() + ".png",
        format!("{hex}.PNG"),
        format!("{file}/.."),
        format!("{hex}.bmp"),
        format!("{}.png", &hex[1..]),
        format!("media/{file}"),
        String::new(),
    ] {
        assert_eq!(lib.media_path(&bad), None, "{bad}");
    }
    // A good name that isn't stored isn't a path either.
    assert_eq!(lib.media_path(&format!("{}.png", "0".repeat(64))), None);
}

#[test]
fn a_crash_mid_write_leaves_no_half_file() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut lib = open(dir.path());
        lib.add_media(PNG).unwrap();
    }
    // A write cut short: its temporary file is all that is left.
    let half = dir.path().join("media").join(format!(".{}.jpg.tmp", "a".repeat(64)));
    std::fs::write(&half, &jpeg()[..4]).unwrap();
    let lib = open(dir.path());
    assert_eq!(lib.media_names().unwrap().len(), 1, "the half file is never a name");
    assert!(!half.exists(), "tidied on open");
}

#[test]
fn a_library_in_memory_keeps_no_media() {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    assert!(matches!(lib.add_media(PNG), Err(CoreError::InvalidInput(_))));
    assert_eq!(lib.media_names().unwrap(), Vec::<String>::new());
}

/// The webview checks names with its own pattern; both read one list.
#[test]
fn the_core_and_the_webview_agree_on_names() {
    let list: serde_json::Value =
        serde_json::from_str(include_str!("../../../app/src/card/media-names.json")).unwrap();
    for name in list["names"].as_array().unwrap() {
        assert!(kata_core::store::media::is_media_name(name.as_str().unwrap()), "{name}");
    }
    for name in list["notNames"].as_array().unwrap() {
        assert!(!kata_core::store::media::is_media_name(name.as_str().unwrap()), "{name}");
    }
}

#[test]
fn a_long_field_is_kept_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    // 300 KB, past a field's 256 KB, with characters of every width.
    let text: String = "line é 字 🦀\n".repeat(300 * 1024 / 16);
    let name = lib.add_text(&text).unwrap();
    assert_eq!(extension(&name), "txt");
    let file = name.strip_prefix("media/").unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join(&name)).unwrap(), text, "kept whole");
    assert_eq!(lib.add_text(&text).unwrap(), name, "the same text, the same name");
    assert!(lib.media_names().unwrap().contains(&file.to_owned()));
    assert!(kata_core::store::media::holds(file, text.as_bytes()));
    assert!(!kata_core::store::media::is_image_name(file), "never served as an image");
    let over = "x".repeat(MEDIA_BYTES + 1);
    assert!(matches!(lib.add_text(&over), Err(CoreError::FieldTooLarge { limit }) if limit == MEDIA_BYTES));
}

#[test]
fn a_name_is_checked_by_its_own_kind() {
    use kata_core::store::media::{holds, name_for};
    // Text that starts as a GIF does is still text when named as text.
    let text = b"GIF89a, then plain words";
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open(dir.path());
    let name = lib.add_text(std::str::from_utf8(text).unwrap()).unwrap();
    let file = name.strip_prefix("media/").unwrap();
    assert!(holds(file, text));
    let png = name_for(PNG).unwrap();
    assert!(holds(&png, PNG));
    assert!(!holds(&png.replace(".png", ".txt"), PNG), "bytes that aren't UTF-8 are never text");
    assert!(!holds(&png, text));
}
