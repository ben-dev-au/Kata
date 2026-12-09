// SPDX-License-Identifier: AGPL-3.0-or-later
//! How long answers take, for fitting a day's prompts into its time.

use rusqlite::Connection;

use super::Library;
use super::apply::NOT_RETRACTED;
use crate::error::Result;

/// The time one prompt is expected to take, in milliseconds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AnswerTimes {
    /// A prompt answered before.
    pub seen_ms: u32,
    /// A prompt never answered.
    pub new_ms: u32,
}

/// Each answer counts as at least 2 s and at most 60 s, so a stray long
/// one (the app left open) or a slip can't move the estimate far.
pub(super) const SHORTEST_MS: u32 = 2_000;
const LONGEST_MS: u32 = 60_000;
/// Seen prompts: the last 500 answers, once there are 50; 10 s until then.
const SEEN: (u32, usize, u32) = (500, 50, 10_000);
/// New prompts: the last 100 first answers, once there are 20; 25 s until then.
const NEW: (u32, usize, u32) = (100, 20, 25_000);

impl Library {
    /// The median of recent answers' times, all devices', leaving out any
    /// undone: answers to prompts seen before, and prompts' first answers.
    ///
    /// # Errors
    /// Database errors.
    pub fn answer_times(&self) -> Result<AnswerTimes> {
        answer_times_of(&self.conn)
    }
}

/// [`Library::answer_times`], read through `conn`.
pub(super) fn answer_times_of(conn: &Connection) -> Result<AnswerTimes> {
    let seen = recent_times(
        conn,
        &format!(
            "SELECT r.duration FROM reviews r INDEXED BY reviews_by_time WHERE r.first = 0 AND {NOT_RETRACTED}"
        ),
        SEEN.0,
    )?;
    let new = recent_times(
        conn,
        "SELECT r.duration FROM reviews r INDEXED BY first_answers WHERE r.first = 1",
        NEW.0,
    )?;
    Ok(AnswerTimes { seen_ms: estimate(seen, SEEN.1, SEEN.2), new_ms: estimate(new, NEW.1, NEW.2) })
}

/// The newest `limit` durations `select` gives, newest first.
fn recent_times(conn: &Connection, select: &str, limit: u32) -> Result<Vec<u32>> {
    let sql = format!("{select} ORDER BY r.at DESC, r.device DESC, r.seq DESC LIMIT ?1");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([limit], |r| r.get::<_, i64>(0))?;
    rows.map(|d| Ok(u32::try_from(d?.clamp(SHORTEST_MS.into(), LONGEST_MS.into())).unwrap_or(LONGEST_MS)))
        .collect()
}

/// The median of `times`, or `default` with fewer than `enough`. An even
/// count takes the mean of the middle two, rounded down.
fn estimate(mut times: Vec<u32>, enough: usize, default: u32) -> u32 {
    if times.len() < enough {
        return default;
    }
    times.sort_unstable();
    let mid = times.len() / 2;
    if times.len() % 2 == 1 { times[mid] } else { u32::midpoint(times[mid - 1], times[mid]) }
}
