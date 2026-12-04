// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync format version 1: names, headers and validation.

use kata_core::clock::ManualClock;
use kata_core::event::Event;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::format::{
    self, Cover, FORMAT, FormatError, Range, decode_archive, decode_cover, decode_format, decode_segment,
    encode_archive, encode_format, encode_segment, parse_archive_name, parse_segment_name,
};
use proptest::prelude::*;
use uuid::Uuid;

const T0: i64 = 1_764_800_000_000;

/// A library holding a deck and `cards` made-up cards, and all its events.
fn library(cards: usize) -> (Library, Vec<Event>) {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let deck = lib.create_deck("Deck", None).unwrap();
    let new = (0..cards)
        .map(|i| NewCard {
            kind: CardKind::Basic,
            front: format!("Q {i}\nline two"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, new).unwrap();
    let events = lib.events_since(&VersionVector::default()).unwrap();
    (lib, events)
}

fn whole(lib: &Library, events: &[Event]) -> Range {
    Range { writer: lib.device(), first: 1, last: events.len() as u64 }
}

#[test]
fn segment_round_trip() {
    let (lib, events) = library(5);
    let range = whole(&lib, &events);
    let bytes = encode_segment(&range, &events);
    assert_eq!(decode_segment(&range, &bytes).unwrap(), events);
    let n = events.len();
    let writer = lib.device().to_string();
    assert_eq!(format::segment_path(&range), format!("log/{writer}/1-{n}.jsonl"));
    assert_eq!(parse_segment_name(&writer, &format!("1-{n}.jsonl")), Some(range));
}

#[test]
fn a_part_of_a_segment_is_valid() {
    let (lib, events) = library(5);
    let range = Range { writer: lib.device(), first: 2, last: 4 };
    let bytes = encode_segment(&range, &events[1..4]);
    assert_eq!(decode_segment(&range, &bytes).unwrap(), events[1..4]);
}

#[test]
fn truncated_file_is_invalid() {
    let (lib, events) = library(3);
    let range = whole(&lib, &events);
    let bytes = encode_segment(&range, &events);
    for end in 0..bytes.len() {
        assert!(
            matches!(decode_segment(&range, &bytes[..end]), Err(FormatError::Invalid(_))),
            "a file cut at byte {end} was taken as whole"
        );
    }
    let (other, more) = library(2);
    let mut all = events.clone();
    all.extend(more.clone());
    let cover = Cover { id: Uuid::new_v4(), ranges: vec![whole(&lib, &events), whole(&other, &more)] };
    let (archive, cover_bytes) = encode_archive(&cover, &all);
    for end in 0..archive.len() {
        assert!(decode_archive(&cover, &archive[..end]).is_err(), "an archive cut at byte {end} was taken");
    }
    for end in 0..cover_bytes.len() {
        assert!(decode_cover(&cover_bytes[..end]).is_err(), "a cover cut at byte {end} was taken");
    }
}

#[test]
fn wrong_count_is_invalid() {
    let (lib, events) = library(3);
    let range = whole(&lib, &events);
    let bytes = encode_segment(&range, &events);
    for claimed in [
        Range { last: range.last + 1, ..range },
        Range { last: range.last - 1, ..range },
        Range { first: 2, ..range },
    ] {
        assert!(matches!(decode_segment(&claimed, &bytes), Err(FormatError::Invalid(_))), "{claimed:?}");
    }
}

#[test]
fn events_from_another_writer_are_invalid() {
    let (lib, events) = library(2);
    let (other, theirs) = library(2);
    let claimed = Range { writer: lib.device(), first: 1, last: theirs.len() as u64 };
    let bytes = encode_segment(&claimed, &theirs);
    assert!(matches!(decode_segment(&claimed, &bytes), Err(FormatError::Invalid(_))));
    // An archive whose cover names one writer's events but holds another's.
    let cover = Cover { id: Uuid::new_v4(), ranges: vec![whole(&lib, &events)] };
    let (archive, _) =
        encode_archive(&Cover { ranges: vec![whole(&other, &theirs)], ..cover.clone() }, &theirs);
    assert!(decode_archive(&cover, &archive).is_err());
}

#[test]
fn archive_round_trip() {
    let (a, ours) = library(4);
    let (b, theirs) = library(2);
    let mut all = ours.clone();
    all.extend(theirs.clone());
    let cover = Cover { id: Uuid::new_v4(), ranges: vec![whole(&a, &ours), whole(&b, &theirs)] };
    let (archive, cover_bytes) = encode_archive(&cover, &all);
    assert_eq!(decode_cover(&cover_bytes).unwrap(), cover);
    assert_eq!(decode_archive(&cover, &archive).unwrap(), all);
    let id = cover.id.to_string();
    assert_eq!(format::archive_path(cover.id), format!("archive/{id}.jsonl"));
    assert_eq!(format::cover_path(cover.id), format!("archive/{id}.cover.json"));
    assert_eq!(parse_archive_name(&format!("{id}.cover.json")), Some((cover.id, true)));
    assert_eq!(parse_archive_name(&format!("{id}.jsonl")), Some((cover.id, false)));
}

#[test]
fn an_archive_for_another_cover_is_invalid() {
    let (a, ours) = library(2);
    let cover = Cover { id: Uuid::new_v4(), ranges: vec![whole(&a, &ours)] };
    let (archive, _) = encode_archive(&cover, &ours);
    let other = Cover { id: Uuid::new_v4(), ..cover };
    assert!(decode_archive(&other, &archive).is_err());
}

#[test]
fn overlapping_cover_ranges_are_invalid() {
    let (a, ours) = library(3);
    let cover = Cover {
        id: Uuid::new_v4(),
        ranges: vec![
            Range { writer: a.device(), first: 1, last: 3 },
            Range { writer: a.device(), first: 3, last: 4 },
        ],
    };
    let (_, cover_bytes) = encode_archive(&cover, &ours);
    assert!(decode_cover(&cover_bytes).is_err());
}

#[test]
fn newer_format_is_newer() {
    let (lib, events) = library(1);
    let range = whole(&lib, &events);
    let bytes = String::from_utf8(encode_segment(&range, &events)).unwrap();
    let newer = bytes.replacen(&format!("\"kata_sync\":{FORMAT}"), "\"kata_sync\":2", 1);
    assert_ne!(newer, bytes);
    assert!(matches!(decode_segment(&range, newer.as_bytes()), Err(FormatError::Newer(2))));
    assert_eq!(decode_format(&encode_format()).unwrap(), FORMAT);
    assert!(matches!(decode_format(b"{\"format\":2}"), Err(FormatError::Newer(2))));
    assert!(matches!(decode_format(b"{\"format\":1"), Err(FormatError::Invalid(_))));
}

#[test]
fn conflict_copy_and_odd_names_are_ignored() {
    let writer = Uuid::new_v4().to_string();
    for file in [
        "1-5 2.jsonl",
        "1-5 (1).jsonl",
        "1-5.jsonl.icloud",
        "01-5.jsonl",
        "1-05.jsonl",
        "5-1.jsonl",
        "0-3.jsonl",
        "1-5.JSONL",
        "1-5",
        "-5.jsonl",
        "1-.jsonl",
        "+1-5.jsonl",
        "1-99999999999999999999999.jsonl",
    ] {
        assert_eq!(parse_segment_name(&writer, file), None, "{file}");
    }
    assert!(parse_segment_name(&writer.to_uppercase(), "1-5.jsonl").is_none());
    assert!(parse_segment_name(&writer.replace('-', ""), "1-5.jsonl").is_none());
    let id = Uuid::new_v4();
    for file in [format!("{id} 2.jsonl"), format!("{id}.cover 2.json"), format!("{}.jsonl", id.simple())] {
        assert_eq!(parse_archive_name(&file), None, "{file}");
    }
}

proptest! {
    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let range = Range { writer: kata_core::ids::DeviceId::from_uuid(Uuid::nil()), first: 1, last: 3 };
        let cover = Cover { id: Uuid::nil(), ranges: vec![range] };
        let _ = decode_segment(&range, &bytes);
        let _ = decode_archive(&cover, &bytes);
        let _ = decode_cover(&bytes);
        let _ = decode_format(&bytes);
    }

    #[test]
    fn json_shaped_lines_never_panic(lines in proptest::collection::vec("\\{[\"a-z_:0-9,{}\\[\\] -]{0,40}\\}", 0..6)) {
        let text = lines.join("\n") + "\n";
        let range = Range { writer: kata_core::ids::DeviceId::from_uuid(Uuid::nil()), first: 1, last: u64::MAX };
        let _ = decode_segment(&range, text.as_bytes());
        let _ = decode_cover(text.as_bytes());
    }
}
