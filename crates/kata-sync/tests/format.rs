// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync format version 1: names, headers and validation.

use kata_core::clock::ManualClock;
use kata_core::event::Event;
use kata_core::ids::DeviceId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use kata_sync::format::{
    self, Cover, FORMAT, FormatError, Range, decode_archive, decode_cover, decode_format, decode_segment,
    encode_archive, encode_cover, encode_format, encode_segment, parse_archive_name, parse_segment_name,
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

/// Events sent on as stored make the very bytes their decoded form does,
/// so two devices answering the same request write the same file, and a
/// segment's name (its length) is the same whoever publishes it.
#[test]
fn stored_events_encode_as_decoded_ones_do() {
    let (lib, mut events) = library(5);
    let mut tagged = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let deck = tagged.create_deck("Deck \"quoted\" \u{e9}", None).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: "a\tb <c>".into(),
        back: "\u{1F600}".into(),
        extra: String::new(),
        tags: vec!["x".into(), String::new()],
    };
    tagged.add_cards(deck, vec![card]).unwrap();
    let range = whole(&lib, &events);
    let stored = lib.stored_between(lib.device(), 1, range.last, usize::MAX).unwrap();
    assert_eq!(format::encode_segment_stored(&range, &stored), encode_segment(&range, &events));
    let id = uuid::Uuid::new_v4();
    let (a, _) = format::encode_archive_stored(id, vec![range], &stored);
    assert_eq!(a, format::encode_archive(id, vec![range], &events).0);
    events = tagged.events_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let stored = tagged.stored_since(&kata_core::version_vector::VersionVector::default()).unwrap();
    let range = whole(&tagged, &events);
    assert_eq!(format::encode_segment_stored(&range, &stored), encode_segment(&range, &events));
}

#[test]
fn segment_round_trip() {
    let (lib, events) = library(5);
    let range = whole(&lib, &events);
    let bytes = encode_segment(&range, &events);
    assert_eq!(decode_segment(&range, &bytes).unwrap(), events);
    let (n, len) = (events.len(), bytes.len() as u64);
    let writer = lib.device().to_string();
    assert_eq!(format::segment_path(&range, len), format!("log/{writer}/1-{n}-{len}.jsonl"));
    assert_eq!(parse_segment_name(&writer, &format!("1-{n}-{len}.jsonl")), Some((range, len)));
}

/// A name's numbers fit what the core stores: sequence numbers up to
/// `i64::MAX`, so a junk name can never make a round fail.
#[test]
fn sequence_numbers_past_the_core_s_limit_are_not_segments() {
    let writer = Uuid::new_v4().to_string();
    let max = i64::MAX;
    assert!(parse_segment_name(&writer, &format!("{max}-{max}-100.jsonl")).is_some());
    let past = max.cast_unsigned() + 1;
    assert_eq!(parse_segment_name(&writer, &format!("{past}-{past}-100.jsonl")), None);
    assert_eq!(parse_segment_name(&writer, "1-18446744073709551615-0.jsonl"), None);
}

/// A name promising more events than its length could hold is junk, so a
/// junk name can't claim events the folder lacks.
#[test]
fn a_name_promising_too_many_events_is_not_a_segment() {
    let writer = Uuid::new_v4().to_string();
    assert!(parse_segment_name(&writer, "1-3-100.jsonl").is_some());
    assert_eq!(parse_segment_name(&writer, "1-4-100.jsonl"), None);
    assert_eq!(parse_segment_name(&writer, &format!("1-1-{}.jsonl", 64 * 1024 * 1024 + 1)), None);
}

/// Version 0 was never written; a file claiming it is junk.
#[test]
fn version_zero_is_invalid() {
    assert!(matches!(decode_format(b"{\"format\":0}"), Err(FormatError::Invalid(_))));
    let (lib, events) = library(1);
    let range = whole(&lib, &events);
    let bytes = String::from_utf8(encode_segment(&range, &events)).unwrap();
    let zero = bytes.replacen(&format!("\"kata_sync\":{FORMAT}"), "\"kata_sync\":0", 1);
    assert!(matches!(decode_segment(&range, zero.as_bytes()), Err(FormatError::Invalid(_))));
}

