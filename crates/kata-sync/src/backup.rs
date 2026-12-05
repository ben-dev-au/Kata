// SPDX-License-Identifier: AGPL-3.0-or-later
//! Daily backups in the sync folder: one export of the library a day,
//! kept for the 7 dates to appear last and 4 older ones about a week apart.
//! Days are UTC dates, so devices whose clocks are right agree on them.
//! Which dates are newest is the order this device first saw them in, and
//! how old they are is counted from the day it first saw them, never from
//! the dates in their names. So a clock set wrong only mislabels its own
//! backups: it can't empty the history, and a date a clock running fast
//! took early gets a fresh backup when it comes. A new backup dated days
//! ahead is reported as a clock that looks wrong.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::io::{BufRead, BufReader, ErrorKind, Read};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use kata_core::store::Library;

use crate::folder::Folder;
use crate::transport::SyncError;

/// How many of the dates to appear last are kept, one a day.
pub const KEEP_NEWEST: usize = 7;

/// How many older dates are kept, one for each week of age after the
/// first: the oldest seen in each.
pub const KEEP_WEEKS: i64 = 4;

/// How many of the dates to appear last are remembered while missing from
/// the folder's listing, so a listing that misses some for a while doesn't
/// reorder them. Twice as many as the kept ones reach (the newest 7 and 4
/// weeks: 35 dates at one a day), for days with two.
const REMEMBER: usize = 70;

const DAY_MS: i64 = 86_400_000;

/// A new backup dated more than this many days after this device's today
/// means a clock looks wrong. The margin allows for midnight falling at
/// different moments on clocks a little apart.
const DOUBT_AHEAD_DAYS: i64 = 2;

/// A date first seen more than this many days before it came was written
/// early, by a clock running fast (or seen by one running slow): it gets a
/// fresh backup. The margin is as for [`DOUBT_AHEAD_DAYS`].
const EARLY_DAYS: i64 = 2;

/// A day, as the number of days since 1 January 1970 (UTC).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Day(i64);

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = civil(self.0);
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

/// How this device first saw each backup date: in what order (the higher,
/// the newer) and on which of its own days. Kept in the library between
/// sessions, so a restart never ranks backups by their names again.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Seen(HashMap<Day, Sighting>);

/// When this device first saw a backup date.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Sighting {
    order: u32,
    /// This device's day then, if known.
    on: Option<Day>,
}

/// What [`Seen`] keeps of a date, saved in the library as a count each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    /// Its place in the order.
    Order,
    /// This device's day when it first saw it.
    On,
}

impl Seen {
    /// Restore what [`Self::saved`] gave for a date's `key`.
    pub fn restore(&mut self, kept: Kept, key: &str, value: u32) {
        let Ok(day) = key.parse() else { return };
        let sighting = self.0.entry(Day(day)).or_default();
        match kept {
            Kept::Order => sighting.order = value,
            Kept::On => sighting.on = Some(Day(i64::from(value))),
        }
    }

