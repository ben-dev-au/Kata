// SPDX-License-Identifier: AGPL-3.0-or-later
//! The user's day: a date in a time zone, from its first moment up to the
//! next day's. Every local midnight the core needs comes from here, worked
//! out from the official time zone database bundled with the core, so every
//! platform gives the same answer.

use jiff::Timestamp;
use jiff::tz::{AmbiguousOffset, TimeZone, TimeZoneDatabase};

use crate::date::LocalDate;
use crate::error::{CoreError, Result};

/// A local day, built from a time zone and an instant in it, so its edges
/// always agree with its date. It starts at midnight, or where a clock
/// change skips midnight, at the first moment after it (01:00, say).
/// An instant is in the day from its start up to, not including, its end.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Day {
    zone: TimeZone,
    date: LocalDate,
    start_ms: i64,
    end_ms: i64,
}

impl Day {
    /// The day holding `at_ms` in the time zone named `zone` (an IANA name,
    /// such as `Australia/Sydney`): the latest whose first moment has come.
    /// That is the instant's local date, except where a clock goes back
    /// across midnight: the repeated time after it belongs to the day the
    /// clock reached first, so every instant lies in its day and days
    /// follow on with no gap or overlap.
    ///
    /// # Errors
    /// `UnknownZone` for a name the time zone database doesn't hold;
    /// `InvalidInput` for an instant outside years 1 to 9999.
    pub fn in_zone(zone: &str, at_ms: i64) -> Result<Self> {
        let tz = zone_named(zone)?;
        let mut day = Self { zone: tz, date: LocalDate::FIRST, start_ms: 0, end_ms: 0 };
        day.date = day
            .date_of(at_ms)
            .ok_or_else(|| CoreError::InvalidInput(format!("no day holds the instant {at_ms}")))?;
        (day.start_ms, day.end_ms) = (day.start_of(day.date), day.end_of(day.date));
        Ok(day)
    }

    /// The date that holds the instant `at_ms` in this day's zone, if any.
    #[must_use]
    pub fn date_of(&self, at_ms: i64) -> Option<LocalDate> {
        let instant = Timestamp::from_millisecond(at_ms).ok()?;
        let local = instant.to_zoned_datetime(self.zone.clone()).date();
        let mut date = u16::try_from(local.year())
            .ok()
            .zip(u8::try_from(local.month()).ok().zip(u8::try_from(local.day()).ok()))
            .and_then(|(year, (month, day))| LocalDate::new(year, month, day))?;
        while let Some(next) = date.add_days(1)
            && self.start_of(next) <= at_ms
        {
            date = next;
        }
        Some(date)
    }

    /// The UTC day holding `at_ms`, for reads that need a day but not the
    /// user's (an instant outside years 1 to 9999 takes the nearest day).
    #[must_use]
    pub fn utc(at_ms: i64) -> Self {
        // UTC has no clock changes: every day is 24 hours.
        const DAY_MS: i64 = 86_400_000;
        let days = at_ms
            .div_euclid(DAY_MS)
            .clamp(LocalDate::FIRST.days_since_1970(), LocalDate::LAST.days_since_1970());
        Self {
            zone: TimeZone::UTC,
            date: LocalDate::from_days_since_1970(days).unwrap_or(LocalDate::FIRST),
            start_ms: days * DAY_MS,
            end_ms: (days + 1) * DAY_MS,
        }
    }

    #[must_use]
    pub const fn date(&self) -> LocalDate {
        self.date
    }

    /// The day's date as days since 1970-01-01.
    #[must_use]
    pub fn local_day(&self) -> i32 {
        i32::try_from(self.date.days_since_1970()).unwrap_or(i32::MAX)
    }

    /// The day's first moment, in ms.
    #[must_use]
    pub const fn start_ms(&self) -> i64 {
        self.start_ms
    }

    /// The next day's first moment, in ms: the first not in this day.
    #[must_use]
    pub const fn end_ms(&self) -> i64 {
        self.end_ms
    }

    /// The first moment of `date` in this day's time zone, in ms.
    #[must_use]
    pub fn start_of(&self, date: LocalDate) -> i64 {
        civil(date)
            .and_then(|d| first_reading(&self.zone, d))
            .map_or(if date < self.date { i64::MIN } else { i64::MAX }, Timestamp::as_millisecond)
    }

