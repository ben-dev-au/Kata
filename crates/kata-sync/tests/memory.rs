// SPDX-License-Identifier: AGPL-3.0-or-later
//! The memory a planted file can take. A line of empty tags decodes to
//! about 20 times its size, so a file must never be decoded whole: each
//! line is checked and dropped, and events are held a few at a time, when
//! read, applied, answered for, compacted or imported (found by review: 1.3 GB for a
//! 63 MB file of lines each under every per-line limit).
//!
//! One test, run alone in this binary, since the peak is the process's.

use std::fs;
use std::path::{Path, PathBuf};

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
const MINUTE_MS: i64 = 60_000;
/// Events of a million empty tags each: 3 MB a line, about 60 MB decoded.
const PLANTED: usize = 4;
const TAGS: usize = 1_000_000;
/// What a round may hold beyond the file's own bytes: a few events decoded.
const ALLOWANCE: usize = 100 * 1024 * 1024;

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

fn segment_file(root: &Path) -> PathBuf {
    let writer = fs::read_dir(root.join("log")).unwrap().flatten().next().unwrap().path();
    fs::read_dir(writer).unwrap().flatten().next().unwrap().path()
}

/// Rewrite the writer's one segment with each `["planted"]` tag list as a
/// million empty tags, its CRC put right, under the name of its new length.
fn plant(root: &Path) -> (Range, u64) {
    let path = segment_file(root);
    let text = fs::read_to_string(&path).unwrap();
    let (head, lines) = text.split_once('\n').unwrap();
    let many = format!("[{}\"\"]", "\"\",".repeat(TAGS - 1));
    let lines = lines.replace("[\"planted\"]", &many);
    let (before, after) = head.split_once("\"crc32\":").unwrap();
    let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
    let planted = format!("{before}\"crc32\":{}{after}\n{lines}", crc32fast::hash(lines.as_bytes()));
    let name = path.file_name().unwrap().to_str().unwrap();
    let mut parts = name.trim_end_matches(".jsonl").split('-');
    let (first, last) = (parts.next().unwrap().parse().unwrap(), parts.next().unwrap().parse().unwrap());
    let writer = path.parent().unwrap().file_name().unwrap().to_str().unwrap();
    let writer = kata_core::ids::DeviceId::from_uuid(uuid::Uuid::parse_str(writer).unwrap());
    let range = Range { writer, first, last };
    fs::remove_file(&path).unwrap();
    let len = planted.len() as u64;
    fs::write(root.join(format::segment_path(&range, len)), planted).unwrap();
    (range, len)
}

#[test]
fn a_planted_file_is_never_held_whole() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let clock = ManualClock::new(T0);
    // A writer with PLANTED edits setting the one tag "planted".
    let mut a = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    let deck = a.create_deck("Deck", None).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: "Q".into(),
        back: "A".into(),
        extra: String::new(),
        tags: vec![],
    };
    let card = a.add_cards(deck, vec![card]).unwrap()[0];
    // Alternate, since setting the tags a card already has changes nothing.
    for tag in ["planted", "other"].repeat(PLANTED) {
        a.edit_card(card, vec![CardField::Tags(vec![tag.into()])]).unwrap();
    }
    let mut writer = FolderTransport::new(LocalFolder::new(root.clone()), Box::new(clock.clone()));
    writer.sync(&mut a).unwrap();
    drop((a, writer));
    let (range, len) = plant(&root);
    let file = usize::try_from(len).unwrap();

    // Reading and applying it.
    let mut b = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    let mut sync = FolderTransport::new(LocalFolder::new(root.clone()), Box::new(clock.clone()))
        .with_thresholds(Thresholds { segments: usize::MAX, small_archives: usize::MAX });
    let read = peak_of(|| {
        sync.sync(&mut b).unwrap();
    });
    assert_eq!(
        b.events_between(range.writer, range.first, range.last, usize::MAX).unwrap().len() as u64,
        range.count(),
        "applied"
    );

    // Answering a request for its events, once the writer's wait is over.
    let wanted = Wanted { range, attempt: 0, asked: T0 };
    let asker = kata_core::ids::DeviceId::random();
    LocalFolder::new(root.clone())
        .create(&format::wanted_path(asker, &wanted), &format::encode_wanted())
        .unwrap();
    clock.set(T0 + 30 * MINUTE_MS);
    let mut report = None;
    let answered = peak_of(|| {
        report = Some(sync.sync(&mut b).unwrap());
    });
    // Every event asked for went out with its cover, so the peak is that
    // of a whole answer (found by review: an archive without its cover, or
    // one part only, passed).
    let report = report.unwrap();
    assert_eq!(report.published, range.count(), "answered in full: {report:?}");

    // Compacting it into an archive, with a segment of the reader's own.
    b.create_deck("Own", None).unwrap();
    let mut sync = FolderTransport::new(LocalFolder::new(root.clone()), Box::new(clock.clone()))
        .with_thresholds(Thresholds { segments: 0, small_archives: usize::MAX });
    // The pair stands a day, read back whole every round, before the
    // files it replaces go: that round is measured too.
    let compacted = peak_of(|| {
        sync.sync(&mut b).unwrap();
        sync.sync(&mut b).unwrap();
        clock.advance(24 * 60 * 60 * 1000);
        sync.sync(&mut b).unwrap();
    });
    // Restoring an export that holds them, as a backup in the folder would.
    let mut export = Vec::new();
    b.export(&mut export).unwrap();
    drop(b);
    let restored = dir.path().join("restored.kata");
    let imported = peak_of(|| {
        let lib = Library::import_export(&restored, Box::new(clock.clone()), &mut export.as_slice()).unwrap();
        drop(lib);
    });

    println!(
        "file {} MB; peaks: read {} MB, answered {} MB, compacted {} MB, imported {} MB",
        mb(file),
        mb(read),
        mb(answered),
        mb(compacted),
        mb(imported)
    );
    assert!(!root.join(format::segment_path(&range, len)).exists(), "compacted");
    for (what, peak) in
        [("read", read), ("answered", answered), ("compacted", compacted), ("imported", imported)]
    {
        assert!(peak <= 2 * file + ALLOWANCE, "{what}: {} MB for a {} MB file", mb(peak), mb(file));
    }
}
