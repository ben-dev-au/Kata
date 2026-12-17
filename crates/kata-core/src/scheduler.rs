// SPDX-License-Identifier: AGPL-3.0-or-later
//! Scheduling: a prompt's schedule is a pure fold over its reviews.
//!
//! Reviews are only ever added, and the fold sorts them first, so every device
//! that holds the same reviews computes the same schedule.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::ids::EventId;
use crate::model::Grade;

/// Milliseconds in a day.
pub const DAY_MS: i64 = 86_400_000;

/// The chance of remembering a prompt when it comes due.
pub const DEFAULT_RETENTION: f32 = 0.9;

/// FSRS memory state, kept in the core's own type so callers don't depend on `fsrs`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Memory {
    pub stability: f32,
    pub difficulty: f32,
    pub stability_fast: f32,
}

impl From<fsrs::MemoryState> for Memory {
    fn from(m: fsrs::MemoryState) -> Self {
        Self { stability: m.stability, difficulty: m.difficulty, stability_fast: m.stability_fast }
    }
}

impl From<Memory> for fsrs::MemoryState {
    fn from(m: Memory) -> Self {
        Self { stability: m.stability, difficulty: m.difficulty, stability_fast: m.stability_fast }
    }
}

/// Where a prompt stands. `due_ms: None` means it has never been reviewed.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct PromptSchedule {
    pub memory: Option<Memory>,
    pub due_ms: Option<i64>,
    pub last_review_ms: Option<i64>,
    pub reps: u32,
    pub lapses: u32,
}

/// What the fold needs from one review.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReviewEntry {
    pub id: EventId,
    pub grade: Grade,
    pub reviewed_at_ms: i64,
}

/// What one answer leads to, from [`Scheduler::outcomes`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Outcomes {
    /// The chance of recalling the prompt at the answer.
    pub recall: f32,
    /// The memory and interval in days after a Good.
    pub good: (Memory, f32),
    /// The memory and interval in days after an Again.
    pub again: (Memory, f32),
}

/// FSRS with a desired retention.
pub struct Scheduler {
    fsrs: fsrs::FSRS,
    retention: f32,
}

impl Scheduler {
    /// `retention` must be strictly between 0 and 1.
    ///
    /// # Errors
    /// `InvalidInput` for a retention outside (0, 1); `Scheduler` if FSRS fails to start.
    pub fn new(retention: f32) -> Result<Self> {
        if !(retention > 0.0 && retention < 1.0) {
            return Err(CoreError::InvalidInput(format!(
                "retention must be between 0 and 1, got {retention}"
            )));
        }
        let fsrs = fsrs::FSRS::new(&fsrs::DEFAULT_PARAMETERS).map_err(scheduler_error)?;
        Ok(Self { fsrs, retention })
    }

    /// The chance of recalling a prompt with `memory`, last reviewed at
    /// `last_ms`, at `now_ms`: FSRS's forgetting curve.
    #[must_use]
    pub fn recall(&self, memory: Memory, last_ms: i64, now_ms: i64) -> f32 {
        self.fsrs.current_retrievability(memory.into(), days_between(last_ms, now_ms))
    }

    /// The chance of recalling a prompt with `memory` `elapsed_days` after
    /// its last answer.
    #[must_use]
    pub fn recall_after(&self, memory: Memory, elapsed_days: f32) -> f32 {
        self.fsrs.current_retrievability(memory.into(), elapsed_days.max(0.0))
    }

    /// What answering a prompt with `memory` (`None` for one never
    /// answered) `elapsed_days` after its last answer leads to: the chance
    /// it is recalled then (1 for one never answered, as a first answer
    /// learns it), and the memory and interval in days a Good and an Again
    /// would give.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects the step.
    pub fn outcomes(&self, memory: Option<Memory>, elapsed_days: f32) -> Result<Outcomes> {
        let elapsed = elapsed_days.max(0.0);
        let next = self
            .fsrs
            .next_states_with_elapsed_days(memory.map(Into::into), self.retention, elapsed)
            .map_err(scheduler_error)?;
        let recall = memory.map_or(1.0, |m| self.fsrs.current_retrievability(m.into(), elapsed));
        Ok(Outcomes {
            recall,
            good: (next.good.memory.into(), next.good.interval),
            again: (next.again.memory.into(), next.again.interval),
        })
    }