    /// The first moment after `date` in this day's time zone, in ms.
    #[must_use]
    pub fn end_of(&self, date: LocalDate) -> i64 {
        date.add_days(1).map_or(i64::MAX, |next| self.start_of(next))
    }
}

/// What the app is told of a day: its date and its edges, so it never works
/// one out for itself. The zone is the app's own, as it sent it.
impl serde::Serialize for Day {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct as _;
        let mut day = serializer.serialize_struct("Day", 3)?;
        day.serialize_field("localDay", &self.local_day())?;
        day.serialize_field("startMs", &self.start_ms)?;
        day.serialize_field("endMs", &self.end_ms)?;
        day.end()
    }
}

/// The time zone named `zone`, from the bundled database. `Etc/Unknown`,
/// which some devices give when they can't tell, is no zone.
fn zone_named(zone: &str) -> Result<TimeZone> {
    TimeZoneDatabase::bundled()
        .get(zone)
        .ok()
        .filter(|tz| !tz.is_unknown())
        .ok_or_else(|| CoreError::UnknownZone(zone.to_owned()))
}

/// The first moment the clock in `zone` reads `date` or later: its
/// midnight, the first of two where a clock goes back across it, or where a
/// clock change jumps over it, the jump itself (00:30 after a jump from
/// 23:30, say), which is the moment the clock first reads the date.
fn first_reading(zone: &TimeZone, date: jiff::civil::Date) -> Option<Timestamp> {
    let midnight = zone.to_ambiguous_timestamp(date.to_datetime(jiff::civil::Time::midnight()));
    if !matches!(midnight.offset(), AmbiguousOffset::Gap { .. }) {
        return midnight.earlier().ok();
    }
    // Midnight read on the clock as it was before the jump falls past the
    // gap; the jump is the last change at or before that moment.
    let past = midnight.later().ok()?.checked_add(jiff::SignedDuration::from_nanos(1)).ok()?;
    zone.preceding(past).next().map(|change| change.timestamp())
}