/// A file of 64 MB of empty lines is refused at its first event line, not
/// after splitting all of them out (that took 1 GB of memory).
#[test]
fn a_flood_of_empty_lines_is_refused_at_once() {
    let (lib, events) = library(1);
    let range = Range { writer: lib.device(), first: 1, last: i64::MAX as u64 };
    let mut bytes = encode_segment(&range, &events[..0]);
    bytes.resize(64 * 1024 * 1024, b'\n');
    let start = std::time::Instant::now();
    assert!(decode_segment(&range, &bytes).is_err());
    assert!(start.elapsed() < std::time::Duration::from_millis(100), "took {:?}", start.elapsed());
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
    let (archive, cover) =
        encode_archive(Uuid::new_v4(), vec![whole(&lib, &events), whole(&other, &more)], &all);
    let cover_bytes = encode_cover(&cover);
    for end in 0..archive.len() {
        // Even with a cover that agrees on the length, the cut shows.
        let agreeing = Cover { len: end as u64, ..cover.clone() };
        assert!(
            decode_archive(&agreeing, &archive[..end]).is_err(),
            "an archive cut at byte {end} was taken"
        );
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
    let (archive, theirs_cover) = encode_archive(Uuid::new_v4(), vec![whole(&other, &theirs)], &theirs);
    let cover = Cover { ranges: vec![whole(&lib, &events)], ..theirs_cover };
    assert!(decode_archive(&cover, &archive).is_err());
}

#[test]
fn archive_round_trip() {
    let (a, ours) = library(4);
    let (b, theirs) = library(2);
    let mut all = ours.clone();
    all.extend(theirs.clone());
    let (archive, cover) = encode_archive(Uuid::new_v4(), vec![whole(&a, &ours), whole(&b, &theirs)], &all);
    assert_eq!(cover.len, archive.len() as u64);
    assert_eq!(decode_cover(&encode_cover(&cover)).unwrap(), cover);
    assert_eq!(decode_archive(&cover, &archive).unwrap(), all);
    // Cut short by a byte, or a byte longer: not the archive its cover names.
    assert!(decode_archive(&cover, &archive[..archive.len() - 1]).is_err());
    let mut longer = archive.clone();
    longer.extend_from_slice(b"\n");
    assert!(decode_archive(&cover, &longer).is_err());
    let id = cover.id.to_string();
    assert_eq!(format::archive_path(cover.id), format!("archive/{id}.jsonl"));
    assert_eq!(format::cover_path(cover.id), format!("archive/{id}.cover.json"));
    assert_eq!(parse_archive_name(&format!("{id}.cover.json")), Some((cover.id, true)));
    assert_eq!(parse_archive_name(&format!("{id}.jsonl")), Some((cover.id, false)));
}

#[test]
fn an_archive_for_another_cover_is_invalid() {
    let (a, ours) = library(2);
    let (archive, cover) = encode_archive(Uuid::new_v4(), vec![whole(&a, &ours)], &ours);
    let other = Cover { id: Uuid::new_v4(), ..cover };
    assert!(decode_archive(&other, &archive).is_err());
}

#[test]
fn overlapping_cover_ranges_are_invalid() {
    let (a, ours) = library(3);
    let ranges = vec![
        Range { writer: a.device(), first: 1, last: 3 },
        Range { writer: a.device(), first: 3, last: 4 },
    ];
    let (_, cover) = encode_archive(Uuid::new_v4(), ranges, &ours);
    assert!(decode_cover(&encode_cover(&cover)).is_err());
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
        "1-5-9 2.jsonl",
        "1-5-9 (1).jsonl",
        "1-5-9.jsonl.icloud",
        "01-5-9.jsonl",
        "1-05-9.jsonl",
        "1-5-09.jsonl",
        "5-1-9.jsonl",
        "0-3-9.jsonl",
        "1-5-9.JSONL",
        "1-5-9",
        "1-5.jsonl",
        "-5-9.jsonl",
        "1--9.jsonl",
        "1-5-.jsonl",
        "+1-5-9.jsonl",
        "1-5-9-9.jsonl",
        "1-99999999999999999999999-9.jsonl",
    ] {
        assert_eq!(parse_segment_name(&writer, file), None, "{file}");
    }
    assert!(parse_segment_name(&writer.to_uppercase(), "1-5-9.jsonl").is_none());
    assert!(parse_segment_name(&writer.replace('-', ""), "1-5-9.jsonl").is_none());
    let id = Uuid::new_v4();
    for file in [format!("{id} 2.jsonl"), format!("{id}.cover 2.json"), format!("{}.jsonl", id.simple())] {
        assert_eq!(parse_archive_name(&file), None, "{file}");
    }
}

