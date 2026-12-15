// SPDX-License-Identifier: AGPL-3.0-or-later
//! Daily backups in the sync folder: one export of the library a day,
//! keeping the 7 backups to appear last and 4 older ones about a week
//! apart. Days are UTC dates, so devices whose clocks are right agree on
//! them. Which backups are newest, and how old each is, comes from the
//! order this device saw them appear (seven to a week at one a day), or,
//! for ones it never saw appear, from the gaps between their dates; never
//! from its clock. So no clock set wrong can empty the history, though
//! while one is, there are more backups a day and the 11 reach less far
//! back. A date a clock running fast took early gets a fresh backup when it
//! comes. A new backup dated days ahead is reported as a clock that looks
//! wrong.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::io::{self, BufRead, BufReader, ErrorKind, Read};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use kata_core::clock::WallClock;
use kata_core::store::Library;

use crate::folder::{Folder, Listed};
use crate::format::MAX_FILE;
use crate::transport::{DOWNLOADING_PATIENCE, SyncError, seen_counts, seen_from_counts};

/// How many of the backups to appear last are kept.
pub const KEEP_NEWEST: usize = 7;

/// How many older backups are kept, one for each week of age after the
/// first (a week being seven backups appearing): the oldest in each.
pub const KEEP_WEEKS: u32 = 4;

const DAY_MS: i64 = 86_400_000;

/// Orders at or above this are taken as damaged when restored, so one bad
/// count can't pin every later backup to the same place.
const MAX_ORDER: u32 = 1 << 31;

/// The days a restored date may fall on: the years 0 to 9999. Any other is
/// damaged.
const DAYS: std::ops::RangeInclusive<i64> = -719_528..=2_932_896;

/// The order of a backup restored without a sound one; it is dropped, so
/// the backup counts as new.
const UNKNOWN: u32 = u32::MAX;

/// A new backup dated more than this many days after this device's today
/// means a clock looks wrong. The margin allows for midnight falling at
/// different moments on clocks a little apart.
const DOUBT_AHEAD_DAYS: i64 = 2;

/// A date first seen more than this many days before it came was written
/// early, by a clock running fast (or seen by one running slow): it gets a
/// fresh backup. The margin is as for [`DOUBT_AHEAD_DAYS`].
const EARLY_DAYS: i64 = 2;

/// How far before a known date listed a backup first seen while this
/// device first looks is placed by its date: as far back as any is kept.
const WINDOW_DAYS: i64 = 7 * (KEEP_WEEKS as i64 + 1);

/// How long after it first lists a backup this device places those it sees
/// late by their dates: time for a provider to list the whole folder, and
/// too short for a device whose clock runs slow to write many, which it
/// would take for late.
const FIRST_LOOK_MS: i64 = 6 * 60 * 60 * 1000;

/// How many backups seen late at once are taken for ones a first listing
/// left out: a device writes one at a time, so one alone, dated early, is
/// more likely a new one from a device whose clock runs slow.
const MIN_LATE: usize = 2;

/// The first listing's time is kept to the minute.
const MINUTE_MS: i64 = 60 * 1000;

/// A day, as the number of days since 1 January 1970 (UTC).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Day(i64);

impl Day {
    /// The day `date` names, written `yyyy-mm-dd` exactly.
    pub(crate) fn parse(date: &str) -> Option<Self> {
        let mut parts = date.split('-');
        let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some()
            || y.len() != 4
            || m.len() != 2
            || d.len() != 2
            || !date.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        {
            return None;
        }
        let (y, m, d) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
        let day = days_from_civil(y, m, d)?;
        (civil(day) == (y, m, d)).then_some(Self(day))
    }

    /// The days from `earlier` to this one.
    pub(crate) const fn since(self, earlier: Self) -> i64 {
        self.0 - earlier.0
    }

