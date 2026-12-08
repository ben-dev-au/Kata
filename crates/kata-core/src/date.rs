// SPDX-License-Identifier: AGPL-3.0-or-later
//! A calendar date with no time or place: an assessment's day, a holiday's
//! first and last. Written `YYYY-MM-DD`, so the text sorts as the dates do.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{CoreError, Result};

/// A real date from year 1 to 9999, read only from exactly `YYYY-MM-DD`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct LocalDate {
    year: u16,
    month: u8,
    day: u8,
}

impl LocalDate {
    #[must_use]
    pub const fn year(self) -> u16 {
        self.year
    }

    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }
}

const fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The ASCII digits of `text` as a number, or `None` if any is not one.
fn digits(text: &[u8]) -> Option<u16> {
    text.iter().try_fold(0u16, |n, &b| b.is_ascii_digit().then(|| n * 10 + u16::from(b - b'0')))
}

impl FromStr for LocalDate {
    type Err = CoreError;

    fn from_str(text: &str) -> Result<Self> {
        let refused = || CoreError::InvalidInput(format!("{text:?} is not a date written YYYY-MM-DD"));
        let b = text.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return Err(refused());
        }
        let (Some(year), Some(month), Some(day)) = (digits(&b[..4]), digits(&b[5..7]), digits(&b[8..]))
        else {
            return Err(refused());
        };
        let (Ok(month), Ok(day)) = (u8::try_from(month), u8::try_from(day)) else { return Err(refused()) };
        if year == 0 || !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return Err(refused());
        }
        Ok(Self { year, month, day })
    }
}

impl fmt::Display for LocalDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Serialize for LocalDate {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for LocalDate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// `list` as dates, sorted, each once, written back as text.
///
/// # Errors
/// `InvalidInput` naming the first that isn't a date written `YYYY-MM-DD`.
pub fn sorted_dates(list: &[String]) -> Result<Vec<String>> {
    let mut dates = list.iter().map(|d| d.parse()).collect::<Result<Vec<LocalDate>>>()?;
    dates.sort_unstable();
    dates.dedup();
    Ok(dates.iter().map(LocalDate::to_string).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_dates_read_and_write_back() {
        for text in ["2026-12-20", "2028-02-29", "2000-02-29", "0001-01-01", "9999-12-31"] {
            assert_eq!(text.parse::<LocalDate>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for text in
            ["2026-02-29", "1900-02-29", "2026-04-31", "0000-01-01", "2026-1-01", "+026-01-01", "2026/01/01"]
        {
            assert!(text.parse::<LocalDate>().is_err(), "{text}");
        }
    }

    #[test]
    fn dates_order_as_their_text() {
        let a: LocalDate = "2026-12-31".parse().unwrap();
        let b: LocalDate = "2027-01-01".parse().unwrap();
        assert!(a < b);
    }
}