/// `date` as the time zone database's own date type.
fn civil(date: LocalDate) -> Option<jiff::civil::Date> {
    let (month, day) = (i8::try_from(date.month()).ok()?, i8::try_from(date.day()).ok()?);
    jiff::civil::Date::new(i16::try_from(date.year()).ok()?, month, day).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_MS: i64 = 3_600_000;

    /// An instant written in RFC 3339, in ms.
    fn at(text: &str) -> i64 {
        text.parse::<Timestamp>().unwrap().as_millisecond()
    }

    fn date(text: &str) -> LocalDate {
        text.parse().unwrap()
    }

    /// The day holding `instant` in `zone`, checked to run from `start` to
    /// `end` on `on`.
    fn check(zone: &str, instant: &str, on: &str, start: &str, end: &str) -> Day {
        let day = Day::in_zone(zone, at(instant)).unwrap();
        assert_eq!(day.date(), date(on), "{zone} at {instant}");
        assert_eq!(day.start_ms(), at(start), "{zone} {on} starts");
        assert_eq!(day.end_ms(), at(end), "{zone} {on} ends");
        assert_eq!(day.start_of(date(on)), day.start_ms());
        assert_eq!(day.end_of(date(on)), day.end_ms());
        day
    }

    #[test]
    fn sydneys_april_change_makes_a_day_of_25_hours() {
        let day = check(
            "Australia/Sydney",
            "2026-04-05T12:00:00+10:00",
            "2026-04-05",
            "2026-04-05T00:00:00+11:00",
            "2026-04-06T00:00:00+10:00",
        );
        assert_eq!(day.end_ms() - day.start_ms(), 25 * HOUR_MS);
    }

    #[test]
    fn sydneys_october_change_makes_a_day_of_23_hours() {
        let day = check(
            "Australia/Sydney",
            "2026-10-04T01:59:59+10:00",
            "2026-10-04",
            "2026-10-04T00:00:00+10:00",
            "2026-10-05T00:00:00+11:00",
        );
        assert_eq!(day.end_ms() - day.start_ms(), 23 * HOUR_MS);
    }

    #[test]
    fn new_yorks_november_change_makes_a_day_of_25_hours() {
        // 01:30 comes twice; the second is still the same day.
        let day = check(
            "America/New_York",
            "2026-11-01T01:30:00-05:00",
            "2026-11-01",
            "2026-11-01T00:00:00-04:00",
            "2026-11-02T00:00:00-05:00",
        );
        assert_eq!(day.end_ms() - day.start_ms(), 25 * HOUR_MS);
    }

    #[test]
    fn lord_howes_half_hour_change_makes_a_day_of_24_and_a_half_hours() {
        let day = check(
            "Australia/Lord_Howe",
            "2026-04-05T09:00:00+10:30",
            "2026-04-05",
            "2026-04-05T00:00:00+11:00",
            "2026-04-06T00:00:00+10:30",
        );
        assert_eq!(day.end_ms() - day.start_ms(), 24 * HOUR_MS + HOUR_MS / 2);
    }

    /// Santiago's clocks go on at midnight, so 6 September 2026 starts at
    /// 01:00; the last moment before it is still 5 September.
    #[test]
    fn a_day_whose_midnight_is_skipped_starts_at_one() {
        let day = check(
            "America/Santiago",
            "2026-09-06T01:00:00-03:00",
            "2026-09-06",
            "2026-09-06T01:00:00-03:00",
            "2026-09-07T00:00:00-03:00",
        );
        assert_eq!(day.end_ms() - day.start_ms(), 23 * HOUR_MS);
        let before = Day::in_zone("America/Santiago", day.start_ms() - 1).unwrap();
        assert_eq!(before.date(), date("2026-09-05"));
        assert_eq!(before.end_ms(), day.start_ms());
        assert_eq!(before.end_ms() - before.start_ms(), 24 * HOUR_MS);
    }

    /// St John's clocks went back at 00:01 from 1987 to 2011, so on
    /// 4 November 2007 the clock read 00:00 and then 23:01 of the day
    /// before. The day that holds an instant is the latest whose first
    /// moment has come: the repeated hour belongs to 4 November, which the
    /// clock reached first, and its midnight is the first of the two.
    #[test]
    fn a_clock_change_back_across_midnight_keeps_the_day_it_reached() {
        let day = check(
            "America/St_Johns",
            "2007-11-04T03:00:00Z",
            "2007-11-04",
            "2007-11-04T00:00:00-02:30",
            "2007-11-05T00:00:00-03:30",
        );
        assert_eq!(day.end_ms() - day.start_ms(), 25 * HOUR_MS);
        let before = Day::in_zone("America/St_Johns", day.start_ms() - 1).unwrap();
        assert_eq!((before.date(), before.end_ms()), (date("2007-11-03"), day.start_ms()));
    }

    /// Toronto's clocks jumped from 23:30 to 00:30 on 30 March 1919: the
    /// 31st began at the jump itself, the first moment its date was read,
    /// not at 01:00.
    #[test]
    fn a_jump_across_midnight_not_on_the_hour_starts_the_day_at_the_jump() {
        check(
            "America/Toronto",
            "1919-03-31T04:30:00Z",
            "1919-03-31",
            "1919-03-31T04:30:00Z",
            "1919-04-01T00:00:00-04:00",
        );
        let before = Day::in_zone("America/Toronto", at("1919-03-31T04:30:00Z") - 1).unwrap();
        assert_eq!(before.date(), date("1919-03-30"));
    }

    /// Every instant in a sweep lies in its day, and days follow on with
    /// no gap or overlap: across whole years of zones with clock changes of
    /// every kind, and minute by minute across St John's change.
    #[test]
    fn every_instant_lies_in_its_own_day() {
        let holds = |zone: &str, t: i64| {
            let day = Day::in_zone(zone, t).unwrap();
            assert!(day.start_ms() <= t && t < day.end_ms(), "{zone} at {t}: {day:?}");
            assert_eq!(Day::in_zone(zone, day.start_ms()).unwrap(), day, "{zone} at {t}: its start");
            let next = Day::in_zone(zone, day.end_ms()).unwrap();
            assert_eq!(next.start_ms(), day.end_ms(), "{zone} at {t}: the next day follows on");
            assert!(next.date() > day.date(), "{zone} at {t}: dates go forward");
        };
        let zones = [
            ("America/St_Johns", "2007-01-01T00:00:00Z"),
            ("Australia/Sydney", "2026-01-01T00:00:00Z"),
            ("Australia/Lord_Howe", "2026-01-01T00:00:00Z"),
            ("America/Santiago", "2026-01-01T00:00:00Z"),
            ("America/Havana", "2026-01-01T00:00:00Z"),
            ("Pacific/Apia", "2011-01-01T00:00:00Z"),
            ("America/Toronto", "1919-01-01T00:00:00Z"),
            ("America/Nassau", "1919-01-01T00:00:00Z"),
        ];
        for (zone, from) in zones {
            for step in 0..(366 * 24 * 60 / 7) {
                holds(zone, at(from) + step * 7 * 60_000 + step % 60_000);
            }
        }
        for minute in 0..(3 * 24 * 60) {
            holds("America/St_Johns", at("2007-11-03T00:00:00Z") + minute * 60_000);
        }
    }

    #[test]
    fn a_day_holds_its_start_but_not_its_end() {
        let day = Day::in_zone("Australia/Sydney", at("2026-04-05T00:00:00+11:00")).unwrap();
        assert_eq!(day.date(), date("2026-04-05"));
        let next = Day::in_zone("Australia/Sydney", day.end_ms()).unwrap();
        assert_eq!(next.date(), date("2026-04-06"));
        assert_eq!(next.start_ms(), day.end_ms());
    }

    /// Any date's midnight comes from the zone's rules, never by adding
    /// 24 hours: here a week across Sydney's April change.
    #[test]
    fn other_days_start_at_their_own_midnights() {
        let day = Day::in_zone("Australia/Sydney", at("2026-04-02T09:00:00+11:00")).unwrap();
        assert_eq!(day.start_of(date("2026-04-09")), at("2026-04-09T00:00:00+10:00"));
        assert_eq!(day.end_of(date("2026-04-04")), at("2026-04-05T00:00:00+11:00"));
        assert_eq!(day.start_of(date("2026-03-30")), at("2026-03-30T00:00:00+11:00"));
        assert_eq!(day.end_of(date("9999-12-31")), i64::MAX, "nothing after the last date");
    }

    #[test]
    fn the_utc_day_is_midnight_to_midnight() {
        let day = Day::utc(at("2026-04-05T23:59:59.999Z"));
        assert_eq!(day.date(), date("2026-04-05"));
        assert_eq!((day.start_ms(), day.end_ms()), (at("2026-04-05T00:00:00Z"), at("2026-04-06T00:00:00Z")));
        assert_eq!(day.local_day(), 20_548);
        assert_eq!(Day::utc(i64::MAX).date(), date("9999-12-31"));
        assert_eq!(Day::utc(i64::MIN).date(), date("0001-01-01"));
        assert_eq!(
            Day::in_zone("UTC", at("2026-04-05T12:00:00Z")).unwrap(),
            Day::utc(at("2026-04-05T12:00:00Z"))
        );
    }

    /// Names as devices give them: older names the database still links
    /// (one browser gives `Asia/Calcutta`), in any case.
    #[test]
    fn linked_names_are_known() {
        let now = at("2026-12-10T12:00:00Z");
        let old = Day::in_zone("Asia/Calcutta", now).unwrap();
        assert_eq!(old, Day::in_zone("Asia/Kolkata", now).unwrap());
        assert_eq!(old.start_ms(), at("2026-12-10T00:00:00+05:30"));
        assert_eq!(Day::in_zone("australia/sydney", now).unwrap().date(), date("2026-12-10"));
    }

    #[test]
    fn an_unknown_zone_is_refused_by_name() {
        for zone in ["Mars/Olympus_Mons", "", "Etc/Unknown", "+10:00", "Australia/Sydney "] {
            let refused = Day::in_zone(zone, 0);
            assert!(
                matches!(&refused, Err(CoreError::UnknownZone(name)) if name == zone),
                "{zone:?}: {refused:?}"
            );
        }
    }

    #[test]
    fn an_instant_outside_the_years_held_is_refused() {
        for ms in [i64::MIN, i64::MAX, at("0000-12-31T12:00:00Z")] {
            let refused = Day::in_zone("UTC", ms);
            assert!(matches!(refused, Err(CoreError::InvalidInput(_))), "{ms}: {refused:?}");
        }
        assert_eq!(Day::in_zone("UTC", at("9999-12-30T12:00:00Z")).unwrap().date(), date("9999-12-30"));
    }
}
