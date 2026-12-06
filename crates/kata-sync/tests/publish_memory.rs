// SPDX-License-Identifier: AGPL-3.0-or-later
//! The memory publishing a large library takes. Events are written a run
//! at a time, so a round holds one file's worth however much history it
//! sends: a first sync into an empty folder, and an answer to a request
//! for many events (found by review: both held every event until the
//! last was read).
//!
//! One test, run alone in this binary, since the peak is the process's.

use std::path::Path;

use kata_core::clock::ManualClock;
use kata_core::event::CardField;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_sync::folder::{Folder, LocalFolder};
use kata_sync::format::{self, Range, Wanted};
use kata_sync::transport::Thresholds;
use kata_sync::{FolderTransport, Transport};
use peak_alloc::PeakAlloc;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

const T0: i64 = 1_764_800_000_000;
/// Edits of 192 KB each (a field holds 256 KB at most): 96 MB of
/// history, twelve files' worth.
const EDITS: usize = 512;
const EDIT_BYTES: usize = 192 * 1024;
/// What a round may hold: a file being written (8 MB), its encoding, and
/// a few events besides.
const BOUND: usize = 40 * 1024 * 1024;

fn mb(bytes: usize) -> usize {
    bytes / (1024 * 1024)
}

/// The peak above what was in use before `f`.
fn peak_of(f: impl FnOnce()) -> usize {
    MEMORY.reset_peak_usage();
    let before = MEMORY.current_usage();
    f();
    MEMORY.peak_usage() - before
}

fn transport(root: &Path, clock: &ManualClock) -> FolderTransport<LocalFolder> {
    FolderTransport::new(LocalFolder::new(root.to_path_buf()), Box::new(clock.clone()))
        .with_thresholds(Thresholds { segments: usize::MAX, small_archives: usize::MAX })
}

#[test]
fn publishing_holds_a_file_s_worth_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Kata");
    let clock = ManualClock::new(T0);
    let mut a = Library::open(&dir.path().join("a.kata"), Box::new(clock.clone())).unwrap();
    let deck = a.create_deck("Deck", None).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: "Q".into(),
        back: "A".into(),
        extra: String::new(),
        tags: vec![],
    };
    let card = a.add_cards(deck, vec![card]).unwrap()[0];
    for n in 0..EDITS {
        let back = char::from(b'a' + u8::try_from(n % 26).unwrap()).to_string().repeat(EDIT_BYTES);
        a.edit_card(card, vec![CardField::Back(back)]).unwrap();
    }

    // A first sync into an empty folder.
    let mut sync = transport(&root, &clock);
    let mut report = None;
    let published = peak_of(|| report = Some(sync.sync(&mut a).unwrap()));
    let report = report.unwrap();
    assert!(report.published > EDITS as u64, "{report:?}");

    // An answer to a request for all of them, as their writer.
    let range = Range { writer: a.device(), first: 1, last: report.published };
    let wanted = Wanted { range, attempt: 0, asked: T0 };
    let asker = kata_core::ids::DeviceId::random();
    LocalFolder::new(root.clone())
        .create(&format::wanted_path(asker, &wanted), &format::encode_wanted())
        .unwrap();
    // A round writes a few answers; the rest follow in the next rounds.
    let mut sent = 0;
    let answered = peak_of(|| {
        for _ in 0..10 {
            sent += sync.sync(&mut a).unwrap().published;
            if sent >= range.count() {
                break;
            }
        }
    });
    assert_eq!(sent, range.count(), "answered in full");

    println!(
        "history {} MB; peaks: published {} MB, answered {} MB",
        mb(EDITS * EDIT_BYTES),
        mb(published),
        mb(answered)
    );
    for (what, peak) in [("published", published), ("answered", answered)] {
        assert!(peak <= BOUND, "{what}: {} MB for {} MB of history", mb(peak), mb(EDITS * EDIT_BYTES));
    }
}
