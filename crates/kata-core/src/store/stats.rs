// SPDX-License-Identifier: AGPL-3.0-or-later
//! Stats (decision 73): cards studied each of the last 30 days, right first
//! time, mastered over time and the next week's load.
//!
//! Studied and right first time are counted when asked, from the last 30
//! days of answers, filed in the zone the stats are asked in (as Today
//! files them). Mastered over time comes from each prompt's strong spans
//! (stability at least [`MASTERED_DAYS`], which changes only at its
//! answers), kept in the local `strong_spans` table by every refold: a
//! card is mastered while every prompt it asks now is strong, until it is
//! deleted. So an edit that changes which prompts are asked redraws that
//! card's history as if it had always asked them.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, params};
use serde::Serialize;
use uuid::Uuid;

use super::Library;
use super::apply::NOT_RETRACTED;
use super::settings::workload_of;
use super::state::MASTERED_DAYS;
use crate::day::Day;
use crate::error::Result;
use crate::ids::EventId;
use crate::scheduler::{PromptSchedule, ReviewEntry, Scheduler};

/// How many days `studied` covers, today last.
pub const STUDIED_DAYS: usize = 30;

/// What the Stats screen shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsView {
    /// Cards mastered over time: each local day (days since 1970) on which
    /// the count changed, with the count at that day's end, oldest first.
    pub mastered: Vec<(i32, u32)>,
    /// Cards answered on each of the last 30 days, today last.
    pub studied: [u32; STUDIED_DAYS],
    /// Of each card's first answer on each of those days, the share Good
    /// or Easy; `None` with no answers.
    pub right_first_time: Option<f32>,
    /// Today and the 6 days after.
    pub next_week: [NextDay; 7],
}

/// One day of the next week's load.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextDay {
    /// Days since 1970, in the zone asked in.
    pub local_day: i32,
    /// Prompts due that day; today's with every one overdue.
    pub prompts: u32,
    /// The minutes they are expected to take.
    pub minutes: u32,
    /// The daily time, if one is set.
    pub daily_minutes: Option<u32>,
}

/// Folds a prompt's reviews, noting the spans it was strong: each from the
/// answer that made it strong to the one that made it weak again, the last
/// open (`i64::MAX`).
pub(super) fn fold_spans(
    scheduler: &Scheduler,
    entries: &[ReviewEntry],
) -> Result<(PromptSchedule, Vec<(i64, i64)>)> {
    let mut spans = Vec::new();
    let mut open = None;
    let schedule = scheduler.fold_with(entries, |at, memory| {
        let strong = f64::from(memory.stability) >= MASTERED_DAYS;
        match (open, strong) {
            (None, true) => open = Some(at),
            (Some(from), false) => {
                spans.push((from, at));
                open = None;
            }
            _ => {}
        }
    })?;
    if let Some(from) = open {
        spans.push((from, i64::MAX));
    }
    Ok((schedule, spans))
}

/// Replaces a prompt's strong spans.
pub(super) fn write_spans(conn: &Connection, card: Uuid, key: &str, spans: &[(i64, i64)]) -> Result<()> {
    conn.prepare_cached("DELETE FROM strong_spans WHERE card = ?1 AND key = ?2")?
        .execute(params![card, key])?;
    let mut insert =
        conn.prepare_cached("INSERT INTO strong_spans (card, key, from_ms, to_ms) VALUES (?1, ?2, ?3, ?4)")?;
    for &(from, to) in spans {
        insert.execute(params![card, key, from, to])?;
    }
    Ok(())
}

/// For a file from before version 14: every answered prompt's strong
/// spans, from its stored reviews.
pub(super) fn fill_spans(conn: &Connection, scheduler: &Scheduler) -> Result<()> {
    let mut stmt = conn.prepare(&format!(
        "SELECT r.card, r.key, r.device, r.seq, r.grade, r.at FROM reviews r WHERE {NOT_RETRACTED}
         ORDER BY r.card, r.key"
    ))?;
    let mut rows = stmt.query([])?;
    let mut prompt: Option<(Uuid, String)> = None;
    let mut entries = Vec::new();
    let flush = |prompt: &Option<(Uuid, String)>, entries: &mut Vec<ReviewEntry>| -> Result<()> {
        if let Some((card, key)) = prompt {
            let (_, spans) = fold_spans(scheduler, entries)?;
            write_spans(conn, *card, key, &spans)?;
        }
        entries.clear();
        Ok(())
    };
    while let Some(row) = rows.next()? {
        let this: (Uuid, String) = (row.get(0)?, row.get(1)?);
        if prompt.as_ref() != Some(&this) {
            flush(&prompt, &mut entries)?;
            prompt = Some(this);
        }
        entries.push(ReviewEntry {
            id: EventId {
                device: crate::ids::DeviceId::from_uuid(row.get(2)?),
                seq: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
            },
            grade: super::codec::grade_from_rating(row.get(4)?)?,
            reviewed_at_ms: row.get(5)?,
        });
    }
    flush(&prompt, &mut entries)
}

