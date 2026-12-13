// SPDX-License-Identifier: AGPL-3.0-or-later
//! Just enough protocol buffers to read Anki's media list and note type
//! settings: each field's number with a varint or a run of bytes.
//! Unknown fields are skipped; anything cut short is an error, never a panic.

pub(crate) enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    /// A fixed-width number, not needed here.
    Fixed,
}

/// Every field of `buf`, in order, or `None` when it is malformed.
pub(crate) fn fields(buf: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < buf.len() {
        let key = varint(buf, &mut i)?;
        let value = match key & 7 {
            0 => Value::Varint(varint(buf, &mut i)?),
            1 => skip(buf, &mut i, 8)?,
            2 => {
                let len = usize::try_from(varint(buf, &mut i)?).ok()?;
                let end = i.checked_add(len).filter(|&end| end <= buf.len())?;
                let bytes = &buf[i..end];
                i = end;
                Value::Bytes(bytes)
            }
            5 => skip(buf, &mut i, 4)?,
            _ => return None,
        };
        out.push((key >> 3, value));
    }
    Some(out)
}

fn skip<'a>(buf: &[u8], i: &mut usize, n: usize) -> Option<Value<'a>> {
    *i = i.checked_add(n).filter(|&end| end <= buf.len())?;
    Some(Value::Fixed)
}

fn varint(buf: &[u8], i: &mut usize) -> Option<u64> {
    let mut out: u64 = 0;
    for shift in (0..64).step_by(7) {
        let b = *buf.get(*i)?;
        *i += 1;
        out |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

/// The first text in field `number`, or empty.
pub(crate) fn text(buf: &[u8], number: u64) -> String {
    fields(buf)
        .and_then(|f| {
            f.into_iter().find_map(|(n, v)| match v {
                Value::Bytes(b) if n == number => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            })
        })
        .unwrap_or_default()
}

/// The first varint in field `number`, or 0.
pub(crate) fn number(buf: &[u8], number: u64) -> u64 {
    fields(buf)
        .and_then(|f| {
            f.into_iter().find_map(|(n, v)| match v {
                Value::Varint(x) if n == number => Some(x),
                _ => None,
            })
        })
        .unwrap_or(0)
}
