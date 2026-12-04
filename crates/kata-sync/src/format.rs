// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync format version 1: the files in the sync folder, their names and
//! contents, and the checks that decide whether a file is whole.
//!
//! Every file is JSON lines: a header line, then one event per line, each
//! line ending in a newline. A file is valid only if it parses whole and
//! holds exactly the events its name or cover says, so a file still arriving
//! (cut short) is never taken in part. See `docs/sync-format.md`.

use std::collections::HashMap;

use kata_core::event::Event;
use kata_core::ids::DeviceId;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The sync format this build reads and writes.
pub const FORMAT: u32 = 1;

/// The most bytes sync reads from any one file in the folder.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;

/// Why a file can't be used.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    /// Written by a newer Kata, in this format version.
    #[error("written in sync format {0}, newer than this Kata reads")]
    Newer(u32),
    /// Not whole, or not what its name or cover says.
    #[error("not a valid sync file: {0}")]
    Invalid(String),
}

fn invalid(why: impl Into<String>) -> FormatError {
    FormatError::Invalid(why.into())
}

/// Events `first` to `last` (inclusive, from 1) of one writer.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub writer: DeviceId,
    pub first: u64,
    pub last: u64,
}

impl Range {
    /// Whether the numbers make a range: `first` from 1, `last` not before it.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.first >= 1 && self.last >= self.first
    }

    /// How many events it holds.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.last - self.first + 1
    }
}

/// What an archive holds: its id and the event ranges in it, in order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Cover {
    pub id: Uuid,
    pub ranges: Vec<Range>,
}

// ---------- names ----------

/// `log/<writer>/<first>-<last>.jsonl`.
#[must_use]
pub fn segment_path(range: &Range) -> String {
    format!("log/{}/{}-{}.jsonl", range.writer, range.first, range.last)
}

/// `archive/<id>.jsonl`.
#[must_use]
pub fn archive_path(id: Uuid) -> String {
    format!("archive/{id}.jsonl")
}

/// `archive/<id>.cover.json`.
#[must_use]
pub fn cover_path(id: Uuid) -> String {
    format!("archive/{id}.cover.json")
}

/// The writer a `log/` folder name stands for: a lowercase hyphenated id,
/// exactly as Kata writes it.
#[must_use]
pub fn parse_writer(dir: &str) -> Option<DeviceId> {
    let id = Uuid::try_parse(dir).ok()?;
    (id.hyphenated().to_string() == dir).then(|| DeviceId::from_uuid(id))
}

/// The range a segment file in `log/<writer_dir>/` holds, from its name.
/// Anything but Kata's own spelling (conflict copies such as `1-5 2.jsonl`,
/// leading zeros, placeholders) is not a segment.
#[must_use]
pub fn parse_segment_name(writer_dir: &str, file: &str) -> Option<Range> {
    let writer = parse_writer(writer_dir)?;
    let (first, last) = file.strip_suffix(".jsonl")?.split_once('-')?;
    let range = Range { writer, first: number(first)?, last: number(last)? };
    range.is_valid().then_some(range)
}

/// An archive file's id, and whether it is the cover (`<id>.cover.json`) or
/// the archive itself (`<id>.jsonl`).
#[must_use]
pub fn parse_archive_name(file: &str) -> Option<(Uuid, bool)> {
    let (stem, is_cover) = match file.strip_suffix(".cover.json") {
        Some(stem) => (stem, true),
        None => (file.strip_suffix(".jsonl")?, false),
    };
    let id = Uuid::try_parse(stem).ok()?;
    (id.hyphenated().to_string() == stem).then_some((id, is_cover))
}

/// A decimal number written as Kata writes it: digits only, no leading zero.
fn number(text: &str) -> Option<u64> {
    let n: u64 = text.parse().ok()?;
    (n.to_string() == text).then_some(n)
}

// ---------- headers ----------

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FormatFile {
    format: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Header {
    Segment { kata_sync: u32, writer: DeviceId, first: u64, last: u64 },
    Archive { kata_sync: u32, id: Uuid },
    Cover { kata_sync: u32, id: Uuid, ranges: Vec<Range> },
}

/// The version a header or format file claims, read loosely so a newer
/// file is reported as newer rather than invalid.
fn version(line: &str, field: &str) -> Result<u32, FormatError> {
    let value: serde_json::Value = serde_json::from_str(line).map_err(|e| invalid(e.to_string()))?;
    let version =
        value.get(field).and_then(serde_json::Value::as_u64).ok_or_else(|| invalid("no version"))?;
    match u32::try_from(version) {
        Ok(v) if v <= FORMAT => Ok(v),
        Ok(v) => Err(FormatError::Newer(v)),
        Err(_) => Err(FormatError::Newer(u32::MAX)),
    }
}

fn strict<T: DeserializeOwned>(line: &str) -> Result<T, FormatError> {
    serde_json::from_str(line).map_err(|e| invalid(e.to_string()))
}

/// The header and the event lines of a whole file. A file must be UTF-8
/// and end with a newline, so one cut short at any byte is refused.
fn lines(bytes: &[u8]) -> Result<(Header, Vec<&str>), FormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("not UTF-8"))?;
    let body = text.strip_suffix('\n').ok_or_else(|| invalid("cut short"))?;
    let mut lines = body.split('\n');
    let head = lines.next().unwrap_or_default();
    version(head, "kata_sync")?;
    Ok((strict(head)?, lines.collect()))
}

// ---------- format.json ----------

