// SPDX-License-Identifier: AGPL-3.0-or-later
//! Home's catching-up promise against what happens: many made-up study
//! histories, each a break and then the learner studying every day at its
//! daily time, answering by its own memory (so some answers are Again).
//! The promise made the day back is compared with the days it took until
//! nothing due was left out.

use kata_core::store::ORDER;
use kata_sim::learner::Learner;
use kata_sim::run_by;
use kata_sim::scenario::{Course, Scenario};

/// Days after the break that a history runs on for; a promise not kept by
/// then counts as taking this long.
const AFTER: u32 = 60;

/// One history: weeks studied before the break, cards a week, minutes a
/// day, days away, and the learner's seed.
#[derive(Clone, Copy, Debug)]
struct History {
    weeks_before: u32,
    per_topic: u32,
    minutes: u32,
    away: u32,
    seed: u64,
}

impl History {
    /// The `n`th history: each setting steps through its range at its own
    /// pace, so the histories mix them.
    fn nth(n: u32) -> Self {
        Self {
            weeks_before: 4 + n % 7,
            per_topic: [20, 30, 40, 60][(n / 2 % 4) as usize],
            minutes: [10, 15, 20, 30][(n / 3 % 4) as usize],
            away: 10 + (n * 7) % 19,
            seed: u64::from(n) + 1,
        }
    }

    /// The break starts on a week's first day, before that week's topic.
    fn from(self) -> u32 {
        self.weeks_before * 7
    }

    fn back(self) -> u32 {
        self.from() + self.away
    }

    fn scenario(self) -> Scenario {
        let days = self.back() + AFTER;
        Scenario {
            days,
            daily_minutes: Some(self.minutes),
            away: vec![(self.from(), self.back() - 1)],
            easy_days: vec![],
            holidays: vec![],
            study_early: true,
            // Topics keep arriving through the break and after it.
            course: Some(Course {
                weeks: days.div_ceil(7),
                per_topic: self.per_topic,
                must_share: 1.0,
                assess_after: None,
            }),
        }
    }
}

/// What one history promised the day back, and the days it took. Both
/// count the day back as the first, and the last is the first day whose
/// offer leaves nothing due out: its offer finishes the catching up.
#[derive(Clone, Copy, Debug)]
struct Kept {
    history: History,
    promised: u32,
    took: u32,
}

impl Kept {
    /// Days late (above 0) or early (below 0).
    fn late(self) -> i64 {
        i64::from(self.took) - i64::from(self.promised)
    }
}

/// How much longer than another answer an Again answer takes.
#[derive(Clone, Copy, Debug)]
enum Again {
    /// No longer, as Kata's cost rule counts it: every seen answer at the
    /// median time.
    AsCounted,
    /// The time to read the answer too, as FSRS's answer times have it.
    AsMeasured,
}

fn measure(history: History, again: Again) -> Option<Kept> {
    let learner = Learner::new(history.seed);
    let learner = match again {
        Again::AsCounted => learner.again_taking(0),
        Again::AsMeasured => learner,
    };
    let outcome = run_by(&history.scenario(), learner, ORDER);
    let back = history.back() as usize;
    let promised = outcome.per_day[back].catching_up_days?;
    let normal = (back..outcome.per_day.len()).find(|&d| outcome.per_day[d].catching_up_days.is_none());
    let took = normal.map_or(AFTER, |d| u32::try_from(d - back + 1).unwrap_or(u32::MAX));
    Some(Kept { history, promised, took })
}

/// The value at `share` of the way up the sorted `values`.
fn at(values: &[i64], share: f64) -> i64 {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an index into a few dozen values"
    )]
    let i = ((values.len() - 1) as f64 * share).round() as usize;
    values[i]
}

/// Holds the promise to its target over 64 histories, answered with
/// `again`'s times.
///
/// The accuracy Home's promise is held to over these histories:
/// - the median history is within a day of its promise, either way;
/// - at most one in five takes longer than promised;
/// - nine in ten take at most a day longer than promised;
/// - none is done more than a week sooner than promised.
///
/// "About N days" may be a day out in a typical case, but a promise that
/// runs short is the one that lets the learner down, so it must be rare
/// and small. An estimate of expected work, with random answers around it,
/// still runs short some of the time; counting the last part day as a
/// whole one keeps that to a minority. A promise far too long misleads
/// too: it tells someone the way back is longer than it is.
fn keeps_its_promise(again: Again) {
    let histories: Vec<History> = (0..64).map(History::nth).collect();
    let kept: Vec<Kept> = std::thread::scope(|s| {
        let runs: Vec<_> = histories.iter().map(|&h| s.spawn(move || measure(h, again))).collect();
        runs.into_iter().filter_map(|r| r.join().expect("a run")).collect()
    });
    let mut late: Vec<i64> = kept.iter().map(|k| k.late()).collect();
    late.sort_unstable();
    let short = late.iter().filter(|&&d| d > 0).count();
    let (median, p90) = (at(&late, 0.5), at(&late, 0.9));
    #[allow(clippy::cast_precision_loss, reason = "a few dozen histories")]
    let short_share = short as f64 / late.len() as f64;
    for k in &kept {
        println!("{:?} promised {} took {} ({:+})", k.history, k.promised, k.took, k.late());
    }
    println!(
        "{} histories; days late: median {median:+}, p90 {p90:+}, most {:+}, least {:+}; short {short} ({:.0}%)",
        late.len(),
        late[late.len() - 1],
        late[0],
        100.0 * short_share
    );
    assert!(kept.len() >= 48, "most histories have work waiting the day back: {}", kept.len());
    assert!(median.abs() <= 1, "median {median:+} days late");
    assert!(short_share <= 0.2, "{:.0}% took longer than promised", 100.0 * short_share);
    assert!(p90 <= 1, "p90 {p90:+} days late");
    assert!(late[0] >= -7, "a history done {} days sooner than promised", -late[0]);
}

/// A learner whose Again answers take no longer than any other, so the
/// promise is measured on its model of who comes back and when alone.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept() {
    keeps_its_promise(Again::AsCounted);
}

/// A learner whose Again answers take longer, reading the answer: as
/// much longer as the FSRS simulator's default answer times have them
/// (see `kata_sim::learner`). The estimate prices the part of each answer
/// it expects forgotten at the person's own Again time, so the promise
/// holds for them too.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept_reading_forgotten_answers() {
    keeps_its_promise(Again::AsMeasured);
}
