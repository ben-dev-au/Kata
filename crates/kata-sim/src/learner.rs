// SPDX-License-Identifier: AGPL-3.0-or-later
//! A made-up learner who remembers a prompt with the probability FSRS
//! predicts from its schedule, answering Good or Again; or one of its own,
//! whose memory and answer times the library's models don't share.

use fsrs::{DEFAULT_PARAMETERS, FSRS, MemoryState};
use kata_core::ids::PromptRef;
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

/// How far a learner of their own forgets from what FSRS's default
/// parameters predict: their time since an answer counts as this many
/// times as long, drawn as e to a normal spread with this deviation for
/// the learner, and again for each card. An assumption, not a
/// measurement: default parameters stand for an average learner and card,
/// and a person's fitted parameters and a card's difficulty move recall
/// either way; one deviation of 0.4 is a factor of 1.5.
const FORGETS_SPREAD: f64 = 0.4;
const CARD_SPREAD: f64 = 0.4;
/// Answer times are lognormal, as response times commonly are (van der
/// Linden 2006, "A lognormal model for response times on test items",
/// Journal of Educational and Behavioral Statistics 31(2)): each answer
/// is the learner's median times e to a normal spread with this deviation,
/// so its mean is about an eighth above its median. Assumed, not measured.
const ANSWER_SPREAD: f64 = 0.5;
/// A learner's own median seen answer: 10 s times e to a normal spread of
/// this deviation.
const LEARNER_SPREAD: f64 = 0.3;
/// A new prompt takes 2.5 times a seen one's median (25 s to 10 s, as the
/// course simulation measured), with this spread between learners.
const NEW_OVER_SEEN: f64 = 2.5;
const NEW_SPREAD: f64 = 0.2;
/// An Again answer takes 19.38 s to a Good's 12.38 s in the FSRS
/// simulator's default costs (see `AGAIN_MS`), each learner off that by
/// this spread, so the library's fallback ratio is wrong for nearly all.
const AGAIN_OVER_GOOD: f64 = 1938.0 / 1238.0;
const AGAIN_SPREAD: f64 = 0.2;

/// One answer as it was asked: what its time depends on, for working out
/// its expected time or drawing it again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Asked {
    /// Never answered before, so remembered (learned from its answer).
    pub new: bool,
    /// The chance it was remembered.
    pub recall: f64,
}

/// A learner of their own, drawn once from their seed.
#[derive(Clone, Copy, Debug)]
pub struct Person {
    /// How many times as long their time since an answer counts.
    pub forgets: f64,
    /// Their median answer to a seen prompt remembered, and to a new one.
    pub seen_ms: f64,
    pub new_ms: f64,
    /// How many times as long an Again answer takes as a Good one.
    pub again_over_good: f64,
}

pub struct Learner {
    seed: u64,
    state: u64,
    fsrs: FSRS,
    again_ms: u32,
    person: Option<Person>,
}