    /// The day `n` days after 1 January 1970.
    pub(crate) const fn from_number(n: i64) -> Self {
        Self(n)
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = civil(self.0);
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

/// A backup in the folder as [`Seen`] tracks it: its date, and whether it
/// is a fresh copy (written when the date's own was written early). A fresh
/// copy appears days after the date's own, so it ages on its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Entry {
    day: Day,
    fresh: bool,
}

/// How this device first saw each backup: in what order (the higher, the
/// newer) and, for a date's own, on which of its own days. Kept in the
/// library between sessions, so a restart never ranks backups by their
/// names again.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Seen(HashMap<Entry, Sighting>, Checks, Option<i64>);

/// Backups read this session to see whether they read whole: those that
/// did, and the rounds spent on each that didn't yet, counted apart while
/// the provider says it is fetching the file, so a slow download doesn't
/// use up the ordinary wait. Not kept between sessions; a restart reads
/// them again.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Checks {
    whole: HashSet<String>,
    failing: HashMap<String, u32>,
    fetching: HashMap<String, u32>,
}

/// What reading a backup gave.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Judged {
    Whole,
    /// Not whole yet: perhaps still arriving.
    Waiting,
    /// Not whole after `BACKUP_PATIENCE` rounds.
    Damaged,
}

/// Rounds a backup that doesn't read whole is waited on, as it may still
/// be arriving, before it is taken for damaged.
const BACKUP_PATIENCE: u32 = 20;

/// What a day's backup written again, as the first under its name never
/// read whole, adds to that name: `2026-12-05 again.jsonl.gz`.
const AGAIN: &str = " again";

/// When this device first saw a backup.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Sighting {
    /// Its place, or `UNKNOWN` while a restore hasn't given a sound one.
    order: u32,
    /// This device's day then, if known: for a date's own, to tell when it
    /// was written early.
    on: Option<Day>,
}

/// What [`Seen`] keeps of a date, saved in the library as a count each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    /// Its own backup's place in the order.
    Order,
    /// This device's day when it first saw the date's own backup.
    On,
    /// Its fresh copy's place in the order.
    FreshOrder,
    /// The minute, by this device's clock, when it first listed a backup.
    Since,
}

impl Seen {
    /// Restore what [`Self::saved`] gave for a date's `key`.
    pub fn restore(&mut self, kept: Kept, key: &str, value: u32) {
        if kept == Kept::Since {
            self.2 = Some(i64::from(value) * MINUTE_MS);
            return;
        }
        let Some(day) = key.parse().ok().filter(|day| DAYS.contains(day)) else { return };
        // An order this high is damaged: orders grow by a few a day.
        if kept != Kept::On && value >= MAX_ORDER {
            return;
        }
        let entry = Entry { day: Day(day), fresh: kept == Kept::FreshOrder };
        let sighting = self.0.entry(entry).or_insert(Sighting { order: UNKNOWN, on: None });
        match kept {
            Kept::Order | Kept::FreshOrder => sighting.order = value,
            Kept::On => sighting.on = Some(Day(i64::from(value))),
            Kept::Since => {}
        }
    }