    /// What to save in the library for each date: what it is, the date's
    /// key, and its value.
    pub fn saved(&self) -> impl Iterator<Item = (Kept, String, u32)> + '_ {
        self.0.iter().flat_map(|(day, s)| {
            let on = s.on.and_then(|on| u32::try_from(on.0).ok());
            [Some((Kept::Order, day.0.to_string(), s.order)), on.map(|on| (Kept::On, day.0.to_string(), on))]
                .into_iter()
                .flatten()
        })
    }

    /// Note the dates `present` in the folder, seen on `today`: new ones
    /// after every known one, the earliest date first, each first seen
    /// today or on its own date if that came before (so a first look at a
    /// folder takes backups to be as old as their names say). A date gone
    /// from the listing is kept while among the `REMEMBER` newest, so a
    /// listing that misses some for a while doesn't reorder them; older
    /// ones are forgotten. The new ones.
    fn update(&mut self, present: &BTreeSet<Day>, today: Day) -> Vec<Day> {
        self.follow_clock_back(today);
        let newest = self.newest(REMEMBER, |_| true);
        self.0.retain(|day, _| present.contains(day) || newest.contains(day));
        let mut next = self.0.values().map(|s| s.order).max().map_or(0, |n| n.saturating_add(1));
        let mut new = Vec::new();
        for &day in present {
            if let std::collections::hash_map::Entry::Vacant(e) = self.0.entry(day) {
                e.insert(Sighting { order: next, on: Some(day.min(today)) });
                next = next.saturating_add(1);
                new.push(day);
            }
        }
        new
    }

    /// Move every day dates were first seen on back by as far as this
    /// device's clock has gone back since (the latest of them is after
    /// `today`), so they stay as far apart from today as they were. A date
    /// its own clock took while running fast then counts as early.
    fn follow_clock_back(&mut self, today: Day) {
        let latest = self.0.values().filter_map(|s| s.on).max();
        if let Some(back) = latest.map(|on| on.0 - today.0).filter(|&back| back > 0) {
            for s in self.0.values_mut() {
                s.on = s.on.map(|on| Day(on.0 - back));
            }
        }
    }

    /// The dates of `present` whose backups are kept: the `KEEP_NEWEST`
    /// seen last, and of the others, the oldest in each of the `KEEP_WEEKS`
    /// weeks of age after the first, age counted from the day each was
    /// first seen. Keeping the oldest in each week lets one backup age
    /// through the weeks, so they stay about a week apart.
    fn kept(&self, present: &BTreeSet<Day>, today: Day) -> BTreeSet<Day> {
        let mut order: Vec<_> =
            present.iter().map(|day| (self.0.get(day).map_or(0, |s| s.order), *day)).collect();
        order.sort_unstable_by(|a, b| b.cmp(a));
        let mut kept: BTreeSet<Day> = order.iter().take(KEEP_NEWEST).map(|&(_, day)| day).collect();
        let mut weeks: HashMap<i64, (i64, Day)> = HashMap::new();
        for &(_, day) in order.iter().skip(KEEP_NEWEST) {
            let age = today.0 - self.0.get(&day).and_then(|s| s.on).unwrap_or(today).0;
            let week = age.div_euclid(7);
            if (1..=KEEP_WEEKS).contains(&week) {
                let oldest = weeks.entry(week).or_insert((age, day));
                // The oldest, and of those seen the same day the earliest date.
                if (age, std::cmp::Reverse(day)) > (oldest.0, std::cmp::Reverse(oldest.1)) {
                    *oldest = (age, day);
                }
            }
        }
        kept.extend(weeks.into_values().map(|(_, day)| day));
        kept
    }

    /// The `n` dates seen last, of those `among` takes.
    fn newest(&self, n: usize, among: impl Fn(&Day) -> bool) -> BTreeSet<Day> {
        let mut order: Vec<_> =
            self.0.iter().filter(|(day, _)| among(day)).map(|(&day, s)| (s.order, day)).collect();
        order.sort_unstable_by(|a, b| b.cmp(a));
        order.into_iter().take(n).map(|(_, day)| day).collect()
    }

    /// Note that this device wrote `today`'s backup: the newest to appear,
    /// and the date's own now, however early it was first seen.
    fn written(&mut self, today: Day) {
        let top = self.0.iter().filter(|(day, _)| **day != today).map(|(_, s)| s.order).max();
        let s = self.0.entry(today).or_default();
        if let Some(top) = top.filter(|&top| s.order <= top) {
            s.order = top.saturating_add(1);
        }
        s.on = Some(today);
    }

    /// Whether `day` was first seen more than `EARLY_DAYS` before it came:
    /// its backups were written early, so may hold none of that day's work.
    fn early(&self, day: Day) -> bool {
        self.0.get(&day).and_then(|s| s.on).is_some_and(|on| on.0 < day.0 - EARLY_DAYS)
    }
}

/// What a backup step did.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Backup {
    /// Whether it wrote today's backup, full or partial.
    pub wrote: bool,
    /// Whether what it wrote was a partial one.
    pub partial: bool,
    /// How many old backups it removed.
    pub removed: u32,
    /// A backup's date that says some device's clock looks wrong.
    pub clock_doubt: Option<Day>,
}

/// The UTC day a wall clock reading falls on.
#[must_use]
pub fn day_of(ms: i64) -> Day {
    Day(ms.div_euclid(DAY_MS))
}

/// `backups/<yyyy-mm-dd>.jsonl.gz`: the library's export, gzip-compressed.
#[must_use]
pub fn backup_path(day: Day) -> String {
    let (y, m, d) = civil(day.0);
    format!("backups/{y:04}-{m:02}-{d:02}{SUFFIX}")
}

/// What every backup's name ends with.
const SUFFIX: &str = ".jsonl.gz";

/// A backup file's export, as lines to import (`Library::import_export`).
pub fn reader<R: Read>(file: R) -> impl BufRead {
    BufReader::new(GzDecoder::new(file))
}

/// `backups/<yyyy-mm-dd> fresh.jsonl.gz` (or `fresh partial`, for a
/// partial one): a day's backup written when the date's own was written
/// early, by a clock running fast or seen early by one running slow. It
/// counts as a copy of the day's, so it expires with it.
#[must_use]
pub fn fresh_path(day: Day, partial: bool) -> String {
    let kind = if partial { " fresh partial" } else { " fresh" };
    backup_path(day).replace(SUFFIX, &format!("{kind}{SUFFIX}"))
}

/// `backups/<yyyy-mm-dd> partial.jsonl.gz`: a day's backup by a device that
/// didn't hold every event the folder claimed. It counts as a copy of the
/// day's, so it expires with it, and the full backup can still be written.
#[must_use]
pub fn partial_path(day: Day) -> String {
    backup_path(day).replace(SUFFIX, &format!(" partial{SUFFIX}"))
}

