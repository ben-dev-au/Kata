// SPDX-License-Identifier: AGPL-3.0-or-later
//! Excel's `.xlsx`, written from the format: a zip of XML parts. The first
//! worksheet's cells are read as text (shared strings, inline strings and
//! values, without phonetic readings; formulas only as their last result),
//! each part unpacked within the limits. A merged cell's value is in its
//! first cell only, as Excel stores it.

use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::text::{self, TextSource};
use crate::{ImportError, Limits, PackageFiles};

fn not_excel() -> ImportError {
    ImportError::Unsupported("This file isn't an Excel workbook.".into())
}

fn damaged(e: impl std::fmt::Display) -> ImportError {
    ImportError::Damaged(format!("its sheet can't be read: {e}"))
}

/// Reads the first sheet of the workbook at `path`.
///
/// # Errors
///
/// [`ImportError`] when the file isn't a workbook, unpacks past the
/// limits, or its XML is broken.
pub fn read(path: &Path, limits: &Limits) -> Result<TextSource, ImportError> {
    let mut files = PackageFiles::open(path, limits).map_err(|e| match e {
        ImportError::NotAPackage => not_excel(),
        other => other,
    })?;
    // The first sheet by number: `sheet1.xml` before `sheet10.xml`, and
    // any named otherwise after every numbered one, by name.
    let sheet = files
        .entries()
        .into_iter()
        .filter_map(|(name, _)| {
            let stem = name.strip_prefix("xl/worksheets/")?.strip_suffix(".xml")?;
            if stem.contains('/') {
                return None;
            }
            let n = stem.strip_prefix("sheet").and_then(|n| n.parse::<u32>().ok());
            Some((n.is_none(), n, name))
        })
        .min()
        .map(|(_, _, name)| name)
        .ok_or_else(not_excel)?;
    let mut budget = limits.text_bytes;
    let mut part = |files: &mut PackageFiles, name: &str| -> Result<Option<String>, ImportError> {
        let mut bytes = Vec::new();
        let Some(n) = files.unpack(name, &mut bytes, budget)? else { return Ok(None) };
        budget = budget.saturating_sub(n);
        String::from_utf8(bytes).map(Some).map_err(|_| damaged("it isn't UTF-8"))
    };
    let (strings, strings_bytes) = match part(&mut files, "xl/sharedStrings.xml")? {
        Some(xml) => (shared_strings(&xml)?, xml.len()),
        None => (Vec::new(), 0),
    };
    let xml = part(&mut files, &sheet)?.ok_or_else(not_excel)?;
    // A cell may name any column and any shared string, so what the sheet
    // makes is bounded by what it is: a cell for each of its bytes, and as
    // much text as an entry may unpack to.
    let read = (xml.len() + strings_bytes) as u64;
    let mut room =
        Room { cells: read + 1_000, bytes: read.saturating_mul(limits.ratio).min(limits.text_bytes) };
    let rows = text::tidy(cells(&xml, &strings, &mut room)?);
    let header = text::has_header(&rows);
    Ok(TextSource {
        source: "Excel",
        name: text::stem(&path.to_string_lossy()),
        rows,
        separator: None,
        header,
        html: None,
    })
}

