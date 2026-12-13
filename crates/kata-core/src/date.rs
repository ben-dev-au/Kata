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
    /// The first date held: 1 January of year 1.
    pub const FIRST: Self = Self { year: 1, month: 1, day: 1 };
    /// The last date held: 31 December 9999.
    pub const LAST: Self = Self { year: 9999, month: 12, day: 31 };

    /// The date `year`-`month`-`day`, or `None` for one that isn't real or
    /// falls outside years 1 to 9999.
    #[must_use]
    pub const fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        if year == 0
            || year > 9999
            || month == 0
            || month > 12
            || day == 0
            || day > days_in_month(year, month)
        {
            return None;
        }
        Some(Self { year, month, day })
    }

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

    /// Days from 1970-01-01, negative before it.
    #[must_use]
    pub fn days_since_1970(self) -> i64 {
        // Counted from 1 March, so the leap day ends a year.
        let (month, day) = (i64::from(self.month), i64::from(self.day));
        let year = i64::from(self.year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let of_era = year - era * 400;
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
        era * 146_097 + of_cycle - 719_468
    }

    /// The date `days` after 1970-01-01, or `None` outside years 1 to 9999.
    #[must_use]
    pub fn from_days_since_1970(days: i64) -> Option<Self> {
        let z = days.checked_add(719_468)?;
        let era = z.div_euclid(146_097);
        let of_cycle = z - era * 146_097;
        let of_era = (of_cycle - of_cycle / 1_460 + of_cycle / 36_524 - of_cycle / 146_096) / 365;
        let of_year = of_cycle - (365 * of_era + of_era / 4 - of_era / 100);
        let shifted = (5 * of_year + 2) / 153;
        let day = of_year - (153 * shifted + 2) / 5 + 1;
        let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
        let year = of_era + era * 400 + i64::from(month <= 2);
        Some(Self {
            year: u16::try_from(year).ok().filter(|y| (1..=9999).contains(y))?,
            month: u8::try_from(month).ok()?,
            day: u8::try_from(day).ok()?,
        })
    }

    /// The date `days` later (earlier when negative), or `None` outside
    /// years 1 to 9999.
    #[must_use]
    pub fn add_days(self, days: i64) -> Option<Self> {
        Self::from_days_since_1970(self.days_since_1970().checked_add(days)?)
    }

    /// 1 Monday to 7 Sunday.
    #[must_use]
    pub fn weekday(self) -> u8 {
        // 1970-01-01 was a Thursday.
        u8::try_from((self.days_since_1970() + 3).rem_euclid(7) + 1).unwrap_or(1)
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
        Self::new(year, month, day).ok_or_else(refused)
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
    Ok(written_sorted(list.iter().map(|d| d.parse()).collect::<Result<Vec<LocalDate>>>()?))
}

/// The dates in `list`, sorted, each once, written back as text; anything
/// that isn't a date written `YYYY-MM-DD` is dropped. For lists from
/// elsewhere, where refusing one would stop every change that came with it.
#[must_use]
pub fn sorted_valid_dates(list: &[String]) -> Vec<String> {
    written_sorted(list.iter().filter_map(|d| d.parse().ok()).collect())
}

fn written_sorted(mut dates: Vec<LocalDate>) -> Vec<String> {
    dates.sort_unstable();
    dates.dedup();
    dates.iter().map(LocalDate::to_string).collect()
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
    fn days_count_from_1970() {
        let day = |t: &str| t.parse::<LocalDate>().unwrap().days_since_1970();
        assert_eq!(day("1970-01-01"), 0);
        assert_eq!(day("1969-12-31"), -1);
        assert_eq!(day("2000-03-01"), 11_017);
        assert_eq!(day("2026-12-09"), 20_796);
        for days in [-719_162, -1, 0, 59, 11_016, 20_796, 2_932_896] {
            assert_eq!(LocalDate::from_days_since_1970(days).unwrap().days_since_1970(), days);
        }
        assert_eq!(LocalDate::from_days_since_1970(-719_163), None, "before year 1");
        assert_eq!(LocalDate::from_days_since_1970(2_932_897), None, "after 9999");
    }

    #[test]
    fn days_add_across_months_and_years() {
        let date = |t: &str| t.parse::<LocalDate>().unwrap();
        assert_eq!(date("2028-02-28").add_days(1), Some(date("2028-02-29")));
        assert_eq!(date("2026-12-31").add_days(1), Some(date("2027-01-01")));
        assert_eq!(date("2027-01-01").add_days(-1), Some(date("2026-12-31")));
        assert_eq!(date("9999-12-31").add_days(1), None);
    }

    #[test]
    fn weekdays_run_monday_1_to_sunday_7() {
        let weekday = |t: &str| t.parse::<LocalDate>().unwrap().weekday();
        assert_eq!(weekday("2026-12-07"), 1, "a Monday");
        assert_eq!(weekday("2026-12-09"), 3);
        assert_eq!(weekday("2026-12-13"), 7);
        assert_eq!(weekday("1970-01-01"), 4, "a Thursday");
    }

    #[test]
    fn dates_order_as_their_text() {
        let a: LocalDate = "2026-12-31".parse().unwrap();
        let b: LocalDate = "2027-01-01".parse().unwrap();
        assert!(a < b);
    }
}
