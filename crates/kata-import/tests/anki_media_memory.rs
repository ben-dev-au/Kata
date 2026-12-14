// SPDX-License-Identifier: AGPL-3.0-or-later
//! A modern media list of millions of tiny fields. One test, alone in this
//! binary, since the peak memory is the whole process's.

mod common;

use common::{basic_package, numbered, read_bytes, with_media_list};
use kata_import::Limits;
use peak_alloc::PeakAlloc;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

#[test]
fn a_media_list_of_many_tiny_fields_reads_in_bounded_memory() {
    // 8 MB of two-byte fields (field 2, the number 0), none of them a file.
    let size = 8 << 20;
    let list: Vec<u8> = [0x10, 0x00].into_iter().cycle().take(size).collect();
    let bytes = with_media_list(&basic_package(&numbered(1)), list, Vec::new());

    MEMORY.reset_peak_usage();
    let before = MEMORY.current_usage();
    let package = read_bytes(&bytes, &Limits::DEFAULT).unwrap();
    let peak = MEMORY.peak_usage() - before;

    assert!(package.media.is_empty());
    // The list itself, and little more beside it.
    assert!(peak < 4 * size, "peak {} MB for an {} MB list", peak >> 20, size >> 20);
}
