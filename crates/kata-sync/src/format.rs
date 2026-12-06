// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sync format version 1: the files in the sync folder, their names and
//! contents, and the checks that decide whether a file is whole.
//!
//! Every file is JSON lines: a header line, then one event per line, each
//! line ending in a newline. A file is valid only if it parses whole and
//! holds exactly the events its name or cover says, so a file still arriving
//! (cut short) is never taken in part. See `docs/sync-format.md`.

use std::collections::HashMap;
use std::fmt::Write as _;

use kata_core::event::Event;
use kata_core::ids::DeviceId;
use kata_core::store::StoredEvent;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The sync format this build reads and writes.
pub const FORMAT: u32 = 1;

/// The most bytes sync reads from any one file in the folder.
pub const MAX_FILE: u64 = 64 * 1024 * 1024;

/// Fewer bytes than any event line takes, so a name or cover promising more
/// events than its file's length could hold is junk.
pub const MIN_EVENT_LINE: u64 = 32;

/// The highest sequence number the core stores.
const MAX_SEQ: u64 = i64::MAX as u64;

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
    /// Whether the numbers make a range: `first` from 1, `last` not before
    /// it and within the core's sequence numbers.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.first >= 1 && self.last >= self.first && self.last <= MAX_SEQ
    }

    /// How many events it holds.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.last - self.first + 1
    }
}

/// What an archive holds: its id, the event ranges in it, in order, and its
/// length in bytes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Cover {
    pub id: Uuid,
    pub ranges: Vec<Range>,
    pub len: u64,
}

/// Whether `len` bytes could hold `events` events.
fn could_hold(len: u64, events: u64) -> bool {
    len <= MAX_FILE && events <= len / MIN_EVENT_LINE
}

// ---------- names ----------

/// `log/<writer>/<first>-<last>-<len>.jsonl`, where `len` is the file's
/// length in bytes, so a file cut short shows in a listing, unread.
#[must_use]
pub fn segment_path(range: &Range, len: u64) -> String {
    format!("log/{}/{}-{}-{len}.jsonl", range.writer, range.first, range.last)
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

/// The device a `log/` or `wanted/` folder name stands for: a hyphenated
/// id as Kata writes it, in any case, since a file system that ignores case
/// keeps whichever case first made the folder.
#[must_use]
pub fn parse_writer(dir: &str) -> Option<DeviceId> {
    let id = Uuid::try_parse(dir).ok()?;
    id.hyphenated().to_string().eq_ignore_ascii_case(dir).then(|| DeviceId::from_uuid(id))
}

/// How many times a device may ask again for the same events, in names.
pub const MAX_ATTEMPT: u32 = 16;

/// What a request asks for, from its name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Wanted {
    /// The events asked for.
    pub range: Range,
    /// Counts from 0; each time the device asks again, it is one more, so
    /// devices that answered before answer again.
    pub attempt: u32,
    /// When it was asked, in milliseconds since 1970 by the asking device's
    /// clock. Waits on a request are measured from it, so they last across
    /// restarts.
    pub asked: i64,
}

/// `wanted/<requester>/<writer>-<first>-<last>-<attempt>-<asked>.json`: a
/// request from a device lacking those events of `writer` that some file
/// claims but it can't use.
#[must_use]
pub fn wanted_path(requester: DeviceId, wanted: &Wanted) -> String {
    let Wanted { range, attempt, asked } = wanted;
    format!("wanted/{requester}/{}-{}-{}-{attempt}-{asked}.json", range.writer, range.first, range.last)
}

/// Return the archive id of an answer holding `range` for `requester`, at
/// `attempt`. It leaves out who answers: the same events sent again, by
/// this device under a new id or by another, get the same id, so they are
/// written once however often the request is seen. An answer that can't
/// complete the request (its answerer lacks the first event asked for) has
/// no attempt, so it is written once for every attempt.
#[must_use]
pub fn answer_id(requester: DeviceId, range: &Range, attempt: Option<u32>) -> Uuid {
    let attempt = attempt.map_or_else(|| "any".to_owned(), |a| a.to_string());
    stable_id(&format!("answer {requester} {} {} {} {attempt}", range.writer, range.first, range.last))
}

