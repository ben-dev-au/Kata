// SPDX-License-Identifier: AGPL-3.0-or-later
//! The part of EDN that Mochi's older files are written in: maps, vectors,
//! lists, sets, keywords, strings, numbers, `#inst`, booleans and nil.
//! Anything else is refused rather than guessed at.

use crate::ImportError;

/// A value read from Mochi's data, whichever way it was written. Sets
/// come in as lists; times as milliseconds since 1970.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Keyword(String),
    Inst(i64),
    List(Vec<Value>),
    Map(Vec<(Value, Value)>),
}

const NONE: &[Value] = &[];

impl Value {
    /// The value under `key` (a keyword or a string) in a map.
    pub(crate) fn get(&self, key: &str) -> Option<&Value> {
        let Value::Map(pairs) = self else { return None };
        pairs.iter().find(|(k, _)| k.as_str() == Some(key)).map(|(_, v)| v)
    }

    /// A string's or a keyword's text.
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Keyword(s) => Some(s),
            _ => None,
        }
    }

    /// A list's items; nothing for any other value.
    pub(crate) fn items(&self) -> &[Value] {
        match self {
            Value::List(items) => items,
            _ => NONE,
        }
    }

    pub(crate) fn pairs(&self) -> &[(Value, Value)] {
        match self {
            Value::Map(pairs) => pairs,
            _ => &[],
        }
    }

    /// Whether Clojure would count it as true.
    pub(crate) fn truthy(&self) -> bool {
        !matches!(self, Value::Nil | Value::Bool(false))
    }

    /// A time, or a number of milliseconds.
    pub(crate) fn as_ms(&self) -> Option<i64> {
        match self {
            Value::Inst(ms) | Value::Int(ms) => Some(*ms),
            Value::Str(s) => rfc3339_ms(s),
            _ => None,
        }
    }

    pub(crate) fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            #[allow(clippy::cast_possible_truncation, reason = "a whole number of seconds, rounded")]
            Value::Float(f) if f.is_finite() => Some(f.round() as i64),
            _ => None,
        }
    }
}

/// Nested deeper than this, a file is refused: Mochi's own go a few levels.
const MAX_DEPTH: u32 = 128;

/// Reads `text` as one EDN value.
pub(crate) fn parse(text: &str) -> Result<Value, ImportError> {
    let mut reader = Reader { s: text.as_bytes(), at: 0 };
    let value = reader.value(0)?;
    reader.space();
    if reader.at < reader.s.len() {
        return Err(unsupported("more after the data"));
    }
    Ok(value)
}