proptest! {
    #[test]
    fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let range = Range { writer: kata_core::ids::DeviceId::from_uuid(Uuid::nil()), first: 1, last: 3 };
        let cover = Cover { id: Uuid::nil(), ranges: vec![range], len: bytes.len() as u64 };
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

#[test]
fn request_names_carry_the_time_asked() {
    let (me, writer) = (DeviceId::random(), DeviceId::random());
    let wanted = format::Wanted { range: Range { writer, first: 3, last: 9 }, attempt: 2, asked: T0 };
    let path = format::wanted_path(me, &wanted);
    assert_eq!(path, format!("wanted/{me}/{writer}-3-9-2-{T0}.json"));
    let file = path.rsplit('/').next().unwrap();
    assert_eq!(format::parse_wanted_name(file), Some(wanted));
    for junk in [
        format!("{writer}-3-9-2.json"),
        format!("{writer}-3-9-2-0{T0}.json"),
        format!("{writer}-3-9-2--5.json"),
        format!("{writer}-3-9-17-{T0}.json"),
        format!("{writer}-3-9-2-{T0}-1.json"),
    ] {
        assert_eq!(format::parse_wanted_name(&junk), None, "{junk}");
    }
}

#[test]
fn answers_are_each_requester_s_own() {
    let (a, b) = (DeviceId::random(), DeviceId::random());
    let range = Range { writer: DeviceId::random(), first: 1, last: 5 };
    let id = |requester, attempt| format::answer_id(requester, &range, attempt);
    assert_eq!(id(a, Some(0)), id(a, Some(0)));
    assert_ne!(id(a, Some(0)), id(b, Some(0)));
    assert_ne!(id(a, Some(0)), id(a, Some(1)));
    assert_ne!(id(a, Some(0)), id(a, None));
}

/// `bytes` with the first `Q 0` in it read as `Q 9`: one letter of a card's
/// text swapped, the length and the JSON unchanged.
fn swapped(bytes: &[u8]) -> Vec<u8> {
    let at = bytes.windows(3).position(|w| w == b"Q 0").unwrap() + 2;
    let mut out = bytes.to_vec();
    out[at] = b'9';
    out
}

/// A file whose bytes change but not its length is refused, not applied
/// (owner decision 17: a swapped letter in a card's text went unnoticed).
#[test]
fn a_letter_swapped_in_a_segment_is_refused() {
    let (lib, events) = library(2);
    let range = whole(&lib, &events);
    let bytes = swapped(&encode_segment(&range, &events));
    assert!(matches!(decode_segment(&range, &bytes), Err(FormatError::Invalid(_))));
}

#[test]
fn a_letter_swapped_in_an_archive_is_refused() {
    let (lib, events) = library(2);
    let (archive, cover) = encode_archive(Uuid::new_v4(), vec![whole(&lib, &events)], &events);
    assert!(matches!(decode_archive(&cover, &swapped(&archive)), Err(FormatError::Invalid(_))));
}

/// A cover still readable after a digit changes is refused too.
#[test]
fn a_digit_changed_in_a_cover_is_refused() {
    let (lib, events) = library(3);
    let (_, cover) = encode_archive(Uuid::new_v4(), vec![whole(&lib, &events)], &events);
    let bytes = encode_cover(&cover);
    let text = String::from_utf8(bytes).unwrap();
    let last = format!("\"last\":{}", events.len());
    assert!(text.contains(&last), "{text}");
    let changed = text.replace(&last, &format!("\"last\":{}", events.len() - 1));
    assert!(matches!(decode_cover(changed.as_bytes()), Err(FormatError::Invalid(_))));
}

/// Lines holding millions of tiny values, or over the largest event any
/// device writes, are refused before they are parsed, so one planted file
/// can't make a round take gigabytes (found by review: 2.2 GB for a 64 MB
/// padded header, and an event of 21 million empty tags decoded whole).
#[test]
fn hostile_lines_are_refused_unparsed() {
    let pad = format!("[{}0]", "0,".repeat(2_000_000));
    let header = format!("{{\"kind\":\"segment\",\"kata_sync\":1,\"pad\":{pad}}}\n");
    let range = Range { writer: DeviceId::random(), first: 1, last: 1 };
    let many = |result: Result<(), FormatError>| match result {
        Err(FormatError::Invalid(why)) => assert!(why.contains("too many values"), "{why}"),
        other => panic!("{other:?}"),
    };
    many(decode_segment(&range, header.as_bytes()).map(|_| ()));
    many(decode_cover(header.as_bytes()).map(|_| ()));
    many(decode_format(format!("{{\"format\":1,\"pad\":{pad}}}\n").as_bytes()).map(|_| ()));
    let (lib, events) = library(1);
    let range = whole(&lib, &events);
    let good = String::from_utf8(encode_segment(&range, &events)).unwrap();
    let head = good.split('\n').next().unwrap();
    // A planted file carries the right CRC: only the guard stands in the way.
    let lines = format!("{{\"tags\":[{}\"\"]}}\n", "\"\",".repeat(6_000_000));
    let (before, after) = head.split_once("\"crc32\":").unwrap();
    let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
    let tags = format!("{before}\"crc32\":{}{after}\n{lines}", crc32fast::hash(lines.as_bytes()));
    match decode_segment(&range, tags.as_bytes()) {
        Err(FormatError::Invalid(why)) => assert!(why.contains("over 16 MB"), "{why}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
}

/// Only a provider's own marks make a conflict copy, so a file someone
/// named beside Kata's is never taken for one and tidied (found by review:
/// any text after a space counted).
#[test]
fn only_a_provider_s_mark_makes_a_conflict_copy() {
    let copies = [
        ("1-5-900 2.jsonl", "1-5-900.jsonl"),
        ("1-5-900 (1).jsonl", "1-5-900.jsonl"),
        ("1-5-900 (Sam's conflicted copy 2026-12-05).jsonl", "1-5-900.jsonl"),
        ("1-5-900 copy.jsonl", "1-5-900.jsonl"),
        ("1-5-900 copy 2.jsonl", "1-5-900.jsonl"),
        ("1-5-900.sync-conflict-20261205-101010-ABCDEFG.jsonl", "1-5-900.jsonl"),
    ];
    for (copy, original) in copies {
        assert_eq!(format::copied_from(copy).as_deref(), Some(original), "{copy}");
    }
    for not_a_copy in [
        "1-5-900 notes.jsonl",
        "1-5-900 2b.jsonl",
        "1-5-900 (1.jsonl",
        "1-5-900 .jsonl",
        "1-5-900.jsonl",
        " 2.jsonl",
    ] {
        assert_eq!(format::copied_from(not_a_copy), None, "{not_a_copy}");
    }
}