/// Return the name an archive is written under when another archive
/// already holds `id`, so devices meeting the same one agree.
#[must_use]
pub fn second_id(id: Uuid) -> Uuid {
    stable_id(&format!("again {id}"))
}

/// Return the archive id of a compaction holding `ranges`, so devices that
/// compact the same files write the same archive.
#[must_use]
pub fn compaction_id(ranges: &[Range]) -> Uuid {
    let mut text = String::from("compaction");
    for r in ranges {
        // Writing to a String can't fail.
        let _ = write!(text, " {} {} {}", r.writer, r.first, r.last);
    }
    stable_id(&text)
}

/// Return an id for `text`, the same on every device and in every release
/// (FNV-1a, 128 bits).
fn stable_id(text: &str) -> Uuid {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    Uuid::from_u128(text.bytes().fold(OFFSET, |hash, b| (hash ^ u128::from(b)).wrapping_mul(PRIME)))
}

/// What a request file holds. Its name says everything; the line only makes
/// it a valid file of this format.
#[must_use]
pub fn encode_wanted() -> Vec<u8> {
    format!("{{\"kind\":\"wanted\",\"kata_sync\":{FORMAT}}}\n").into_bytes()
}

/// What a request file in `wanted/<requester>/` asks for, from its name.
#[must_use]
pub fn parse_wanted_name(file: &str) -> Option<Wanted> {
    let stem = file.strip_suffix(".json")?;
    let (writer, numbers) = stem.split_at_checked(36)?;
    let id = Uuid::try_parse(writer).ok()?;
    if id.hyphenated().to_string() != writer {
        return None;
    }
    let mut numbers = numbers.strip_prefix('-')?.split('-');
    let mut next = || numbers.next().and_then(number);
    let (first, last, attempt, asked) = (next()?, next()?, next()?, next()?);
    if numbers.next().is_some() {
        return None;
    }
    let range = Range { writer: DeviceId::from_uuid(id), first, last };
    let (attempt, asked) = (u32::try_from(attempt).ok()?, i64::try_from(asked).ok()?);
    (range.is_valid() && attempt <= MAX_ATTEMPT).then_some(Wanted { range, attempt, asked })
}

/// The range a segment file in `log/<writer_dir>/` holds and its length,
/// from its name. Anything but Kata's own spelling (conflict copies such as
/// `1-5-900 2.jsonl`, leading zeros, placeholders), or a name promising more
/// events than its length could hold, is not a segment.
#[must_use]
pub fn parse_segment_name(writer_dir: &str, file: &str) -> Option<(Range, u64)> {
    let writer = parse_writer(writer_dir)?;
    let mut numbers = file.strip_suffix(".jsonl")?.split('-');
    let (first, last, len) = (numbers.next()?, numbers.next()?, numbers.next()?);
    if numbers.next().is_some() {
        return None;
    }
    let range = Range { writer, first: number(first)?, last: number(last)? };
    let len = number(len)?;
    (range.is_valid() && could_hold(len, range.count())).then_some((range, len))
}

/// The name a provider's conflict copy `file` was copied from, if it is
/// spelled as one: the name cut at the provider's mark (`name 2.ext`,
/// `name (conflicted copy ...).ext`, `name (1).ext`,
/// `name.sync-conflict-....ext`, `name copy.ext`). Whether that original
/// is Kata's and is listed is the caller's to check.
#[must_use]
pub fn copied_from(file: &str) -> Option<String> {
    let (stem, ext) = file.rsplit_once('.')?;
    let cut = stem.find(' ').into_iter().chain(stem.find(".sync-conflict-")).min()?;
    (cut > 0 && is_copy_mark(&stem[cut..])).then(|| format!("{}.{ext}", &stem[..cut]))
}