    /// The schedule that results from these reviews, in any order.
    ///
    /// Reviews are taken in order of time, ties broken by event id, so a
    /// review that arrives late (from another device) still lands in place.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    pub fn fold(&self, reviews: &[ReviewEntry]) -> Result<PromptSchedule> {
        self.fold_with(reviews, |_, _| {})
    }

    /// As [`Scheduler::fold`], calling `each` with every review's time and
    /// the memory it left, in the fold's order.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    pub fn fold_with(
        &self,
        reviews: &[ReviewEntry],
        mut each: impl FnMut(i64, Memory),
    ) -> Result<PromptSchedule> {
        folds::count();
        let mut sorted = reviews.to_vec();
        sorted.sort_by_key(|r| (r.reviewed_at_ms, r.id));

        let mut schedule = PromptSchedule::default();
        let mut last_at: Option<i64> = None;
        for review in sorted {
            let elapsed_days = last_at.map_or(0.0, |last| days_between(last, review.reviewed_at_ms));
            let next = self
                .fsrs
                .next_states_with_elapsed_days(schedule.memory.map(Into::into), self.retention, elapsed_days)
                .map_err(scheduler_error)?;
            let chosen = match review.grade {
                Grade::Again => next.again,
                Grade::Hard => next.hard,
                Grade::Good => next.good,
                Grade::Easy => next.easy,
            };
            schedule.reps += 1;
            if review.grade == Grade::Again && schedule.reps > 1 {
                schedule.lapses += 1;
            }
            let memory: Memory = chosen.memory.into();
            each(review.reviewed_at_ms, memory);
            schedule.memory = Some(memory);
            schedule.due_ms = Some(review.reviewed_at_ms.saturating_add(interval_ms(chosen.interval)));
            schedule.last_review_ms = Some(review.reviewed_at_ms);
            last_at = Some(review.reviewed_at_ms);
        }
        Ok(schedule)
    }
}

/// Whole and part days from `from` to `to`; zero if `to` is earlier.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "day fractions need no more than f32 precision"
)]
fn days_between(from: i64, to: i64) -> f32 {
    (to.saturating_sub(from).max(0) as f64 / DAY_MS as f64) as f32
}

/// An FSRS interval in days, as milliseconds. Non-finite or negative intervals count as zero.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the float-to-int cast saturates, which is the intent"
)]
fn interval_ms(days: f32) -> i64 {
    if days.is_finite() && days > 0.0 { (f64::from(days) * DAY_MS as f64).round() as i64 } else { 0 }
}