fn unsupported(what: &str) -> ImportError {
    ImportError::Unsupported(format!("This Mochi file holds something Kata can't read ({what})."))
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    /// Skips white space, commas and `;` comments.
    fn space(&mut self) {
        while let Some(b) = self.peek() {
            if b == b';' {
                while self.peek().is_some_and(|b| b != b'\n') {
                    self.at += 1;
                }
            } else if b.is_ascii_whitespace() || b == b',' {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self, depth: u32) -> Result<Value, ImportError> {
        if depth > MAX_DEPTH {
            return Err(unsupported("nested too deeply"));
        }
        self.space();
        let Some(b) = self.peek() else { return Err(unsupported("it ends too soon")) };
        match b {
            b'{' => {
                self.at += 1;
                let items = self.until(b'}', depth)?;
                if items.len() % 2 != 0 {
                    return Err(unsupported("a map with a key and no value"));
                }
                let mut pairs = Vec::with_capacity(items.len() / 2);
                let mut it = items.into_iter();
                while let (Some(k), Some(v)) = (it.next(), it.next()) {
                    pairs.push((k, v));
                }
                Ok(Value::Map(pairs))
            }
            b'[' => {
                self.at += 1;
                Ok(Value::List(self.until(b']', depth)?))
            }
            b'(' => {
                self.at += 1;
                Ok(Value::List(self.until(b')', depth)?))
            }
            b'"' => Ok(Value::Str(self.string()?)),
            b':' => {
                self.at += 1;
                Ok(Value::Keyword(self.token().to_string()))
            }
            b'#' => self.tagged(depth),
            _ => self.atom(),
        }
    }

    /// Values up to the closing `end`.
    fn until(&mut self, end: u8, depth: u32) -> Result<Vec<Value>, ImportError> {
        let mut items = Vec::new();
        loop {
            self.space();
            match self.peek() {
                None => return Err(unsupported("it ends too soon")),
                Some(b) if b == end => {
                    self.at += 1;
                    return Ok(items);
                }
                Some(_) => items.push(self.value(depth + 1)?),
            }
        }
    }

    fn tagged(&mut self, depth: u32) -> Result<Value, ImportError> {
        self.at += 1;
        if self.peek() == Some(b'{') {
            self.at += 1;
            return Ok(Value::List(self.until(b'}', depth)?));
        }
        let tag = self.token().to_string();
        if tag != "inst" {
            return Err(unsupported(&format!("#{tag:.20}")));
        }
        self.space();
        if self.peek() != Some(b'"') {
            return Err(unsupported("#inst without a date"));
        }
        let text = self.string()?;
        rfc3339_ms(&text).map(Value::Inst).ok_or_else(|| unsupported("a date it can't read"))
    }

    /// A symbol or number, up to the next delimiter.
    fn token(&mut self) -> &str {
        let start = self.at;
        while self.peek().is_some_and(|b| !(b.is_ascii_whitespace() || b"{}[]()\",;".contains(&b))) {
            self.at += 1;
        }
        // Delimiters are ASCII, so the token ends on a character boundary.
        std::str::from_utf8(&self.s[start..self.at]).unwrap_or("")
    }

    fn atom(&mut self) -> Result<Value, ImportError> {
        let token = self.token();
        match token {
            "nil" => Ok(Value::Nil),
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "" => Err(unsupported("a stray character")),
            _ => {
                let number = token.trim_end_matches(['N', 'M']);
                if let Ok(n) = number.parse::<i64>() {
                    Ok(Value::Int(n))
                } else if let Ok(f) = number.parse::<f64>() {
                    Ok(Value::Float(f))
                } else {
                    Err(unsupported(&format!("{token:.20}")))
                }
            }
        }
    }

    fn string(&mut self) -> Result<String, ImportError> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let Some(b) = self.peek() else { return Err(unsupported("a string that never ends")) };
            self.at += 1;
            match b {
                b'"' => break,
                b'\\' => {
                    let Some(e) = self.peek() else { return Err(unsupported("a string that never ends")) };
                    self.at += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'"' | b'\\' => out.push(e),
                        b'u' => {
                            let code = self.hex4()?.map(|unit| self.after_surrogate(unit));
                            let c = code.and_then(char::from_u32).unwrap_or('\u{fffd}');
                            out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
                        }
                        _ => return Err(unsupported("an escape it doesn't know")),
                    }
                }
                _ => out.push(b),
            }
        }
        String::from_utf8(out).map_err(|_| unsupported("text that isn't UTF-8"))
    }

    /// The four hex digits of a `\u` escape, as a number when they are hex.
    fn hex4(&mut self) -> Result<Option<u32>, ImportError> {
        let hex = self.s.get(self.at..self.at + 4).ok_or_else(|| unsupported("a short \\u escape"))?;
        self.at += 4;
        Ok(std::str::from_utf8(hex).ok().and_then(|h| u32::from_str_radix(h, 16).ok()))
    }

    /// The character an escaped UTF-16 `unit` starts: a character past
    /// U+FFFF is written as a pair of escapes. Half a pair is left as it is,
    /// which reads as the replacement character, as a browser reads it.
    fn after_surrogate(&mut self, unit: u32) -> u32 {
        if !(0xD800..=0xDBFF).contains(&unit) {
            return unit;
        }
        let low = self
            .s
            .get(self.at..self.at + 6)
            .and_then(|escape| escape.strip_prefix(b"\\u"))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .filter(|low| (0xDC00..=0xDFFF).contains(low));
        let Some(low) = low else { return unit };
        self.at += 6;
        0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
    }
}

