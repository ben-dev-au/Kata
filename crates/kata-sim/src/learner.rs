// SPDX-License-Identifier: AGPL-3.0-or-later
//! A made-up learner who remembers a prompt with the probability FSRS
//! predicts from its schedule, answering Good or Again.

use fsrs::{DEFAULT_PARAMETERS, FSRS, MemoryState};
use kata_core::scheduler::{DAY_MS, PromptSchedule};

/// Seconds a seen prompt takes, as the course simulation measured.
const SEEN_MS: u32 = 10_000;
/// A prompt never seen takes longer: reading it for the first time.
const NEW_MS: u32 = 25_000;
/// Answering Again costs this much more: reading the answer. Again
/// answers to reviews take 19.38 s to Good's 12.38 s in the default costs
/// of the FSRS simulator (fsrs-rs 7.0.0, `SimulatorConfig::default`,
/// `state_rating_costs`), so a seen prompt's time scaled the same.
const AGAIN_MS: u32 = SEEN_MS * 1938 / 1238 - SEEN_MS;

pub struct Learner {
    seed: u64,
    state: u64,
    fsrs: FSRS,
    again_ms: u32,
}

impl Learner {
    /// # Panics
    /// If FSRS refuses its own default parameters.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let fsrs = FSRS::new(&DEFAULT_PARAMETERS).expect("FSRS takes its own defaults");
        Self { seed, state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, fsrs, again_ms: AGAIN_MS }
    }

    /// The same learner, but its Again answers take `again_ms` more than
    /// others rather than the measured time to read the answer.
    #[must_use]
    pub fn again_taking(self, again_ms: u32) -> Self {
        Self { again_ms, ..self }
    }

    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// The chance of remembering a prompt with this schedule at `at_ms`:
    /// FSRS's predicted recall, 0 for one never answered.
    #[must_use]
    pub fn recall(&self, schedule: Option<&PromptSchedule>, at_ms: i64) -> f64 {
        let Some((memory, last)) = schedule.and_then(|s| Some((s.memory?, s.last_review_ms?))) else {
            return 0.0;
        };
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "days need no more")]
        let elapsed = ((at_ms - last).max(0) as f64 / DAY_MS as f64) as f32;
        f64::from(self.fsrs.current_retrievability(MemoryState::from(memory), elapsed))
    }

    /// Whether the learner remembers it now. A prompt never answered is
    /// learned from its answer, so its first answer is Good.
    pub fn remembers(&mut self, schedule: Option<&PromptSchedule>, at_ms: i64) -> bool {
        if schedule.is_none_or(|s| s.memory.is_none()) {
            return true;
        }
        self.next() < self.recall(schedule, at_ms)
    }

    /// How long an answer takes.
    #[must_use]
    pub const fn time_ms(&self, new: bool, again: bool) -> u32 {
        (if new { NEW_MS } else { SEEN_MS }) + if again { self.again_ms } else { 0 }
    }

    /// A number in [0, 1): xorshift, so a seed always gives the same learner.
    fn next(&mut self) -> f64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        #[allow(clippy::cast_precision_loss, reason = "53 bits fit an f64 exactly")]
        let fraction = (self.state >> 11) as f64 / (1u64 << 53) as f64;
        fraction
    }
}
