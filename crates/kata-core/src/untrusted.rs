// SPDX-License-Identifier: AGPL-3.0-or-later
//! A cheap check run on every JSON line read from outside (a sync folder,
//! an export) before it is decoded, and on every event a device writes, so
//! no device writes what others refuse. A decoder holds each value it
//! meets, at about 20 times the bytes of a tiny one, so a line of millions
//! of `0,` or `"",` would take gigabytes before it could be refused. This
//! bounds one line; readers also hold few lines decoded at once.
//!
//! The one read before it is a header's version, which keeps only its own
//! field and skips every other value unstored.

use crate::event::MAX_CHANGE_BYTES;

/// The longest line read from outside: the largest event any device
/// writes, its whole serialised form.
pub const MAX_LINE_BYTES: usize = MAX_CHANGE_BYTES;

// A local change over the byte limit is refused before `check_line` runs,
// so `check_line` refusing one can only mean too many values.
const _: () = assert!(MAX_LINE_BYTES == MAX_CHANGE_BYTES);

/// The most JSON values one line may hold. A real event holds a few
/// hundred; this many, all empty strings, take about 60 MB decoded.
pub const MAX_VALUES: usize = 1 << 20;

/// Refuse a line too long, or holding too many values, to parse safely.
///
/// # Errors
/// Why the line is refused, ready to show in a message.
pub fn check_line(line: &str) -> Result<(), &'static str> {
    if line.len() > MAX_LINE_BYTES {
        return Err("a line over 16 MB");
    }
    let mut values = 1usize;
    let mut in_string = false;
    let mut escaped = false;
    for &b in line.as_bytes() {
        if in_string {
            match (escaped, b) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_string = false,
                _ => {}
            }
        } else {
            match b {
                b'"' => in_string = true,
                b',' | b'[' | b'{' => {
                    values += 1;
                    if values > MAX_VALUES {
                        return Err("a line with too many values");
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_lines_pass() {
        assert_eq!(check_line(r#"{"a":[1,2,{"b":"x"}]}"#), Ok(()));
        assert_eq!(check_line(""), Ok(()));
    }

    #[test]
    fn many_values_are_refused() {
        let line = format!("[{}0]", "0,".repeat(MAX_VALUES));
        assert_eq!(check_line(&line), Err("a line with too many values"));
        let line = format!("[{}0]", "0,".repeat(MAX_VALUES - 2));
        assert_eq!(check_line(&line), Ok(()));
    }

    #[test]
    fn commas_in_strings_and_escapes_are_not_values() {
        let text = ",[{".repeat(MAX_VALUES);
        assert_eq!(check_line(&format!("[\"{text}\"]")), Ok(()));
        // An escaped quote doesn't end the string.
        assert_eq!(check_line(&format!("[\"\\\"{text}\"]")), Ok(()));
        // An escaped backslash does let the quote after it end it.
        let line = format!("[\"\\\\\",{}0]", "0,".repeat(MAX_VALUES));
        assert_eq!(check_line(&line), Err("a line with too many values"));
    }

    #[test]
    fn long_lines_are_refused() {
        assert_eq!(check_line(&"a".repeat(MAX_LINE_BYTES + 1)), Err("a line over 16 MB"));
        assert_eq!(check_line(&"a".repeat(MAX_LINE_BYTES)), Ok(()));
    }
}