/// Whether `mark`, the text a copy adds to a name, is one a provider or
/// the Mac adds: ` 2`, ` (1)`, ` (... conflicted copy ...)` in any
/// language, `.sync-conflict-...`, ` copy` or ` copy 2`. Other text is a
/// name someone chose, so the file is theirs, not a copy.
#[must_use]
pub fn is_copy_mark(mark: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if mark.starts_with(".sync-conflict-") {
        return true;
    }
    let Some(mark) = mark.strip_prefix(' ') else { return false };
    number(mark)
        || (mark.len() > 2 && mark.starts_with('(') && mark.ends_with(')'))
        || mark == "copy"
        || mark.strip_prefix("copy ").is_some_and(number)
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
    /// `crc32` is the CRC-32 of the event lines after the header.
    Segment {
        kata_sync: u32,
        writer: DeviceId,
        first: u64,
        last: u64,
        crc32: u32,
    },
    Archive {
        kata_sync: u32,
        id: Uuid,
        crc32: u32,
    },
    /// `crc32` is the CRC-32 of [`cover_fields`].
    Cover {
        kata_sync: u32,
        id: Uuid,
        len: u64,
        ranges: Vec<Range>,
        crc32: u32,
    },
}

impl Header {
    /// The CRC-32 the event lines after this header must have, for a header
    /// that has lines after it.
    fn lines_crc32(&self) -> Option<u32> {
        match self {
            Self::Segment { crc32, .. } | Self::Archive { crc32, .. } => Some(*crc32),
            Self::Cover { .. } => None,
        }
    }
}

/// The bytes a cover's CRC-32 is taken over: its fields, written the one
/// way serde writes them.
fn cover_fields(id: Uuid, len: u64, ranges: &[Range]) -> Vec<u8> {
    // Serialising these types to memory can't fail.
    serde_json::to_vec(&(id, len, ranges)).unwrap_or_default()
}

/// Which version field a line carries.
#[derive(Clone, Copy)]
enum Field {
    /// `kata_sync`, in a segment's, archive's or cover's header.
    Sync,
    /// `format`, in `format.json`.
    Format,
}

/// The version a header or format file claims, read loosely so a newer
/// file is reported as newer rather than invalid. Only the one field is
/// kept: every other value is skipped unstored, so no line costs memory
/// here (`strict` checks it next).
fn version(line: &str, field: Field) -> Result<u32, FormatError> {
    #[derive(Deserialize)]
    struct Sync {
        kata_sync: Option<u64>,
    }
    #[derive(Deserialize)]
    struct Format {
        format: Option<u64>,
    }
    let claimed = match field {
        Field::Sync => serde_json::from_str::<Sync>(line).map(|c| c.kata_sync),
        Field::Format => serde_json::from_str::<Format>(line).map(|c| c.format),
    };
    match claimed.map_err(|e| invalid(e.to_string()))?.map(u32::try_from) {
        None => Err(invalid("no version")),
        Some(Ok(0)) => Err(invalid("version 0")),
        Some(Ok(v)) if v <= FORMAT => Ok(v),
        Some(Ok(v)) => Err(FormatError::Newer(v)),
        Some(Err(_)) => Err(FormatError::Newer(u32::MAX)),
    }
}

fn strict<T: DeserializeOwned>(line: &str) -> Result<T, FormatError> {
    kata_core::untrusted::check_line(line).map_err(invalid)?;
    serde_json::from_str(line).map_err(|e| invalid(e.to_string()))
}

/// The header and the event lines of a whole file, the lines walked as they
/// are needed. A file must be UTF-8 and end with a newline, so one cut short
/// at any byte is refused. For a segment or archive, the lines after its
/// header must have the CRC-32 the header names, so a change to any event
/// is refused too; a cover's CRC is checked over its fields when decoded.
fn lines(bytes: &[u8]) -> Result<(Header, &str), FormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("not UTF-8"))?;
    let body = text.strip_suffix('\n').ok_or_else(|| invalid("cut short"))?;
    let (head, rest) = body.split_once('\n').unwrap_or((body, ""));
    version(head, Field::Sync)?;
    let header: Header = strict(head)?;
    if let Some(crc32) = header.lines_crc32()
        && crc32fast::hash(&bytes[(head.len() + 1).min(bytes.len())..]) != crc32
    {
        return Err(invalid("changed since it was written"));
    }
    Ok((header, rest))
}

/// The event lines of what follows a header.
fn event_lines(rest: &str) -> impl Iterator<Item = &str> {
    // No event lines: `split` would still yield one empty line.
    rest.split('\n').filter(move |_| !rest.is_empty())
}

