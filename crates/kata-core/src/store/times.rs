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

/// An answer's time as it counts, in pricing and in the day's time used:
/// 2 s to 60 s, so a card left open uses a minute.
pub(super) fn counted_ms(duration_ms: i64) -> u32 {
    u32::try_from(duration_ms.clamp(SHORTEST_MS.into(), LONGEST_MS.into())).unwrap_or(LONGEST_MS)
}
/// Seen prompts: the last 500 answers, once there are 50; 10 s until then.
const SEEN: (u32, usize, u32) = (500, 50, 10_000);
/// New prompts: the last 100 first answers, once there are 20; 25 s until then.
const NEW: (u32, usize, u32) = (100, 20, 25_000);
/// Again answers: those among the seen prompts' last 500, once there are 20.
const AGAIN_ENOUGH: usize = 20;
/// Until then, an Again answer takes the remembered answers' time scaled by
/// how much longer Again answers to reviews take than Good ones in the
/// default costs of the FSRS simulator (fsrs-rs 7.0.0,
/// `SimulatorConfig::default`, `state_rating_costs`): 19.38 s against
/// 12.38 s.
const AGAIN_OVER_GOOD: (u32, u32) = (1938, 1238);

/// Answer times with the remembered and the Again answers' own, for pricing
/// each due prompt by its chance of recall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Times {
    pub(super) answers: AnswerTimes,
    /// The mean answer among the seen prompts' answers but Again ones:
    /// what a remembered prompt takes. The seen mean holds Again answers
    /// too, so pricing the remembered share at it would count their extra
    /// time twice.
    pub(super) remembered_ms: u32,
    /// The mean Again answer among the seen prompts' answers.
    pub(super) again_ms: u32,
}

impl Library {
    /// The mean of recent answers' times, all devices', leaving out any
    /// undone: answers to prompts seen before, and prompts' first answers.
    ///
    /// # Errors
    /// Database errors.
    pub fn answer_times(&self) -> Result<AnswerTimes> {
        answer_times_of(&self.conn)
    }
}

/// What one answer is expected to take, in ms: a new prompt's the new
/// prompts' time; a due prompt's the remembered answers' time, but for the
/// share of its answers expected forgotten, which takes the Again answers'
/// time. Today's offer and the catching-up estimate both price answers so.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Costs {
    pub(super) seen: f64,
    pub(super) again: f64,
    pub(super) new: f64,
}

impl Costs {
    pub(super) fn of(times: Times) -> Self {
        let ms = |t: u32| f64::from(t.max(1));
        Self { seen: ms(times.remembered_ms), again: ms(times.again_ms), new: ms(times.answers.new_ms) }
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
    Ok(times_from(seen, new))
}

/// [`Times`] from the seen prompts' and the new prompts' recent durations
/// and grades.
fn times_from(seen: Vec<(u32, i64)>, new: Vec<(u32, i64)>) -> Times {
    let again_grade = i64::from(Grade::Again.rating());
    let (again, remembered): (Vec<_>, Vec<_>) =
        seen.iter().copied().partition(|&(_, grade)| grade == again_grade);
    let durations = |times: Vec<(u32, i64)>| -> Vec<u32> { times.into_iter().map(|(d, _)| d).collect() };
    let seen_ms = estimate(&durations(seen), SEEN.1, SEEN.2);
    let new_ms = estimate(&durations(new), NEW.1, NEW.2);
    let remembered_ms = estimate(&durations(remembered), SEEN.1, seen_ms);
    Times {
        answers: AnswerTimes { seen_ms, new_ms },
        remembered_ms,
        again_ms: estimate(&durations(again), AGAIN_ENOUGH, again_from(remembered_ms)),
    }
}

/// An Again answer's time from a remembered prompt's, as the FSRS defaults
/// scale it, no longer than any answer counts.
fn again_from(remembered_ms: u32) -> u32 {
    let (again, good) = AGAIN_OVER_GOOD;
    u32::try_from(u64::from(remembered_ms) * u64::from(again) / u64::from(good))
        .map_or(LONGEST_MS, |ms| ms.min(LONGEST_MS))
}

/// The newest `limit` durations and grades `select` gives, newest first.
fn recent_times(conn: &Connection, select: &str, limit: u32) -> Result<Vec<(u32, i64)>> {
    let sql = format!("{select} ORDER BY r.at DESC, r.device DESC, r.seq DESC LIMIT ?1");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([limit], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
    rows.map(|row| {
        let (d, grade) = row?;
        Ok((counted_ms(d), grade))
    })
    .collect()
}

/// The mean of `times`, rounded down, or `default` with fewer than
/// `enough`. Each time is already clamped, so a stray one moves it little,
/// and the mean counts the time slow answers really take.
fn estimate(times: &[u32], enough: usize, default: u32) -> u32 {
    if times.is_empty() || times.len() < enough {
        return default;
    }
    let sum: u64 = times.iter().map(|&t| u64::from(t)).sum();
    let count = u64::try_from(times.len()).unwrap_or(u64::MAX);
    u32::try_from(sum / count).unwrap_or(LONGEST_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn again_answers_too_few_to_trust_scale_the_seen_time_as_fsrs_does() {
        assert_eq!(again_from(10_000), 15_654);
        // 50 s would scale to 78 s: an answer counts as 60 s at most.
        assert_eq!(again_from(50_000), LONGEST_MS);
        assert_eq!(estimate(&[40_000; AGAIN_ENOUGH - 1], AGAIN_ENOUGH, again_from(10_000)), 15_654);
        assert_eq!(estimate(&[40_000; AGAIN_ENOUGH], AGAIN_ENOUGH, again_from(10_000)), 40_000);
    }

    /// Half the seen answers remembered at 8 s, half Again at 30 s: the
    /// seen mean is 19 s, but a remembered prompt
    /// takes 8 s, so a prompt with a 90% chance of recall is priced at
    /// 0.9 × 8 + 0.1 × 30 = 10.2 s, not 19 + 0.1 × 11 = 20.1 s.
    #[test]
    fn the_remembered_share_is_priced_without_again_answers() {
        let again = i64::from(Grade::Again.rating());
        let good = i64::from(Grade::Good.rating());
        let seen = [vec![(8_000, good); 50], vec![(30_000, again); 50]].concat();
        let times = times_from(seen, Vec::new());
        assert_eq!((times.answers.seen_ms, times.remembered_ms, times.again_ms), (19_000, 8_000, 30_000));
        let costs = Costs::of(times);
        assert!((costs.due(0.1) - 10_200.0).abs() < 1e-6, "{}", costs.due(0.1));
    }
}