/// The spans both `a` and `b` cover, each list sorted and its spans apart.
fn overlap(a: &[(i64, i64)], b: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        let (from, to) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1));
        if from < to {
            out.push((from, to));
        }
        if a[i].1 < b[j].1 { i += 1 } else { j += 1 }
    }
    out
}

/// When a deleted card's delete happened, from its stored clock key.
fn deleted_at(key: &[u8]) -> Option<i64> {
    let wall: [u8; 8] = key.get(..8)?.try_into().ok()?;
    Some((u64::from_be_bytes(wall) ^ (1 << 63)).cast_signed())
}

impl Library {
    /// The stats as of `day`, filed in its zone.
    ///
    /// # Errors
    /// Database errors.
    pub fn stats(&self, day: &Day) -> Result<StatsView> {
        // Every count from one revision of the library: sync writes through
        // a connection of its own, and could land between two reads.
        let _snapshot = self.read_snapshot()?;
        let (studied, right_first_time) = self.studied(day)?;
        Ok(StatsView {
            mastered: self.mastered(day)?,
            studied,
            right_first_time,
            next_week: self.next_week(day)?,
        })
    }

    /// Cards answered on each of the last 30 days, and the share of each
    /// card's first answer on each day that was Good or Easy.
    fn studied(&self, day: &Day) -> Result<([u32; STUDIED_DAYS], Option<f32>)> {
        let today = day.date();
        // Each day's start, oldest first, then today's end.
        let mut bounds = Vec::with_capacity(STUDIED_DAYS + 1);
        for back in (0..STUDIED_DAYS).rev() {
            let date = today.add_days(-i64::try_from(back).unwrap_or(0));
            bounds.push(date.map_or(i64::MIN, |date| day.start_of(date)));
        }
        bounds.push(day.end_ms());
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT r.card, r.grade, r.at, r.device, r.seq FROM reviews r
             WHERE r.at >= ?1 AND r.at < ?2 AND {NOT_RETRACTED}"
        ))?;
        // Each (day, card)'s first answer, by time then id, as the fold orders.
        let mut first: HashMap<(usize, Uuid), (i64, Uuid, i64, i64)> = HashMap::new();
        let mut rows = stmt.query(params![bounds[0], bounds[STUDIED_DAYS]])?;
        while let Some(row) = rows.next()? {
            let (card, grade, at): (Uuid, i64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let order = (at, row.get::<_, Uuid>(3)?, row.get::<_, i64>(4)?);
            let Some(index) = bounds.partition_point(|&start| start <= at).checked_sub(1) else { continue };
            first
                .entry((index, card))
                .and_modify(|kept| {
                    if order < (kept.0, kept.1, kept.2) {
                        *kept = (order.0, order.1, order.2, grade);
                    }
                })
                .or_insert((order.0, order.1, order.2, grade));
        }
        let mut studied = [0; STUDIED_DAYS];
        let mut right = 0_u32;
        for (&(index, _), &(_, _, _, grade)) in &first {
            studied[index] += 1;
            // Good (3) or Easy (4): Hard was recalled, but not right first time.
            right += u32::from(grade >= 3);
        }
        let total = u32::try_from(first.len()).unwrap_or(u32::MAX);
        #[allow(clippy::cast_precision_loss, reason = "a share of a few thousand answers")]
        let share = (total > 0).then(|| right as f32 / total as f32);
        Ok((studied, share))
    }

    /// Cards mastered over time, as change points by local day.
    fn mastered(&self, day: &Day) -> Result<Vec<(i32, u32)>> {
        // Each card's prompts asked now, and when it ends (its delete).
        let mut cards: HashMap<Uuid, (u32, i64)> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT p.card, COUNT(*), c.live, c.deleted FROM prompts p JOIN cards c ON c.id = p.card
                 WHERE p.active = 1 GROUP BY p.card",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let live: bool = row.get(2)?;
                let deleted: Option<Vec<u8>> = row.get(3)?;
                let end =
                    if live { i64::MAX } else { deleted.as_deref().and_then(deleted_at).unwrap_or(i64::MIN) };
                cards.insert(row.get(0)?, (row.get(1)?, end));
            }
        }
        // Each asked prompt's strong spans, by card, in time order.
        let mut spans: HashMap<Uuid, BTreeMap<String, Vec<(i64, i64)>>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(
                "SELECT s.card, s.key, s.from_ms, s.to_ms FROM strong_spans s
                 JOIN prompts p ON p.card = s.card AND p.key = s.key AND p.active = 1
                 ORDER BY s.from_ms",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                spans
                    .entry(row.get(0)?)
                    .or_default()
                    .entry(row.get(1)?)
                    .or_default()
                    .push((row.get(2)?, row.get(3)?));
            }
        }
        let mut changes: Vec<(i64, i32)> = Vec::new();
        for (card, prompts) in spans {
            let Some(&(asked, end)) = cards.get(&card) else { continue };
            // Mastered only while every prompt it asks is strong.
            if usize::try_from(asked).ok() != Some(prompts.len()) {
                continue;
            }
            let mut prompts = prompts.into_values();
            let Some(first) = prompts.next() else { continue };
            for (from, to) in prompts.fold(first, |both, next| overlap(&both, &next)) {
                let to = to.min(end);
                if from < to {
                    changes.push((from, 1));
                    if to != i64::MAX {
                        changes.push((to, -1));
                    }
                }
            }
        }
        changes.sort_unstable();
        Ok(by_day(day, &changes))
    }

    /// Prompts due on each of the next 7 days, today's with every one
    /// overdue, and the minutes they take.
    fn next_week(&self, day: &Day) -> Result<[NextDay; 7]> {
        let seen_ms = u64::from(self.answer_times()?.seen_ms);
        let daily_minutes = workload_of(&self.conn)?.daily_minutes;
        let mut stmt = self.conn.prepare_cached(
            "SELECT COUNT(*) FROM prompts WHERE active = 1 AND studyable = 1 AND due >= ?1 AND due < ?2",
        )?;
        let mut week = [NextDay::default(); 7];
        for (n, next) in week.iter_mut().enumerate() {
            let offset = i64::try_from(n).unwrap_or(0);
            let date = day.date().add_days(offset);
            let from = if n == 0 { i64::MIN } else { date.map_or(i64::MAX, |d| day.start_of(d)) };
            let to = date.map_or(i64::MAX, |d| day.end_of(d));
            let prompts: u32 = stmt.query_row(params![from, to], |r| r.get(0))?;
            let minutes = (u64::from(prompts) * seen_ms).div_ceil(60_000);
            *next = NextDay {
                local_day: day.local_day().saturating_add(i32::try_from(n).unwrap_or(0)),
                prompts,
                minutes: u32::try_from(minutes).unwrap_or(u32::MAX),
                daily_minutes,
            };
        }
        Ok(week)
    }
}