/// Check that `rest` holds just the events `ranges` promise, in order,
/// decoding one at a time and keeping none: a line of empty tags decodes
/// to about 20 times its size, so a file is never held decoded whole.
fn check_events<'a>(rest: &'a str, ranges: &[Range]) -> Result<EventLines<'a>, FormatError> {
    let mut expected = ExpectedEvents::new(ranges);
    for line in event_lines(rest) {
        expected.take(&strict::<Event>(line)?)?;
    }
    expected.finish()?;
    Ok(EventLines { rest })
}

/// A file's event lines, checked: each decodes, and they are just the
/// events its name or cover promises. Holds no decoded events; read them
/// a batch at a time.
#[derive(Clone, Copy, Debug)]
pub struct EventLines<'a> {
    rest: &'a str,
}

impl<'a> EventLines<'a> {
    /// The events in order, in batches of lines adding up to at most
    /// `max_bytes` (or one line, if longer), so the memory held decoded at
    /// once is bounded by `max_bytes` however long the file.
    pub fn batches(self, max_bytes: usize) -> impl Iterator<Item = Result<Vec<Event>, FormatError>> + 'a {
        let mut lines = event_lines(self.rest).peekable();
        std::iter::from_fn(move || {
            let mut size = lines.peek()?.len();
            let mut batch = Vec::new();
            while let Some(line) = lines.next() {
                match strict(line) {
                    Ok(event) => batch.push(event),
                    Err(e) => return Some(Err(e)),
                }
                match lines.peek() {
                    Some(next) if size + next.len() <= max_bytes => size += next.len(),
                    _ => break,
                }
            }
            Some(Ok(batch))
        })
    }

    /// Every event at once. Only for files known small.
    ///
    /// # Errors
    /// None in practice: the lines were checked.
    pub fn collect(self) -> Result<Vec<Event>, FormatError> {
        Ok(self.batches(usize::MAX).next().transpose()?.unwrap_or_default())
    }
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
    version(text, Field::Format)?;
    Ok(strict::<FormatFile>(text)?.format)
}

// ---------- segments ----------

/// A segment file holding `events`, which are `range`'s events in order.
#[must_use]
pub fn encode_segment(range: &Range, events: &[Event]) -> Vec<u8> {
    with_events(events, |crc32| Header::Segment {
        kata_sync: FORMAT,
        writer: range.writer,
        first: range.first,
        last: range.last,
        crc32,
    })
}

/// Check a segment file that should hold `range`, holding no events.
///
/// # Errors
/// `Newer` for a newer format; `Invalid` unless the file is whole, its
/// header matches `range`, and it holds exactly `range`'s events in order.
pub fn check_segment<'a>(range: &Range, bytes: &'a [u8]) -> Result<EventLines<'a>, FormatError> {
    let (header, rest) = lines(bytes)?;
    match header {
        Header::Segment { writer, first, last, .. }
            if Range { writer, first, last } == *range && range.is_valid() => {}
        _ => return Err(invalid("header doesn't match the name")),
    }
    check_events(rest, std::slice::from_ref(range))
}

/// Every event of a segment file that should hold `range`, at once: only
/// for files known small. Sync reads with `check_segment`.
///
/// # Errors
/// As `check_segment`.
pub fn decode_segment(range: &Range, bytes: &[u8]) -> Result<Vec<Event>, FormatError> {
    check_segment(range, bytes)?.collect()
}

// ---------- archives and covers ----------

/// An archive `id` holding `events` (the events of `ranges`, in order), and
/// the cover that describes it.
#[must_use]
pub fn encode_archive(id: Uuid, ranges: Vec<Range>, events: &[Event]) -> (Vec<u8>, Cover) {
    let archive = with_events(events, |crc32| Header::Archive { kata_sync: FORMAT, id, crc32 });
    let len = archive.len() as u64;
    (archive, Cover { id, ranges, len })
}