impl Learner {
    /// # Panics
    /// If FSRS refuses its own default parameters.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let fsrs = FSRS::new(&DEFAULT_PARAMETERS).expect("FSRS takes its own defaults");
        Self {
            seed,
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            fsrs,
            again_ms: AGAIN_MS,
            person: None,
        }
    }

    /// A learner of their own: how they forget, against FSRS's defaults,
    /// varies with them and with each card, and their answer times are
    /// their own, lognormal about their own medians (see the spreads).
    #[must_use]
    pub fn own(seed: u64) -> Self {
        let mut learner = Self::new(seed);
        let mut draw = |spread: f64| (spread * learner.normal()).exp();
        let seen_ms = 10_000.0 * draw(LEARNER_SPREAD);
        let person = Person {
            forgets: draw(FORGETS_SPREAD),
            seen_ms,
            new_ms: seen_ms * NEW_OVER_SEEN * draw(NEW_SPREAD),
            again_over_good: AGAIN_OVER_GOOD * draw(AGAIN_SPREAD),
        };
        learner.person = Some(person);
        learner
    }

    /// A learner of their own's draws, if this is one.
    #[must_use]
    pub const fn person(&self) -> Option<Person> {
        self.person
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

    /// The chance of remembering `prompt` with this schedule at `at_ms`:
    /// FSRS's predicted recall (at a learner of their own's time since the
    /// answer), 0 for one never answered.
    #[must_use]
    pub fn recall(&self, prompt: PromptRef, schedule: Option<&PromptSchedule>, at_ms: i64) -> f64 {
        let Some((memory, last)) = schedule.and_then(|s| Some((s.memory?, s.last_review_ms?))) else {
            return 0.0;
        };
        #[allow(clippy::cast_precision_loss, reason = "days need no more")]
        let mut elapsed = (at_ms - last).max(0) as f64 / DAY_MS as f64;
        if let Some(person) = self.person {
            elapsed *= person.forgets * self.card_factor(prompt);
        }
        #[allow(clippy::cast_possible_truncation, reason = "days need no more")]
        let elapsed = elapsed as f32;
        f64::from(self.fsrs.current_retrievability(MemoryState::from(memory), elapsed))
    }

    /// How a learner of their own forgets `prompt`'s card against the
    /// average: fixed for the card, from the seed and its id.
    fn card_factor(&self, prompt: PromptRef) -> f64 {
        let mut state = self.seed ^ 0xD1B5_4A32_D192_ED03;
        for chunk in prompt.card.as_uuid().as_bytes().chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            state = splitmix(state ^ u64::from_le_bytes(word));
        }
        let (a, b) = (unit(splitmix(state)), unit(splitmix(state ^ 1)));
        (CARD_SPREAD * box_muller(a, b)).exp()
    }

    /// Whether the learner remembers it now. A prompt never answered is
    /// learned from its answer, so its first answer is Good.
    pub fn remembers(&mut self, prompt: PromptRef, schedule: Option<&PromptSchedule>, at_ms: i64) -> bool {
        if schedule.is_none_or(|s| s.memory.is_none()) {
            return true;
        }
        self.next() < self.recall(prompt, schedule, at_ms)
    }

    /// How long an answer takes.
    pub fn time_ms(&mut self, new: bool, again: bool) -> u32 {
        let Some(person) = self.person else {
            return (if new { NEW_MS } else { SEEN_MS }) + if again { self.again_ms } else { 0 };
        };
        let median = if new {
            person.new_ms
        } else if again {
            person.seen_ms * person.again_over_good
        } else {
            person.seen_ms
        };
        let ms = median * (ANSWER_SPREAD * self.normal()).exp();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "an answer's ms, clamped")]
        let ms = ms.clamp(1_000.0, 600_000.0) as u32;
        ms
    }

    /// An answer's mean time: a lognormal's mean is its median times
    /// e^(deviation^2 / 2). The clamp to 1 s to 10 minutes is left out; it
    /// cuts tails over four deviations from these medians, so it moves the
    /// mean by far under 1%.
    #[must_use]
    pub fn mean_ms(&self, new: bool, again: bool) -> f64 {
        let Some(person) = self.person else {
            return f64::from((if new { NEW_MS } else { SEEN_MS }) + if again { self.again_ms } else { 0 });
        };
        let median = if new {
            person.new_ms
        } else if again {
            person.seen_ms * person.again_over_good
        } else {
            person.seen_ms
        };
        median * (ANSWER_SPREAD * ANSWER_SPREAD / 2.0).exp()
    }

    /// An answer's expected time: its mean time, with recall in expectation.
    #[must_use]
    pub fn expected_ms(&self, asked: Asked) -> f64 {
        if asked.new {
            return self.mean_ms(true, false);
        }
        asked.recall * self.mean_ms(false, false) + (1.0 - asked.recall) * self.mean_ms(false, true)
    }

    /// The answer's time drawn again, with whether it is remembered.
    pub fn redraw_ms(&mut self, asked: Asked) -> u32 {
        let again = !asked.new && self.next() >= asked.recall;
        self.time_ms(asked.new, again)
    }

    /// A standard normal draw.
    fn normal(&mut self) -> f64 {
        let (a, b) = (self.next(), self.next());
        box_muller(a, b)
    }

    /// A number in [0, 1): xorshift, so a seed always gives the same learner.
    fn next(&mut self) -> f64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        unit(self.state)
    }
}

/// A number in [0, 1) from a word's top 53 bits.
fn unit(word: u64) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "53 bits fit an f64 exactly")]
    let fraction = (word >> 11) as f64 / (1u64 << 53) as f64;
    fraction
}

/// A standard normal draw from two uniform ones (Box and Muller).
fn box_muller(a: f64, b: f64) -> f64 {
    (-2.0 * (1.0 - a).ln()).sqrt() * (std::f64::consts::TAU * b).cos()
}

/// One step of splitmix64: a well-mixed word from any other.
const fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
