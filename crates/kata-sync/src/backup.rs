// SPDX-License-Identifier: AGPL-3.0-or-later
//! Daily backups in the sync folder: one export of the library a day, for
//! the newest 31 dates to appear. Days are UTC dates, so devices whose
//! clocks are right agree on them. Which dates are newest is the order this
//! device first saw them in, never the dates in their names, so a clock set
//! wrong only mislabels its own backups: it can't empty the history or stop
//! it moving. A date far from this device's own is reported as a clock that
//! looks wrong.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::io::{BufRead, BufReader, ErrorKind, Read};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use kata_core::store::Library;

use crate::folder::Folder;
use crate::transport::SyncError;

/// How many dates' backups are kept: the newest ones.
pub const KEEP_DATES: usize = 31;

const DAY_MS: i64 = 86_400_000;

/// A backup dated more than this many days after this device's today
/// means a clock looks wrong (allowing for midnight falling at different
/// moments on clocks a little apart).
const DOUBT_AHEAD_DAYS: i64 = 2;

/// A backup first seen dated more than this many days before this device's
/// today means a clock looks wrong (allowing for a device that wrote it
/// offline and uploaded it weeks later).
const DOUBT_BEHIND_DAYS: i64 = 35;

/// A day, as the number of days since 1 January 1970 (UTC).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Day(i64);

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = civil(self.0);
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

/// The order this device first saw each backup date in: the higher the
/// number, the newer. Kept in the library between sessions, so a restart
/// never ranks backups by their names again.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Seen(HashMap<Day, u32>);

impl Seen {
    /// Record that `day` was seen `order`th, as saved in the library under
    /// [`Self::saved`]'s key.
    pub fn restore(&mut self, key: &str, order: u32) {
        if let Ok(day) = key.parse() {
            self.0.insert(Day(day), order);
        }
    }

    /// Each date's key and order, to save in the library.
    pub fn saved(&self) -> impl Iterator<Item = (String, u32)> + '_ {
        self.0.iter().map(|(day, &order)| (day.0.to_string(), order))
    }

    /// Note the dates `present` in the folder: new ones after every known
    /// one, the earliest date first; dates gone are forgotten. The new ones.
    fn update(&mut self, present: &BTreeSet<Day>) -> Vec<Day> {
        self.0.retain(|day, _| present.contains(day));
        let mut next = self.0.values().max().map_or(0, |&n| n.saturating_add(1));
        let mut new = Vec::new();
        for &day in present {
            if let std::collections::hash_map::Entry::Vacant(e) = self.0.entry(day) {
                e.insert(next);
                next = next.saturating_add(1);
                new.push(day);
            }
        }
        new
    }

    /// The `n` dates seen last.
    fn newest(&self, n: usize) -> BTreeSet<Day> {
        let mut order: Vec<_> = self.0.iter().map(|(&day, &seen)| (seen, day)).collect();
        order.sort_unstable_by(|a, b| b.cmp(a));
        order.into_iter().take(n).map(|(_, day)| day).collect()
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
/// `KEEP_DATES` dates `seen` last and remove the rest. Today comes from
/// `now_ms`, the device's clock. Today's backup is written only by a
/// library that `holds` every event the folder claims, so the day's backup
/// misses no device's work. A library that doesn't writes a partial one,
/// and only when neither today nor yesterday has a backup, so a folder that
/// never catches up still gets one every other day.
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
    let path = backup_path(today);
    let mut done = Backup::default();
    let listed = folder.list("backups")?;
    let mut dates: BTreeSet<Day> = listed.iter().filter_map(|l| backup_day(&l.name)).collect();
    let first_look = seen.0.is_empty();
    let new = seen.update(&dates);
    done.clock_doubt = dates
        .iter()
        .rev()
        .find(|d| d.0 > today.0 + DOUBT_AHEAD_DAYS)
        .copied()
        .or_else(|| new.iter().find(|d| !first_look && d.0 < today.0 - DOUBT_BEHIND_DAYS).copied());
    let yesterday = dates.contains(&Day(today.0 - 1));
    let there = listed.iter().any(|l| format!("backups/{}", l.name) == path);
    let path = if holds {
        (!there).then_some(path)
    } else {
        (!yesterday && !dates.contains(&today)).then(|| partial_path(today))
    };
    let partial = !holds;
    if let Some(path) = path {
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        library.export(&mut gzip)?;
        let bytes = gzip.finish()?;
        match folder.create(&path, &bytes) {
            Ok(()) => {
                done.wrote = true;
                done.partial = partial;
                dates.insert(today);
                seen.update(&dates);
            }
            // Another device wrote today's first.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    let kept = seen.newest(KEEP_DATES);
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