#[allow(clippy::needless_pass_by_value, reason = "used as a map_err adaptor")]
fn scheduler_error(e: fsrs::FSRSError) -> CoreError {
    CoreError::Scheduler(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{DeviceId, EventId};

    const T0: i64 = 1_764_800_000_000;

    fn entry(seq: u64, grade: Grade, at: i64) -> ReviewEntry {
        ReviewEntry {
            id: EventId { device: DeviceId::from_uuid(uuid::Uuid::from_u128(1)), seq },
            grade,
            reviewed_at_ms: at,
        }
    }

    fn scheduler() -> Scheduler {
        Scheduler::new(DEFAULT_RETENTION).unwrap()
    }

    #[test]
    fn no_reviews_is_new() {
        assert_eq!(scheduler().fold(&[]).unwrap(), PromptSchedule::default());
        assert_eq!(PromptSchedule::default().due_ms, None);
    }

    #[test]
    fn first_good_is_due_in_the_future() {
        let s = scheduler().fold(&[entry(1, Grade::Good, T0)]).unwrap();
        assert!(s.due_ms.unwrap() > T0);
        assert_eq!(s.last_review_ms, Some(T0));
        assert_eq!((s.reps, s.lapses), (1, 0));
        assert!(s.memory.is_some());
    }

    #[test]
    fn good_is_due_later_than_again() {
        let good = scheduler().fold(&[entry(1, Grade::Good, T0)]).unwrap();
        let again = scheduler().fold(&[entry(1, Grade::Again, T0)]).unwrap();
        assert!(good.due_ms.unwrap() > again.due_ms.unwrap());
    }

    #[test]
    fn order_of_input_does_not_matter() {
        let reviews = [
            entry(1, Grade::Good, T0),
            entry(2, Grade::Good, T0 + 3 * DAY_MS),
            entry(3, Grade::Again, T0 + 10 * DAY_MS),
            entry(4, Grade::Hard, T0 + 10 * DAY_MS + 600_000),
            entry(5, Grade::Easy, T0 + 12 * DAY_MS),
            entry(6, Grade::Good, T0 + 40 * DAY_MS),
        ];
        let expected = scheduler().fold(&reviews).unwrap();
        for order in [[5, 4, 3, 2, 1, 0], [2, 0, 5, 1, 4, 3], [1, 3, 5, 0, 2, 4]] {
            let shuffled: Vec<_> = order.iter().map(|&i| reviews[i]).collect();
            assert_eq!(scheduler().fold(&shuffled).unwrap(), expected);
        }
    }

    #[test]
    fn same_timestamp_ties_break_by_event_id() {
        let again_first = [entry(1, Grade::Again, T0), entry(2, Grade::Easy, T0)];
        let easy_first = [entry(2, Grade::Again, T0), entry(1, Grade::Easy, T0)];
        let a = scheduler().fold(&again_first).unwrap();
        assert_eq!(a, scheduler().fold(&[again_first[1], again_first[0]]).unwrap());
        assert_ne!(a, scheduler().fold(&easy_first).unwrap());
    }

    #[test]
    fn review_dated_earlier_is_folded_in_time_order() {
        let later_first = [entry(1, Grade::Good, T0 + 10 * DAY_MS), entry(2, Grade::Again, T0 + 2 * DAY_MS)];
        let in_time_order =
            [entry(2, Grade::Again, T0 + 2 * DAY_MS), entry(1, Grade::Good, T0 + 10 * DAY_MS)];
        let s = scheduler().fold(&later_first).unwrap();
        assert_eq!(s, scheduler().fold(&in_time_order).unwrap());
        assert_eq!(s.last_review_ms, Some(T0 + 10 * DAY_MS));
        assert_eq!((s.reps, s.lapses), (2, 0));
    }

    #[test]
    fn negative_and_huge_timestamps_do_not_panic() {
        let s = scheduler().fold(&[entry(1, Grade::Good, -5), entry(2, Grade::Again, i64::MAX / 2)]).unwrap();
        assert_eq!(s.reps, 2);
    }

    #[test]
    fn lapses_count_again_after_first() {
        let s = scheduler()
            .fold(&[
                entry(1, Grade::Again, T0),
                entry(2, Grade::Good, T0 + DAY_MS),
                entry(3, Grade::Again, T0 + 5 * DAY_MS),
                entry(4, Grade::Again, T0 + 6 * DAY_MS),
            ])
            .unwrap();
        assert_eq!((s.reps, s.lapses), (4, 2));
    }

    #[test]
    fn new_rejects_bad_retention() {
        for r in [0.0, 1.0, 1.5, -0.2, f32::NAN] {
            assert!(Scheduler::new(r).is_err(), "accepted {r}");
        }
    }
}

/// How many folds this thread has run, for tests that check a batch folds
/// each prompt once. Counted always (a thread-local add); read only with
/// the `fold-count` feature.
mod folds {
    use std::cell::Cell;

    thread_local! {
        static FOLDS: Cell<u64> = const { Cell::new(0) };
    }

    pub(super) fn count() {
        FOLDS.set(FOLDS.get() + 1);
    }

    #[cfg(feature = "fold-count")]
    pub fn read() -> u64 {
        FOLDS.get()
    }
}

/// How many folds this thread has run so far.
#[cfg(feature = "fold-count")]
#[must_use]
pub fn fold_count() -> u64 {
    folds::read()
}