    /// What to save in the library for each date: what it is, the date's
    /// key, and its value.
    pub fn saved(&self) -> impl Iterator<Item = (Kept, String, u32)> + '_ {
        let since = self
            .2
            .and_then(|ms| u32::try_from(ms / MINUTE_MS).ok())
            .map(|minute| (Kept::Since, String::new(), minute));
        since.into_iter().chain(self.0.iter().flat_map(|(entry, s)| {
            let key = entry.day.0.to_string();
            let order = if entry.fresh { Kept::FreshOrder } else { Kept::Order };
            let on = s.on.and_then(|on| u32::try_from(on.0).ok());
            [Some((order, key.clone(), s.order)), on.map(|on| (Kept::On, key, on))].into_iter().flatten()
        }))
    }

    /// Whether the backup `listed` reads whole: a gzip stream that decodes
    /// to its end, its checksum right. Each is read once a session if it
    /// does, and once a round, for `BACKUP_PATIENCE` rounds, if not
    /// (`DOWNLOADING_PATIENCE` while the provider says it is fetching the
    /// file, as for any file).
    fn judge<F: Folder + ?Sized>(&mut self, folder: &F, listed: &Listed) -> Judged {
        let path = format!("backups/{}", listed.name);
        let checks = &mut self.1;
        if checks.whole.contains(&path) {
            return Judged::Whole;
        }
        let (counts, patience) = if listed.downloading {
            (&mut checks.fetching, DOWNLOADING_PATIENCE)
        } else {
            (&mut checks.failing, BACKUP_PATIENCE)
        };
        if counts.get(&path).is_some_and(|&n| n >= patience) {
            return Judged::Damaged;
        }
        if !listed.ready {
            let _ = folder.request(&path);
        } else if folder.read(&path, MAX_FILE).is_ok_and(|bytes| reads_whole(&bytes)) {
            checks.whole.insert(path);
            return Judged::Whole;
        }
        let rounds = counts.entry(path).or_insert(0);
        *rounds += 1;
        if *rounds < patience { Judged::Waiting } else { Judged::Damaged }
    }

    /// Note the backups `present` in the folder at `now_ms`, and return
    /// the dates of new backups of their own. A new one goes after every
    /// known one, the earliest date first: this device saw it appear. But
    /// within `FIRST_LOOK_MS` of this device first listing a backup, when
    /// most listed are known and `MIN_LATE` or more never seen before are
    /// dated before a known one listed (by up to `WINDOW_DAYS`), they were
    /// there before it looked, its first listing showing only some: they
    /// are placed by their dates among the known ones, so devices that
    /// first saw different ones settle on one order. When most listed are
    /// new (a first look, a device back after days or months), this device
    /// never saw them appear: the gaps between their dates (a week at most
    /// each, from the newest known one's) stand in for the backups it
    /// missed, so they keep their spacing; if some are dated before a known
    /// one also listed, every listed one is placed afresh that way, and a
    /// remembered one missing from the listing keeps its place, which may
    /// then rank it oldest until it ages out. A date's own backup is first
    /// seen today, or on its date if that came before. One gone from the
    /// listing is remembered while this device would still keep it, so a
    /// listing that misses some for a while doesn't reorder them. Any
    /// other, like one this device removes (`forget`), is forgotten and
    /// counts as new if it comes back: a device whose clock differs may
    /// write a date's backup again after it aged out, and taking it for the
    /// old one would remove it every round. Backups put back or hidden
    /// just as they aged out then hold newest places until they age through.
    fn update(&mut self, present: &BTreeSet<Entry>, now_ms: i64) -> Vec<Day> {
        let today = day_of(now_ms);
        self.0.retain(|_, s| s.order != UNKNOWN);
        self.follow_clock_back(today);
        let keep = self.kept(&self.0.keys().copied().collect());
        self.0.retain(|entry, _| present.contains(entry) || keep.contains(entry));
        let new: Vec<Entry> = present.iter().filter(|entry| !self.0.contains_key(entry)).copied().collect();
        let unseen = new.len() > present.len() - new.len();
        // Compare with listed known ones only: a remembered one's date may
        // be far from the folder's, beside a clock that differs.
        let newest_listed =
            present.iter().filter(|known| self.0.contains_key(known)).map(|known| known.day).max();
        // A clock gone back since ends the first look. When most listed are
        // new, they are placed afresh below instead.
        let first_look = self.2.is_some_and(|first| (0..=FIRST_LOOK_MS).contains(&(now_ms - first)));
        let (late, after): (Vec<Entry>, Vec<Entry>) = new.iter().partition(|entry| {
            first_look
                && !unseen
                && !entry.fresh
                && newest_listed.is_some_and(|day| entry.day < day && day.0 - entry.day.0 <= WINDOW_DAYS)
        });
        if self.2.is_none() && !present.is_empty() {
            self.2 = Some(now_ms);
        }
        let (late, after) = if late.len() >= MIN_LATE { (late, after) } else { (Vec::new(), new.clone()) };
        // The latest first, so each earlier one finds its neighbours placed.
        for &entry in late.iter().rev() {
            self.place_by_date(entry, today);
        }
        let afresh = unseen && after.iter().any(|entry| newest_listed.is_some_and(|day| day > entry.day));
        let top = self.0.iter().map(|(entry, s)| (s.order, *entry)).max();
        let mut next = top.map_or(0, |(order, _)| order.saturating_add(1));
        let mut last = top.map(|(_, entry)| entry.day).filter(|_| !afresh);
        for &entry in if afresh { present.iter().collect::<Vec<_>>() } else { after.iter().collect() } {
            if let Some(last) = last.filter(|_| unseen) {
                next = next.saturating_add(gap(last, entry.day) - 1);
            }
            let on = self.0.get(&entry).map_or((!entry.fresh).then_some(entry.day.min(today)), |s| s.on);
            self.0.insert(entry, Sighting { order: next, on });
            next = next.saturating_add(1);
            last = Some(entry.day);
        }
        new.into_iter().filter(|entry| !entry.fresh).map(|entry| entry.day).collect()
    }

    /// Forget `entry`, whose every file this device removed: written
    /// again before the next listing, it is new.
    fn forget(&mut self, entry: Entry) {
        self.0.remove(&entry);
    }

    /// Place `entry`, a date's own backup seen late, by its date: after the
    /// known own backup placed last of those dated no later, by the gap
    /// between their dates if there is room, or else just after it; or
    /// before the first, by the gap. Known ones move up to make room.
    /// Fresh copies are no guide, as they appear days after their dates.
    fn place_by_date(&mut self, entry: Entry, today: Day) {
        let own: Vec<(u32, Entry)> =
            self.0.iter().filter(|(e, _)| !e.fresh).map(|(e, s)| (s.order, *e)).collect();
        let before = own.iter().filter(|(_, e)| e.day <= entry.day).max();
        let order = match before {
            Some(&(at, known)) => {
                let after = self.0.values().filter(|s| s.order > at).map(|s| s.order).min();
                let want = gap(known.day, entry.day);
                match after {
                    Some(next) if next - at > 1 => at + want.min(next - at - 1),
                    Some(_) => {
                        self.make_room(at + 1, 1);
                        at + 1
                    }
                    None => at.saturating_add(want),
                }
            }
            None => match own.iter().min() {
                Some(&(at, first)) => {
                    let want = gap(entry.day, first.day);
                    if at >= want {
                        at - want
                    } else {
                        self.make_room(0, want - at);
                        0
                    }
                }
                None => 0,
            },
        };
        self.0.insert(entry, Sighting { order, on: Some(entry.day.min(today)) });
    }

    /// Move every placed backup from `from` on up by `by`.
    fn make_room(&mut self, from: u32, by: u32) {
        for s in self.0.values_mut().filter(|s| s.order >= from) {
            s.order = s.order.saturating_add(by);
        }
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

    /// The backups of `present` that are kept: the `KEEP_NEWEST` seen last,
    /// and of the others, the oldest in each of the `KEEP_WEEKS` weeks of
    /// age after the first. A backup's age is how many backups this device
    /// has seen appear since (seven to a week at one a day), so no clock
    /// can change it. Keeping the oldest in each week lets one backup age
    /// through the weeks, so they stay about a week apart.
    fn kept(&self, present: &BTreeSet<Entry>) -> BTreeSet<Entry> {
        let top = self.0.values().map(|s| s.order).max().unwrap_or(0);
        let mut order: Vec<_> =
            present.iter().map(|entry| (self.0.get(entry).map_or(top, |s| s.order), *entry)).collect();
        order.sort_unstable_by(|a, b| b.cmp(a));
        let mut kept: BTreeSet<Entry> = order.iter().take(KEEP_NEWEST).map(|&(_, entry)| entry).collect();
        let mut weeks: HashMap<u32, (u32, Entry)> = HashMap::new();
        for &(seen, entry) in order.iter().skip(KEEP_NEWEST) {
            let week = (top - seen) / 7;
            if (1..=KEEP_WEEKS).contains(&week) {
                // Sorted newest first, so the last in each week is its oldest.
                weeks.insert(week, (seen, entry));
            }
        }
        kept.extend(weeks.into_values().map(|(_, entry)| entry));
        kept
    }

    /// Whether `day`'s own backup was first seen more than `EARLY_DAYS`
    /// before the day came: it was written early, so may hold none of that
    /// day's work.
    fn early(&self, day: Day) -> bool {
        self.0
            .get(&Entry { day, fresh: false })
            .and_then(|s| s.on)
            .is_some_and(|on| on.0 < day.0 - EARLY_DAYS)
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
    /// Today's backup, if it is there but doesn't read whole.
    pub unread: Option<Unread>,
}

/// Today's backup that is there but doesn't read whole.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unread {
    /// Not yet: it may still be arriving, so none is written over it
    /// meanwhile.
    Arriving,
    /// Never, under its name or its second: the day has no backup that
    /// would restore.
    Damaged,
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
/// counts as a backup of its own, and ages as one.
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

/// The backup a file in `backups/` is: its date, and whether it is a fresh
/// copy (` fresh`, ` fresh partial`, or a copy of either).
fn backup_entry(name: &str) -> Option<Entry> {
    let day = backup_day(name)?;
    // `backup_day` checked the name starts with a 10-byte ASCII date.
    let fresh = name[10..].strip_prefix(" fresh").is_some_and(|rest| rest.starts_with([' ', '.']));
    Some(Entry { day, fresh })
}

/// The day a name in `backups/` is for: Kata's own name, a partial or
/// fresh one (`2026-12-05 partial.jsonl.gz`), or a provider's conflict
/// copy of any of them, its copy mark before the first dot
/// (`2026-12-05 2.jsonl.gz`) or the last (`2026-12-05.jsonl 2.gz`), so
/// they all expire with their date. Any other name is someone's own file.
fn backup_day(name: &str) -> Option<Day> {
    let (rest, last_copy) = name.strip_suffix(".gz")?.split_once(".jsonl")?;
    let (date, kind_and_copy) = rest.split_at_checked(10)?;
    let copy = [" fresh partial", " fresh", " partial"]
        .iter()
        .find_map(|kind| kind_and_copy.strip_prefix(kind))
        .unwrap_or(kind_and_copy);
    let copy = copy.strip_prefix(AGAIN).unwrap_or(copy);
    if ![copy, last_copy].iter().all(|c| c.is_empty() || crate::format::is_copy_mark(c)) {
        return None;
    }
    Day::parse(date)
}

/// Write today's backup unless one exists, then keep the backups
/// [`Seen::kept`] picks and remove the rest. Today comes from `now_ms`, the
/// device's clock. A backup under today's name that this device saw days
/// early may hold none of today's work, so a fresh one is written instead,
/// which counts as a backup of its own; a fresh one already there stands
/// for the day. Today's backup is written only by a library that `holds`
/// every event the folder claims, so the day's backup misses no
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
    let mut present: BTreeSet<Entry> = listed.iter().filter_map(|l| backup_entry(&l.name)).collect();
    let new = seen.update(&present, now_ms);
    done.clock_doubt = new.iter().rev().find(|d| d.0 > today.0 + DOUBT_AHEAD_DAYS).copied();
    // Today's and yesterday's backups count only once one of their files
    // reads whole, or while one may still be arriving.
    let mut judged = HashMap::new();
    let mut usable = BTreeSet::new();
    for l in &listed {
        if let Some(entry) = backup_entry(&l.name).filter(|e| e.day == today || e.day.0 == today.0 - 1) {
            let judgement = seen.judge(folder, l);
            if judgement != Judged::Damaged {
                usable.insert(entry);
            }
            judged.insert(format!("backups/{}", l.name), judgement);
        }
    }
    // A date has a backup of its own: a fresh copy, or one not written early.
    let backed_up = |day: Day| {
        usable.contains(&Entry { day, fresh: true })
            || (usable.contains(&Entry { day, fresh: false }) && !seen.early(day))
    };
    let partial = !holds;
    // Today's backup, fresh if the date's own was written early. One that
    // doesn't hold everything waits for a day with none of its own before.
    let path = if partial && (backed_up(today) || backed_up(Day(today.0 - 1))) {
        None
    } else if seen.early(today) || present.contains(&Entry { day: today, fresh: true }) {
        // A fresh one there means another device saw the date's own early;
        // the own written again would be removed as old there.
        Some(fresh_path(today, partial))
    } else {
        Some(if partial { partial_path(today) } else { backup_path(today) })
    };
    // One already there stands unless it never reads whole; then the day's
    // backup goes under a second name, once.
    let path = path.and_then(|path| {
        let path = match judged.get(&path) {
            None if !listed.iter().any(|l| format!("backups/{}", l.name) == path) => return Some(path),
            Some(Judged::Damaged) => path.replace(SUFFIX, &format!("{AGAIN}{SUFFIX}")),
            Some(Judged::Waiting) => {
                done.unread = Some(Unread::Arriving);
                return None;
            }
            _ => return None,
        };
        match judged.get(&path) {
            None => Some(path),
            Some(Judged::Waiting) => {
                done.unread = Some(Unread::Arriving);
                None
            }
            Some(Judged::Damaged) => {
                done.unread = Some(Unread::Damaged);
                None
            }
            Some(Judged::Whole) => None,
        }
    });
    if let Some(path) = path {
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        library.export(&mut gzip)?;
        let bytes = gzip.finish()?;
        match folder.create(&path, &bytes) {
            Ok(()) => {
                done.wrote = true;
                done.partial = partial;
                present.extend(backup_entry(path.trim_start_matches("backups/")));
                seen.update(&present, now_ms);
            }
            // Another device wrote today's first.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    let kept = seen.kept(&present);
    let (mut removed, mut stayed) = (HashSet::new(), HashSet::new());
    for (name, entry) in listed.iter().filter_map(|l| Some((&l.name, backup_entry(&l.name)?))) {
        if kept.contains(&entry) {
            continue;
        }
        // One that can't be removed (a name the folder refuses, a folder
        // under a backup's name) stays; the others still go.
        if folder.remove(&format!("backups/{name}")).is_ok() {
            done.removed += 1;
            removed.insert(entry);
        } else {
            stayed.insert(entry);
        }
    }
    for entry in removed.difference(&stayed) {
        seen.forget(*entry);
    }
    Ok(done)
}

/// The days from `from` to `to`, as a step in the order: 1 to 7.
fn gap(from: Day, to: Day) -> u32 {
    u32::try_from(to.0.saturating_sub(from.0).clamp(1, 7)).unwrap_or(1)
}

/// Whether `bytes` are a whole gzip stream holding something.
fn reads_whole(bytes: &[u8]) -> bool {
    io::copy(&mut GzDecoder::new(bytes), &mut io::sink()).is_ok_and(|n| n > 0)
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

/// What a backup file is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum BackupKind {
    /// The day's own, or a copy of it.
    Own,
    /// Written fresh, as the day's own was written early.
    Fresh,
    /// By a device that didn't hold everything the folder claimed.
    Partial,
}

/// A backup in `backups/`, as listed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BackupFile {
    pub day: Day,
    pub kind: BackupKind,
    /// Its name in `backups/`.
    pub name: String,
    pub len: u64,
    /// Whether it can be read now: false for one the cloud provider has
    /// listed but not downloaded yet.
    pub ready: bool,
}

/// The backups in `folder`'s `backups/`, newest day first, each day's own
/// before its fresh and partial ones. Other files there are left out.
///
/// # Errors
/// Folder errors.
pub fn list_backups<F: Folder + ?Sized>(folder: &F) -> io::Result<Vec<BackupFile>> {
    folder.round_begins();
    let listed = folder.list("backups");
    folder.round_ends();
    let mut found: Vec<BackupFile> = listed?
        .into_iter()
        .filter_map(|listed| {
            let day = backup_day(&listed.name)?;
            let rest = &listed.name[10..];
            let kind = if rest.starts_with(" fresh partial") || rest.starts_with(" partial") {
                BackupKind::Partial
            } else if rest.starts_with(" fresh") {
                BackupKind::Fresh
            } else {
                BackupKind::Own
            };
            Some(BackupFile { day, kind, name: listed.name, len: listed.len, ready: listed.ready })
        })
        .collect();
    found.sort_by(|a, b| b.day.cmp(&a.day).then(a.kind.cmp(&b.kind)).then_with(|| a.name.cmp(&b.name)));
    Ok(found)
}

/// Where a library kept on this device only keeps what its backups have
/// seen, among its counts: no sync folder's place is a bare word.
const DEVICE_PLACE: &str = "this device";

/// Daily backups for a library that syncs through no folder: kept in
/// `backups/` of a folder of its own, picked and aged as a sync folder's
/// are, with what they have seen kept in the library's counts.
pub struct DeviceBackups<F: Folder> {
    folder: F,
    wall: Box<dyn WallClock + Send>,
    /// Read from the library's counts on the first step.
    seen: Option<Seen>,
}

impl<F: Folder> DeviceBackups<F> {
    /// Backups in `folder`'s `backups/`, dated by `wall`.
    pub fn new(folder: F, wall: Box<dyn WallClock + Send>) -> Self {
        DeviceBackups { folder, wall, seen: None }
    }

    /// Write today's backup unless there is one, and age the rest out.
    ///
    /// # Errors
    /// Folder or database errors.
    pub fn back_up(&mut self, library: &mut Library) -> Result<Backup, SyncError> {
        self.folder.round_begins();
        let done = self.back_up_in_round(library);
        self.folder.round_ends();
        done
    }

    /// `back_up`, between the folder's `round_begins` and `round_ends`.
    fn back_up_in_round(&mut self, library: &mut Library) -> Result<Backup, SyncError> {
        let all = library.sync_counts()?;
        let mut seen = self.seen.take().unwrap_or_else(|| seen_from_counts(&all, DEVICE_PLACE));
        let done = back_up(&self.folder, library, self.wall.now_ms(), true, &mut seen);
        let counts: HashMap<String, u32> = seen_counts(&seen, DEVICE_PLACE).collect();
        let ours = seen_from_counts(&all, DEVICE_PLACE);
        let removed: Vec<String> =
            seen_counts(&ours, DEVICE_PLACE).map(|(k, _)| k).filter(|k| !counts.contains_key(k)).collect();
        let changed: HashMap<String, u32> =
            counts.into_iter().filter(|(k, n)| all.get(k) != Some(n)).collect();
        library.update_sync_counts(&changed, &removed)?;
        self.seen = Some(seen);
        done
    }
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
        // Written again under a second name, the first never reading whole.
        for again in [
            "2026-12-05 again.jsonl.gz",
            "2026-12-05 fresh again.jsonl.gz",
            "2026-12-05 partial again 2.jsonl.gz",
        ] {
            assert!(backup_day(again).is_some(), "{again}");
        }
        assert!(backup_entry("2026-12-05 fresh again.jsonl.gz").is_some_and(|e| e.fresh));
        // Copies named by splitting at the last dot, as macOS does.
        assert_eq!(backup_day("2026-12-05.jsonl 2.gz"), days_from_civil(2026, 12, 5).map(Day));
        assert!(backup_day("2026-12-05 partial.jsonl copy.gz").is_some());
        // Every provider's copy of a backup is one too.
        for copy in [
            "2026-12-05 fresh 2.jsonl.gz",
            "2026-12-05 fresh partial (1).jsonl.gz",
            "2026-12-05.jsonl.sync-conflict-20261205-101010-ABCDEFG.gz",
            "2026-12-05 (Sam's conflicted copy 2026-12-05).jsonl.gz",
        ] {
            assert!(backup_day(copy).is_some(), "{copy}");
        }
        for odd in [
            // Names someone gave a file of their own, never pruned (found
            // by review: any text after a space made a backup).
            "2026-12-05 notes.jsonl.gz",
            "2026-12-05.jsonl notes.gz",
            "2026-12-05 partial notes.jsonl.gz",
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