/// Text and references inside an element, run together.
fn push_text(event: &Event<'_>, out: &mut String) -> Result<(), ImportError> {
    match event {
        Event::Text(t) => out.push_str(&t.xml10_content()),
        Event::CData(t) => out.push_str(&t.xml10_content()),
        Event::GeneralRef(r) => {
            if let Some(c) = r.resolve_char_ref().map_err(damaged)? {
                out.push(c);
            } else if let Some(s) = quick_xml::escape::resolve_predefined_entity(&r.xml10_content()) {
                out.push_str(s);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Each shared string's text: its `<t>` runs, without phonetic readings.
fn shared_strings(xml: &str) -> Result<Vec<String>, ImportError> {
    let mut reader = Reader::from_str(xml);
    let mut strings = Vec::new();
    let mut current: Option<String> = None;
    let (mut in_t, mut in_reading) = (false, false);
    loop {
        let event = reader.read_event().map_err(damaged)?;
        match &event {
            Event::Start(e) => match e.local_name().as_ref() {
                "si" => current = Some(String::new()),
                "t" => in_t = true,
                "rPh" => in_reading = true,
                _ => {}
            },
            Event::Empty(e) if e.local_name().as_ref() == "si" => strings.push(String::new()),
            Event::End(e) => match e.local_name().as_ref() {
                "si" => strings.push(current.take().unwrap_or_default()),
                "t" => in_t = false,
                "rPh" => in_reading = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {
                if let (true, false, Some(s)) = (in_t, in_reading, current.as_mut()) {
                    push_text(&event, s)?;
                }
            }
        }
    }
    Ok(strings)
}

/// A cell reference's column, from 0: `A1` is 0, `AB7` is 27.
fn column(reference: &str) -> Option<usize> {
    let letters = reference.bytes().take_while(u8::is_ascii_alphabetic);
    let mut n: usize = 0;
    let mut any = false;
    for b in letters {
        n = n.checked_mul(26)?.checked_add(usize::from(b.to_ascii_uppercase() - b'A') + 1)?;
        any = true;
    }
    // Excel's widest sheet has 16,384 columns.
    (any && n <= 16_384).then(|| n - 1)
}

fn attribute(e: &BytesStart<'_>, name: &str) -> Result<Option<String>, ImportError> {
    Ok(e.try_get_attribute(name).map_err(damaged)?.map(|a| a.value.into_owned()))
}

/// The sheet's rows, each cell at its column.
fn cells(xml: &str, strings: &[String], room: &mut Room) -> Result<Vec<Vec<String>>, ImportError> {
    let mut reader = Reader::from_str(xml);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    // The cell being read: its column, its type, and its text so far.
    let mut cell: Option<(usize, Option<String>, String)> = None;
    let (mut in_value, mut in_reading) = (false, false);
    loop {
        let event = reader.read_event().map_err(damaged)?;
        match &event {
            Event::Start(e) if e.local_name().as_ref() == "rPh" => in_reading = true,
            Event::End(e) if e.local_name().as_ref() == "rPh" => in_reading = false,
            Event::Start(e) | Event::Empty(e) => {
                let empty = matches!(event, Event::Empty(_));
                match e.local_name().as_ref() {
                    "row" if empty => rows.push(Vec::new()),
                    "row" => row.clear(),
                    "c" => {
                        let at = attribute(e, "r")?.and_then(|r| column(&r)).unwrap_or(row.len());
                        let kind = attribute(e, "t")?;
                        if empty {
                            place(&mut row, at, String::new(), room)?;
                        } else {
                            cell = Some((at, kind, String::new()));
                        }
                    }
                    "v" | "t" if !empty => in_value = true,
                    _ => {}
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                "row" => rows.push(std::mem::take(&mut row)),
                "c" => {
                    if let Some((at, kind, raw)) = cell.take() {
                        let value = match kind.as_deref() {
                            Some("s") => raw
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| strings.get(i))
                                .cloned()
                                .unwrap_or_default(),
                            Some("b") => if raw.trim() == "1" { "TRUE" } else { "FALSE" }.to_string(),
                            _ => raw,
                        };
                        place(&mut row, at, value, room)?;
                    }
                }
                "v" | "t" => in_value = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {
                if let (true, false, Some((_, _, raw))) = (in_value, in_reading, cell.as_mut()) {
                    push_text(&event, raw)?;
                }
            }
        }
    }
    Ok(rows)
}

/// What a sheet may still make.
struct Room {
    /// Cells, the empty ones before a cell included.
    cells: u64,
    /// Text in them.
    bytes: u64,
}

/// Puts `value` at column `at`, leaving any columns before it empty.
fn place(row: &mut Vec<String>, at: usize, value: String, room: &mut Room) -> Result<(), ImportError> {
    let full = || ImportError::TooLarge { what: "the sheet" };
    let added = (at + 1).saturating_sub(row.len()) as u64;
    room.cells = room.cells.checked_sub(added).ok_or_else(full)?;
    room.bytes = room.bytes.checked_sub(value.len() as u64).ok_or_else(full)?;
    if row.len() <= at {
        row.resize(at + 1, String::new());
    }
    row[at] = value;
    Ok(())
}