/// The contents of `format.json`.
#[must_use]
pub fn encode_format() -> Vec<u8> {
    to_line(&FormatFile { format: FORMAT })
}

/// The format version `format.json` names.
///
/// # Errors
/// `Newer` for a newer format, `Invalid` for anything else unreadable.
pub fn decode_format(bytes: &[u8]) -> Result<u32, FormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("not UTF-8"))?;
    version(text, "format")?;
    Ok(strict::<FormatFile>(text)?.format)
}

// ---------- segments ----------

/// A segment file holding `events`, which are `range`'s events in order.
#[must_use]
pub fn encode_segment(range: &Range, events: &[Event]) -> Vec<u8> {
    let header =
        Header::Segment { kata_sync: FORMAT, writer: range.writer, first: range.first, last: range.last };
    with_events(&header, events)
}

/// The events of a segment file that should hold `range`.
///
/// # Errors
/// `Newer` for a newer format; `Invalid` unless the file is whole, its
/// header matches `range`, and it holds exactly `range`'s events in order.
pub fn decode_segment(range: &Range, bytes: &[u8]) -> Result<Vec<Event>, FormatError> {
    let (header, lines) = lines(bytes)?;
    match header {
        Header::Segment { writer, first, last, .. }
            if Range { writer, first, last } == *range && range.is_valid() => {}
        _ => return Err(invalid("header doesn't match the name")),
    }
    let mut events = Vec::with_capacity(lines.len());
    let mut expected = ExpectedEvents::new(std::slice::from_ref(range));
    for line in lines {
        let event: Event = strict(line)?;
        expected.take(&event)?;
        events.push(event);
    }
    expected.finish()?;
    Ok(events)
}

// ---------- archives and covers ----------

/// An archive holding `events` (the cover's ranges, in order) and its cover.
#[must_use]
pub fn encode_archive(cover: &Cover, events: &[Event]) -> (Vec<u8>, Vec<u8>) {
    let archive = with_events(&Header::Archive { kata_sync: FORMAT, id: cover.id }, events);
    let cover = to_line(&Header::Cover { kata_sync: FORMAT, id: cover.id, ranges: cover.ranges.clone() });
    (archive, cover)
}

/// The cover a cover file holds. Its ranges must be valid and never
/// overlap, so no event is listed twice.
///
/// # Errors
/// `Newer` for a newer format, `Invalid` otherwise.
pub fn decode_cover(bytes: &[u8]) -> Result<Cover, FormatError> {
    let (header, lines) = lines(bytes)?;
    let Header::Cover { id, ranges, .. } = header else { return Err(invalid("not a cover")) };
    if !lines.is_empty() {
        return Err(invalid("a cover holds one line"));
    }
    let mut by_writer: HashMap<DeviceId, Vec<&Range>> = HashMap::new();
    for range in &ranges {
        if !range.is_valid() {
            return Err(invalid("a range runs backwards"));
        }
        by_writer.entry(range.writer).or_default().push(range);
    }
    for list in by_writer.values_mut() {
        list.sort_unstable_by_key(|r| r.first);
        if list.windows(2).any(|w| w[1].first <= w[0].last) {
            return Err(invalid("ranges overlap"));
        }
    }
    Ok(Cover { id, ranges })
}

/// The events of the archive `cover` describes.
///
/// # Errors
/// `Newer` for a newer format; `Invalid` unless the file is whole, names
/// the cover's id, and holds exactly the covered events in the cover's order.
pub fn decode_archive(cover: &Cover, bytes: &[u8]) -> Result<Vec<Event>, FormatError> {
    let (header, lines) = lines(bytes)?;
    match header {
        Header::Archive { id, .. } if id == cover.id => {}
        _ => return Err(invalid("not this cover's archive")),
    }
    let mut events = Vec::with_capacity(lines.len());
    let mut expected = ExpectedEvents::new(&cover.ranges);
    for line in lines {
        let event: Event = strict(line)?;
        expected.take(&event)?;
        events.push(event);
    }
    expected.finish()?;
    Ok(events)
}

// ---------- shared ----------

/// Walks the events ranges promise, one at a time, without allocating for
/// the promised count (a hostile header can promise billions).
struct ExpectedEvents<'r> {
    ranges: std::slice::Iter<'r, Range>,
    current: Option<(Range, u64)>,
}

impl<'r> ExpectedEvents<'r> {
    fn new(ranges: &'r [Range]) -> Self {
        let mut ranges = ranges.iter();
        let current = ranges.next().map(|r| (*r, r.first));
        Self { ranges, current }
    }

    fn take(&mut self, event: &Event) -> Result<(), FormatError> {
        let Some((range, seq)) = self.current else { return Err(invalid("more events than promised")) };
        if event.id.device != range.writer || event.id.seq != seq {
            return Err(invalid("an event out of place"));
        }
        self.current =
            if seq < range.last { Some((range, seq + 1)) } else { self.ranges.next().map(|r| (*r, r.first)) };
        Ok(())
    }

    fn finish(self) -> Result<(), FormatError> {
        if self.current.is_some() {
            return Err(invalid("fewer events than promised"));
        }
        Ok(())
    }
}

fn to_line<T: Serialize>(value: &T) -> Vec<u8> {
    // Serialising these types to memory can't fail.
    let mut line = serde_json::to_vec(value).unwrap_or_default();
    line.push(b'\n');
    line
}

fn with_events(header: &Header, events: &[Event]) -> Vec<u8> {
    let mut bytes = to_line(header);
    for event in events {
        bytes.extend(to_line(event));
    }
    bytes
}
