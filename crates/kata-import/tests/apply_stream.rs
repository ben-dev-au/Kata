// SPDX-License-Identifier: AGPL-3.0-or-later
//! Importing 2 GB of images streams them: each is read, stored and let go
//! before the next. Its own binary, since the peak memory is the whole
//! process's. Run at the phase gate: it writes about 4 GB to a temporary
//! folder.

mod common;

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use kata_core::clock::ManualClock;
use kata_core::store::Library;
use kata_import::apply::apply;
use kata_import::plan::{self, Again};
use kata_import::{Limits, PackageFiles, anki};
use peak_alloc::PeakAlloc;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

const IMAGES: usize = 2_000;
const IMAGE_BYTES: usize = 1 << 20;
const NOW: i64 = 1_803_945_600_000;

/// A package of `IMAGES` notes, each showing its own 1 MB image, written
/// one entry at a time.
fn package(dir: &std::path::Path) -> std::path::PathBuf {
    let notes: Vec<(String, String)> = (1..=IMAGES)
        .map(|i| (format!("<img src=\"image{i}.png\"> image {i}"), format!("answer {i}")))
        .collect();
    let small = common::write(dir, "notes.apkg", &common::basic_package(&notes));
    let collection =
        common::entries(&small).into_iter().find(|(name, _)| name == "collection.anki2").unwrap().1;
    let path = dir.join("images.apkg");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("collection.anki2", stored).unwrap();
    zip.write_all(&collection).unwrap();
    let names: serde_json::Map<String, serde_json::Value> =
        (1..=IMAGES).map(|i| ((i - 1).to_string(), format!("image{i}.png").into())).collect();
    zip.start_file("media", stored).unwrap();
    zip.write_all(serde_json::Value::from(names).to_string().as_bytes()).unwrap();
    let mut image = vec![0_u8; IMAGE_BYTES];
    image[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    for i in 0..IMAGES {
        // Each its own bytes, so each is stored.
        image[8..16].copy_from_slice(&u64::try_from(i).unwrap().to_le_bytes());
        zip.start_file(i.to_string(), stored).unwrap();
        zip.write_all(&image).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
#[ignore = "writes about 4 GB; run at the phase gate"]
fn two_gigabytes_of_images_stream() {
    let dir = tempfile::tempdir().unwrap();
    let path = package(dir.path());
    let scratch = dir.path().join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let lib =
        Mutex::new(Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(NOW))).unwrap());

    let before = MEMORY.current_usage();
    MEMORY.reset_peak_usage();
    let package = anki::read(&path, &Limits::DEFAULT, &scratch).unwrap();
    let plan = plan::build(&package, &HashMap::new(), Again::Update, NOW);
    assert_eq!(plan.media.images as usize, IMAGES);
    let mut files = PackageFiles::open(&path, &Limits::DEFAULT).unwrap();
    let summary = apply(&plan, Some(&mut files), &lib, &|_| {}, &AtomicBool::new(false)).unwrap();
    let peak = MEMORY.peak_usage() - before;

    assert_eq!(summary.added as usize, IMAGES);
    assert!(summary.not_kept.is_empty(), "{:?}", &summary.not_kept[..summary.not_kept.len().min(3)]);
    assert_eq!(lib.lock().unwrap().media_names().unwrap().len(), IMAGES);
    assert!(peak < 300 << 20, "peak {} MB", peak >> 20);
    println!("2,000 images of 1 MB imported; peak memory {} MB", peak >> 20);
}