/// Milliseconds since 1970 for an RFC 3339 time such as
/// `2026-12-03T15:22:00.000-00:00`; a date alone is its midnight in UTC.
pub(crate) fn rfc3339_ms(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let part = s.get(from..from + len)?;
        part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if b.get(4) != Some(&b'-')
        || b.get(7) != Some(&b'-')
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    let mut ms = days_from_civil(year, month, day) * 86_400_000;
    if b.len() == 10 {
        return Some(ms);
    }
    if !matches!(b.get(10), Some(b'T' | b't' | b' ')) || b.get(13) != Some(&b':') || b.get(16) != Some(&b':')
    {
        return None;
    }
    let (h, m, sec) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if h > 23 || m > 59 || sec > 60 {
        return None;
    }
    ms += ((h * 60 + m) * 60 + sec) * 1_000;
    let mut at = 19;
    if b.get(at) == Some(&b'.') {
        let digits = b[at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        let fraction = &s[at + 1..at + 1 + digits];
        let padded = format!("{:0<3}", &fraction[..fraction.len().min(3)]);
        ms += padded.parse::<i64>().ok()?;
        at += 1 + digits;
    }
    match b.get(at) {
        Some(b'Z' | b'z') if at + 1 == b.len() => Some(ms),
        Some(sign @ (b'+' | b'-')) if at + 6 == b.len() && b[at + 3] == b':' => {
            let offset = (num(at + 1, 2)? * 60 + num(at + 4, 2)?) * 60_000;
            Some(if *sign == b'+' { ms - offset } else { ms + offset })
        }
        None => Some(ms),
        _ => None,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's civil-date algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_in_utc() {
        assert_eq!(rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339_ms("2026-10-23T09:00:00.000-00:00"), Some(1_792_746_000_000));
        assert_eq!(rfc3339_ms("2026-10-23T19:00:00+10:00"), Some(1_792_746_000_000));
        assert_eq!(rfc3339_ms("2026-10-23"), Some(1_792_713_600_000));
        assert_eq!(rfc3339_ms("2026-13-01"), None);
        assert_eq!(rfc3339_ms("yesterday"), None);
    }

    #[test]
    fn the_subset_reads() {
        let v = parse(r#"{:a [1 2.5 "x\n" nil true], :b #{:k}, :c #inst "1970-01-01T00:00:01Z"} ; note"#)
            .unwrap();
        assert_eq!(v.get("a").unwrap().items().len(), 5);
        assert_eq!(v.get("b").unwrap().items(), [Value::Keyword("k".into())]);
        assert_eq!(v.get("c"), Some(&Value::Inst(1_000)));
        assert!(parse("#uuid \"x\"").is_err());
        assert!(parse("{:a}").is_err());
    }

    #[test]
    fn an_escaped_surrogate_pair_reads_as_one_character() {
        assert_eq!(parse(r#""\uD83D\uDE00 x""#).unwrap(), Value::Str("\u{1F600} x".into()));
        assert_eq!(parse(r#""\u00e9""#).unwrap(), Value::Str("\u{e9}".into()));
        // Half a pair reads as the replacement character, as a browser reads it.
        assert_eq!(parse(r#""\uD83D x""#).unwrap(), Value::Str("\u{fffd} x".into()));
        assert_eq!(parse(r#""\uDE00""#).unwrap(), Value::Str("\u{fffd}".into()));
        assert_eq!(parse(r#""\uD83D\u0041""#).unwrap(), Value::Str("\u{fffd}A".into()));
    }
}
