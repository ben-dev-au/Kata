// SPDX-License-Identifier: AGPL-3.0-or-later
//! How long answers take, for fitting a day's prompts into its time.

use rusqlite::Connection;

use super::Library;
use super::apply::NOT_RETRACTED;
use crate::error::Result;
use crate::model::Grade;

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
/// Again answers: those among the seen prompts' last 500, once there are 20.
const AGAIN_ENOUGH: usize = 20;
/// Until then, an Again answer takes the seen prompts' time scaled by how
/// much longer Again answers to reviews take than Good ones in the default
/// costs of the FSRS simulator (fsrs-rs 7.0.0, `SimulatorConfig::default`,
/// `state_rating_costs`): 19.38 s against 12.38 s.
const AGAIN_OVER_GOOD: (u32, u32) = (1938, 1238);

/// Answer times with the Again answers' own, for the catching-up estimate,
/// which counts how many answers it expects to be forgotten.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Times {
    pub(super) answers: AnswerTimes,
    /// The median Again answer among the seen prompts' answers.
    pub(super) again_ms: u32,
}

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

/// What one answer is expected to take, in ms: a new prompt's the new
/// prompts' time; a due prompt's the seen prompts' time, but for the share
/// of its answers expected forgotten, which takes the Again answers' time.
/// Today's offer and the catching-up estimate both price answers so.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Costs {
    pub(super) seen: f64,
    pub(super) again: f64,
    pub(super) new: f64,
}

impl Costs {
    pub(super) fn of(times: Times) -> Self {
        let ms = |t: u32| f64::from(t.max(1));
        Self { seen: ms(times.answers.seen_ms), again: ms(times.again_ms), new: ms(times.answers.new_ms) }
    }

    /// A due prompt `forgotten` (0 to 1) of whose answers are expected
    /// forgotten: with a chance of recall R, 1 minus R.
    pub(super) fn due(self, forgotten: f64) -> f64 {
        self.seen + forgotten.clamp(0.0, 1.0) * (self.again - self.seen)
    }

    /// The fewest ms any due prompt can take.
    pub(super) fn least_due(self) -> f64 {
        self.seen.min(self.again)
    }
}

/// [`Library::answer_times`], read through `conn`.
pub(super) fn answer_times_of(conn: &Connection) -> Result<AnswerTimes> {
    Ok(times_of(conn)?.answers)
}

/// [`answer_times_of`] with the Again answers' time.
pub(super) fn times_of(conn: &Connection) -> Result<Times> {
    let seen = recent_times(
        conn,
        &format!(
            "SELECT r.duration, r.grade FROM reviews r INDEXED BY reviews_by_time
             WHERE r.first = 0 AND {NOT_RETRACTED}"
        ),
        SEEN.0,
    )?;
    let new = recent_times(
        conn,
        "SELECT r.duration, r.grade FROM reviews r INDEXED BY first_answers WHERE r.first = 1",
        NEW.0,
    )?;
    let again: Vec<u32> = seen
        .iter()
        .filter(|&&(_, grade)| grade == i64::from(Grade::Again.rating()))
        .map(|&(d, _)| d)
        .collect();
    let seen_ms = estimate(seen.into_iter().map(|(d, _)| d).collect(), SEEN.1, SEEN.2);
    let new_ms = estimate(new.into_iter().map(|(d, _)| d).collect(), NEW.1, NEW.2);
    Ok(Times {
        answers: AnswerTimes { seen_ms, new_ms },
        again_ms: estimate(again, AGAIN_ENOUGH, again_from(seen_ms)),
    })
}

/// An Again answer's time from a seen prompt's, as the FSRS defaults scale it.
fn again_from(seen_ms: u32) -> u32 {
    let (again, good) = AGAIN_OVER_GOOD;
    u32::try_from(u64::from(seen_ms) * u64::from(again) / u64::from(good)).unwrap_or(LONGEST_MS)
}

/// The newest `limit` durations and grades `select` gives, newest first.
fn recent_times(conn: &Connection, select: &str, limit: u32) -> Result<Vec<(u32, i64)>> {
    let sql = format!("{select} ORDER BY r.at DESC, r.device DESC, r.seq DESC LIMIT ?1");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([limit], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
    rows.map(|row| {
        let (d, grade) = row?;
        Ok((u32::try_from(d.clamp(SHORTEST_MS.into(), LONGEST_MS.into())).unwrap_or(LONGEST_MS), grade))
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn again_answers_too_few_to_trust_scale_the_seen_time_as_fsrs_does() {
        assert_eq!(again_from(10_000), 15_654);
        assert_eq!(estimate(vec![40_000; AGAIN_ENOUGH - 1], AGAIN_ENOUGH, again_from(10_000)), 15_654);
        assert_eq!(estimate(vec![40_000; AGAIN_ENOUGH], AGAIN_ENOUGH, again_from(10_000)), 40_000);
    }
}
