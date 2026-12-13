// SPDX-License-Identifier: AGPL-3.0-or-later
//! How much of an untrusted file Kata will read. Each limit is checked as
//! bytes are read or rows are counted, never taken from a header.

/// Limits on one import. `Limits::DEFAULT` is what the app uses; tests lower them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The file itself.
    pub package_bytes: u64,
    /// Everything unpacked from it, in all.
    pub unpacked_bytes: u64,
    /// How many times its packed size one entry may unpack to.
    pub ratio: u64,
    pub notes: u32,
    pub cards: u32,
    pub reviews: u32,
    /// The notes' text, in all.
    pub text_bytes: u64,
    /// One note's fields; a larger note is skipped and listed.
    pub field_bytes: u64,
    /// The longest any one query may run.
    pub seconds: u32,
}

const GB: u64 = 1 << 30;

impl Limits {
    pub const DEFAULT: Limits = Limits {
        package_bytes: 4 * GB,
        unpacked_bytes: 8 * GB,
        ratio: 100,
        notes: 1_000_000,
        cards: 10_000_000,
        reviews: 10_000_000,
        text_bytes: GB,
        field_bytes: 20 << 20,
        seconds: 60,
    };
}