/// The day a name in `backups/` is for: Kata's own name, a partial one
/// (`2026-12-05 partial.jsonl.gz`), or a provider's conflict copy of either,
/// its copy text before the first dot (`2026-12-05 2.jsonl.gz`) or the last
/// (`2026-12-05.jsonl 2.gz`), so they all expire with their date.
fn backup_day(name: &str) -> Option<Day> {
    let (rest, last_copy) = name.strip_suffix(".gz")?.split_once(".jsonl")?;
    let (date, copy) = rest.split_at_checked(10)?;
    if ![copy, last_copy].iter().all(|c| c.is_empty() || c.starts_with(' ')) {
        return None;
    }
    let mut parts = date.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if y.len() != 4 || m.len() != 2 || d.len() != 2 || !date.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    let (y, m, d) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let day = days_from_civil(y, m, d)?;
    (civil(day) == (y, m, d)).then_some(Day(day))
}

/// Write today's backup unless one exists, then keep the backups of the
/// dates [`Seen::kept`] picks and remove the rest. Today comes from
/// `now_ms`, the device's clock. A backup under today's name that this
/// device saw days early holds none of today's work, so a fresh one is
/// written beside it. Today's backup is written only by a library that
/// `holds` every event the folder claims, so the day's backup misses no
/// device's work. A library that doesn't writes a partial one, and only
/// when neither today nor yesterday has a backup, so a folder that never
/// catches up still gets one every other day.
///
/// # Errors
/// Folder or database errors.
pub fn back_up<F: Folder + ?Sized>(
    folder: &F,
    library: &Library,
    now_ms: i64,
    holds: bool,
    seen: &mut Seen,
) -> Result<Backup, SyncError> {
    let today = day_of(now_ms);
    let mut done = Backup::default();
    let listed = folder.list("backups")?;
    let mut dates: BTreeSet<Day> = listed.iter().filter_map(|l| backup_day(&l.name)).collect();
    let new = seen.update(&dates, today);
    done.clock_doubt = new.iter().rev().find(|d| d.0 > today.0 + DOUBT_AHEAD_DAYS).copied();
    let there = |path: &str| listed.iter().any(|l| format!("backups/{}", l.name) == path);
    // A date has a backup of its own unless all it has was written early.
    let backed_up = |day: Day| {
        dates.contains(&day)
            && (!seen.early(day) || there(&fresh_path(day, false)) || there(&fresh_path(day, true)))
    };
    let partial = !holds;
    let path = if partial && (backed_up(today) || backed_up(Day(today.0 - 1))) {
        None
    } else {
        let own = if partial { partial_path(today) } else { backup_path(today) };
        let fresh = fresh_path(today, partial);
        if !there(&own) {
            Some(own)
        } else if seen.early(today) && !there(&fresh) {
            Some(fresh)
        } else {
            None
        }
    };
    if let Some(path) = path {
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        library.export(&mut gzip)?;
        let bytes = gzip.finish()?;
        match folder.create(&path, &bytes) {
            Ok(()) => {
                done.wrote = true;
                done.partial = partial;
                dates.insert(today);
                seen.update(&dates, today);
                seen.written(today);
            }
            // Another device wrote today's first.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    let kept = seen.kept(&dates, today);
    for entry in listed {
        // One that can't be removed (a name the folder refuses, a folder
        // under a backup's name) stays; the others still go.
        if backup_day(&entry.name).is_some_and(|day| !kept.contains(&day))
            && folder.remove(&format!("backups/{}", entry.name)).is_ok()
        {
            done.removed += 1;
        }
    }
    Ok(done)
}

/// Year, month and day of a day number (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    // `d` is 1 to 31 and `m` 1 to 12 by construction.
    (y, u32::try_from(m).unwrap_or(1), u32::try_from(d).unwrap_or(1))
}

/// The day number of a date, if the month is 1 to 12 and the day 1 to 31.
fn days_from_civil(y: i64, m: u32, d: u32) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for days in -800_000..800_000 {
            let (y, m, d) = civil(days);
            assert_eq!(days_from_civil(y, m, d), Some(days));
        }
    }

    #[test]
    fn only_real_dates_and_their_copies_are_backups() {
        assert_eq!(backup_day("2026-12-05.jsonl.gz"), days_from_civil(2026, 12, 5).map(Day));
        assert!(backup_day("2026-12-05 2.jsonl.gz").is_some());
        assert!(backup_day("2026-12-05 partial.jsonl.gz").is_some());
        // Copies named by splitting at the last dot, as macOS does.
        assert_eq!(backup_day("2026-12-05.jsonl 2.gz"), days_from_civil(2026, 12, 5).map(Day));
        assert!(backup_day("2026-12-05 partial.jsonl copy.gz").is_some());
        for odd in [
            "2026-02-30.jsonl.gz",
            "2026-13-01.jsonl.gz",
            "26-12-05.jsonl.gz",
            "2026-12-5.jsonl.gz",
            "2026-12-05x.jsonl.gz",
            "2026-12-05.jsonl",
            "2026-12-05.jsonlx.gz",
            "2026-12-05.jsonl.gz.gz",
            "notes.txt",
            "+026-12-05.jsonl.gz",
        ] {
            assert_eq!(backup_day(odd), None, "{odd}");
        }
    }
}