/// Sorted `changes` (a time and +1 or -1) as the count at the end of each
/// local day it changed on. Walks day by day from the first change, so a
/// long history costs a zone reading per day, not per change.
fn by_day(day: &Day, changes: &[(i64, i32)]) -> Vec<(i32, u32)> {
    // A change dated after today (a clock set ahead) has happened: it
    // counts as of today, so the graph never reaches the future.
    let last = day.end_ms().saturating_sub(1);
    let changes: Vec<(i64, i32)> = changes.iter().map(|&(at, n)| (at.min(last), n)).collect();
    let Some(&(first, _)) = changes.first() else { return Vec::new() };
    let mut date = day.date_of(first);
    let mut end = date.map_or(i64::MAX, |d| day.end_of(d));
    let mut out: Vec<(i32, u32)> = Vec::new();
    let mut count: i64 = 0;
    let mut i = 0;
    while i < changes.len() {
        while changes[i].0 >= end {
            date = date.and_then(|d| d.add_days(1));
            end = date.map_or(i64::MAX, |d| day.end_of(d));
        }
        while i < changes.len() && changes[i].0 < end {
            count += i64::from(changes[i].1);
            i += 1;
        }
        let local = date.map_or(i32::MAX, |d| i32::try_from(d.days_since_1970()).unwrap_or(i32::MAX));
        let count = u32::try_from(count.max(0)).unwrap_or(u32::MAX);
        if out.last().is_none_or(|&(_, last)| last != count) {
            out.push((local, count));
        }
    }
    out
}
