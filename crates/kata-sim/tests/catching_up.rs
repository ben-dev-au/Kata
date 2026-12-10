// SPDX-License-Identifier: AGPL-3.0-or-later
//! Home's catching-up promise against what happens: many made-up study
//! histories, each a break and then the learner studying every day at its
//! daily time, answering by its own memory (so some answers are Again).
//! The promise made the day back is compared with the days it took to
//! answer what waited that day.

use kata_core::store::ORDER;
use kata_sim::learner::Learner;
use kata_sim::scenario::{Course, Scenario};
use kata_sim::{Options, run_watched};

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
/// count the day back as the first.
///
/// The promise covers what waits on the day back and those cards' own
/// returns: topics added later can't be known that day, and adding them is
/// the learner's choice. So `took` ends on the first day whose offer, on
/// opening, holds every prompt that was due on the day back and is still
/// to answer: not answered since, or come back due. `took_all` ends on the
/// first day whose offer leaves nothing due out at all, later topics' cards
/// too; it is shown, not held to the target.
#[derive(Clone, Copy, Debug)]
struct Kept {
    history: History,
    promised: u32,
    took: u32,
    took_all: u32,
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
    let options = Options { watch_from: Some(history.back()), whole_offer: false };
    let outcome = run_watched(&history.scenario(), learner, ORDER, options);
    let back = history.back() as usize;
    let promised = outcome.per_day[back].catching_up_days?;
    let days = |d: usize| u32::try_from(d - back + 1).unwrap_or(u32::MAX);
    let normal = (back..outcome.per_day.len()).find(|&d| outcome.per_day[d].catching_up_days.is_none());
    let took_all = normal.map_or(AFTER, days);
    let took = outcome.caught_up.map_or(AFTER, |d| days(d as usize));
    Some(Kept { history, promised, took, took_all })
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
    for k in &kept {
        println!(
            "{:?} promised {} took {} ({:+}), all cards {} ({:+})",
            k.history,
            k.promised,
            k.took,
            k.late(),
            k.took_all,
            i64::from(k.took_all) - i64::from(k.promised)
        );
    }
    let all = Lateness::of(kept.iter().map(|k| i64::from(k.took_all) - i64::from(k.promised)).collect());
    println!("{} histories, all cards (shown only): {all}", kept.len());
    let waited = Lateness::of(kept.iter().map(|k| k.late()).collect());
    println!("{} histories, what waited the day back: {waited}", kept.len());
    let Lateness { median, p90, least, short_share, .. } = waited;
    assert!(kept.len() >= 48, "most histories have work waiting the day back: {}", kept.len());
    assert!(median.abs() <= 1, "median {median:+} days late");
    assert!(short_share <= 0.2, "{:.0}% took longer than promised", 100.0 * short_share);
    assert!(p90 <= 1, "p90 {p90:+} days late");
    assert!(least >= -7, "a history done {} days sooner than promised", -least);
}

/// Days late over the histories (above 0 late, below 0 early).
struct Lateness {
    median: i64,
    p90: i64,
    most: i64,
    least: i64,
    short_share: f64,
}

impl Lateness {
    fn of(mut late: Vec<i64>) -> Self {
        late.sort_unstable();
        let short = late.iter().filter(|&&d| d > 0).count();
        #[allow(clippy::cast_precision_loss, reason = "a few dozen histories")]
        let short_share = short as f64 / late.len() as f64;
        Self {
            median: at(&late, 0.5),
            p90: at(&late, 0.9),
            most: late[late.len() - 1],
            least: late[0],
            short_share,
        }
    }
}

impl std::fmt::Display for Lateness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "days late: median {:+}, p90 {:+}, most {:+}, least {:+}; short {:.0}%",
            self.median,
            self.p90,
            self.most,
            self.least,
            100.0 * self.short_share
        )
    }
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