/// As `encode_archive`, from the events as stored, so they are never
/// decoded to send them on.
#[must_use]
pub fn encode_archive_stored(id: Uuid, ranges: Vec<Range>, events: &[StoredEvent]) -> (Vec<u8>, Cover) {
    let archive = with_lines(stored_lines(events), |crc32| Header::Archive { kata_sync: FORMAT, id, crc32 });
    let len = archive.len() as u64;
    (archive, Cover { id, ranges, len })
}

/// As `encode_segment`, from the events as stored.
#[must_use]
pub fn encode_segment_stored(range: &Range, events: &[StoredEvent]) -> Vec<u8> {
    with_lines(stored_lines(events), |crc32| Header::Segment {
        kata_sync: FORMAT,
        writer: range.writer,
        first: range.first,
        last: range.last,
        crc32,
    })
}

/// The lines of events as stored: their JSON, each with a newline, the
/// same bytes `to_line` writes for the decoded event.
fn stored_lines(events: &[StoredEvent]) -> Vec<u8> {
    let mut lines = Vec::with_capacity(events.iter().map(|e| e.body().len() + 1).sum());
    for event in events {
        lines.extend_from_slice(event.body().as_bytes());
        lines.push(b'\n');
    }
    lines
}

/// A cover file's contents.
#[must_use]
pub fn encode_cover(cover: &Cover) -> Vec<u8> {
    let crc32 = crc32fast::hash(&cover_fields(cover.id, cover.len, &cover.ranges));
    to_line(&Header::Cover {
        kata_sync: FORMAT,
        id: cover.id,
        len: cover.len,
        ranges: cover.ranges.clone(),
        crc32,
    })
}

/// The cover a cover file holds. Its ranges must be valid and never
/// overlap, so no event is listed twice, and its archive's length must be
/// able to hold them.
///
/// # Errors
/// `Newer` for a newer format, `Invalid` otherwise.
pub fn decode_cover(bytes: &[u8]) -> Result<Cover, FormatError> {
    let (header, rest) = lines(bytes)?;
    let Header::Cover { id, len, ranges, crc32, .. } = header else { return Err(invalid("not a cover")) };
    if crc32fast::hash(&cover_fields(id, len, &ranges)) != crc32 {
        return Err(invalid("changed since it was written"));
    }
    if !rest.is_empty() {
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
    let events = ranges.iter().try_fold(0u64, |sum, r| sum.checked_add(r.count()));
    if !events.is_some_and(|events| could_hold(len, events)) {
        return Err(invalid("more events than the archive could hold"));
    }
    Ok(Cover { id, ranges, len })
}

/// Check the archive `cover` describes, holding no events.
///
/// # Errors
/// `Newer` for a newer format; `Invalid` unless the file is whole, is the
/// cover's length, names the cover's id, and holds exactly the covered
/// events in the cover's order.
pub fn check_archive<'a>(cover: &Cover, bytes: &'a [u8]) -> Result<EventLines<'a>, FormatError> {
    if bytes.len() as u64 != cover.len {
        return Err(invalid("not the length its cover says"));
    }
    let (header, rest) = lines(bytes)?;
    match header {
        Header::Archive { id, .. } if id == cover.id => {}
        _ => return Err(invalid("not this cover's archive")),
    }
    check_events(rest, &cover.ranges)
}

/// Every event of the archive `cover` describes, at once: only for files
/// known small. Sync reads with `check_archive`.
///
/// # Errors
/// As `check_archive`.
pub fn decode_archive(cover: &Cover, bytes: &[u8]) -> Result<Vec<Event>, FormatError> {
    check_archive(cover, bytes)?.collect()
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

/// A file of `events` under the header `header` makes from their lines'
/// CRC-32.
fn with_events(events: &[Event], header: impl FnOnce(u32) -> Header) -> Vec<u8> {
    let mut lines = Vec::new();
    for event in events {
        lines.extend(to_line(event));
    }
    with_lines(lines, header)
}

/// A file of event `lines` (each ending in a newline) under the header
/// `header` makes from their CRC-32.
fn with_lines(lines: Vec<u8>, header: impl FnOnce(u32) -> Header) -> Vec<u8> {
    let mut bytes = to_line(&header(crc32fast::hash(&lines)));
    bytes.extend(lines);
    bytes
}
