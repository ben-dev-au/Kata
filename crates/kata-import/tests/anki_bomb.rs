// SPDX-License-Identifier: AGPL-3.0-or-later
//! A zstd bomb: 4 GB of zeros packed into about 128 KB. One test, alone
//! in this binary, since the peak memory is the whole process's.

mod common;

use common::{Entry, write, zeros_zstd, zip};
use kata_import::{ImportError, Limits, anki};
use peak_alloc::PeakAlloc;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

#[test]
fn a_zstd_bomb_is_refused_without_filling_memory() {
    let bomb = zip(&[Entry::stored("collection.anki21b", zeros_zstd(4 << 30, None))]);
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "bomb.apkg", &bomb);
    drop(bomb);
    let scratch = dir.path().join("scratch");
    std::fs::create_dir(&scratch).unwrap();

    MEMORY.reset_peak_usage();
    let before = MEMORY.current_usage();
    let err = anki::read(&path, &Limits::DEFAULT, &scratch).unwrap_err();
    let peak = MEMORY.peak_usage() - before;

    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
    assert!(peak < 64 << 20, "peak {} MB", peak >> 20);
    // What was written stopped at the cap: 100 times the packed size.
    let written = std::fs::metadata(scratch.join("collection.sqlite")).map_or(0, |m| m.len());
    assert!(written <= 100 * 200 * 1024, "{written} bytes written");
}
