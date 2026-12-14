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

/// A message that is cut short or uses a wire type Anki never writes.
#[derive(Debug)]
pub(crate) struct Malformed;

/// Every field of `buf`, in order, one at a time: a list of millions of
/// fields is read without holding them all. A malformed field ends it.
pub(crate) fn fields(buf: &[u8]) -> Fields<'_> {
    Fields { buf, i: 0 }
}

pub(crate) struct Fields<'a> {
    buf: &'a [u8],
    i: usize,
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u64, Value<'a>), Malformed>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.i >= self.buf.len() {
            return None;
        }
        let field = field(self.buf, &mut self.i);
        if field.is_none() {
            self.i = self.buf.len();
        }
        Some(field.ok_or(Malformed))
    }
}

fn field<'a>(buf: &'a [u8], i: &mut usize) -> Option<(u64, Value<'a>)> {
    let key = varint(buf, i)?;
    let value = match key & 7 {
        0 => Value::Varint(varint(buf, i)?),
        1 => skip(buf, i, 8)?,
        2 => {
            let len = usize::try_from(varint(buf, i)?).ok()?;
            let end = i.checked_add(len).filter(|&end| end <= buf.len())?;
            let bytes = &buf[*i..end];
            *i = end;
            Value::Bytes(bytes)
        }
        5 => skip(buf, i, 4)?,
        _ => return None,
    };
    Some((key >> 3, value))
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

/// The first text in field `number`, empty when there is none, or
/// `Malformed` when `buf` is.
pub(crate) fn text(buf: &[u8], number: u64) -> Result<String, Malformed> {
    let mut found = None;
    for field in fields(buf) {
        if let (n, Value::Bytes(b)) = field?
            && n == number
            && found.is_none()
        {
            found = Some(String::from_utf8_lossy(b).into_owned());
        }
    }
    Ok(found.unwrap_or_default())
}

/// The first varint in field `number`, 0 when there is none, or
/// `Malformed` when `buf` is.
pub(crate) fn number(buf: &[u8], number: u64) -> Result<u64, Malformed> {
    let mut found = None;
    for field in fields(buf) {
        if let (n, Value::Varint(x)) = field?
            && n == number
            && found.is_none()
        {
            found = Some(x);
        }
    }
    Ok(found.unwrap_or(0))
}
