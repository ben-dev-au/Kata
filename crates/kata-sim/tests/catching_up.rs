// SPDX-License-Identifier: AGPL-3.0-or-later
//! Home's catching-up promise against what happens: many made-up study
//! histories, each a break and then the learner studying every day at its
//! daily time, answering by its own memory (so some answers are Again).
//! The promise made the day back is compared with the days it took to
//! answer what waited that day.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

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
            // Topics keep arriving through the break, and none from the day
            // back on: Home promises to catch up on what is waiting then
            // (decision 106), so the histories measure that promise without
            // cards added after the return. Each history used to add a topic
            // a week to its end.
            course: Some(Course {
                weeks: self.back().div_ceil(7),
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
/// returns (decision 106): no topic is added from that day on. So `took`
/// ends on the first day whose offer, on opening, holds every prompt that
/// was due on the day back and is still to answer: not answered since, or
/// come back due. `took_all` ends on the first day whose offer leaves
/// nothing due out at all, the cards new on the day back too; it is shown,
/// not held to the target.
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

/// Who answers: how they remember, and how long Again answers take.
#[derive(Clone, Copy, Debug)]
enum Again {
    /// FSRS's own predictions, every seen answer at one time, Again too.
    AsCounted,
    /// FSRS's own predictions, Again answers taking the time to read the
    /// answer too, as FSRS's answer times have it.
    AsMeasured,
    /// A learner of their own: forgetting faster or slower than FSRS's
    /// defaults predict, card by card, with answer times spread about their
    /// own medians (see `kata_sim::learner`). The estimate knows them only
    /// by their review log.
    Own,
}

/// Quick topics and slow ones in turn: about 8 s and 30 s a seen answer,
/// the learner's own times scaled by 0.8 and 3.
const SPEEDS: &[f64] = &[0.8, 3.0];

fn measure(history: History, again: Again) -> Option<Kept> {
    measure_at(history, again, None)
}

/// [`measure`], each topic's answers taking `speeds` times as long in turn.
fn measure_at(history: History, again: Again, speeds: Option<&'static [f64]>) -> Option<Kept> {
    let learner = match again {
        Again::AsCounted => Learner::new(history.seed).again_taking(0),
        Again::AsMeasured => Learner::new(history.seed),
        Again::Own => Learner::own(history.seed),
    };
    let options = Options { watch_from: Some(history.back()), whole_offer: false, topic_speed: speeds };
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

/// Histories the promise is held to its target over: enough that the 95%
/// interval of the share running short (about 2 points either way at 15%)
/// sits under its bound, and that the p90 doesn't move from run to run.
const HISTORIES: u32 = 1_024;

/// Holds the promise to its target over `count` histories, answered by
/// `again`'s learner.
///
/// The accuracy Home's promise is held to over these histories:
/// - the median history is within a day of its promise, either way;
/// - at most one in five takes longer than promised: the Wilson 95%
///   interval of the share that does lies under a fifth;
/// - nine in ten take at most a day longer than promised;
/// - none is done more than a week sooner than promised.
///
/// "About N days" may be a day out in a typical case, but a promise that
/// runs short is the one that lets the learner down, so it must be rare
/// and small. An estimate of expected work, with random answers around it,
/// still runs short some of the time; counting the last part day as a
/// whole one keeps that to a minority. A promise far too long misleads
/// too: it tells someone the way back is longer than it is.
fn keeps_its_promise(again: Again, count: u32) {
    let kept = measure_all(again, count, None);
    for k in kept.iter().filter(|k| k.late() > 1 || k.late() < -3) {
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
    let Lateness { median, p90, least, short, .. } = waited;
    let (low, high) = wilson(short, kept.len());
    println!("short: 95% interval {:.1}% to {:.1}%", 100.0 * low, 100.0 * high);
    assert!(
        kept.len() * 4 >= count as usize * 3,
        "most histories have work waiting the day back: {}",
        kept.len()
    );
    assert!(median.abs() <= 1, "median {median:+} days late");
    assert!(high < 0.2, "{short} of {} took longer than promised: up to {:.1}%", kept.len(), 100.0 * high);
    assert!(p90 <= 1, "p90 {p90:+} days late");
    assert!(least >= -7, "a history done {} days sooner than promised", -least);
}

/// Measures the first `count` histories on all cores, in order.
fn measure_all(again: Again, count: u32, speeds: Option<&'static [f64]>) -> Vec<Kept> {
    let next = AtomicU32::new(0);
    let kept = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= count {
                        break;
                    }
                    if let Some(k) = measure_at(History::nth(n), again, speeds) {
                        kept.lock().expect("no run panics holding it").push((n, k));
                    }
                }
            });
        }
    });
    let mut kept = kept.into_inner().expect("no run panicked holding it");
    kept.sort_unstable_by_key(|&(n, _)| n);
    kept.into_iter().map(|(_, k)| k).collect()
}

/// The Wilson score interval, 95%, of `k` in `n`.
fn wilson(k: usize, n: usize) -> (f64, f64) {
    const Z: f64 = 1.96;
    #[allow(clippy::cast_precision_loss, reason = "counts of histories")]
    let (k, n) = (k as f64, n as f64);
    let p = k / n;
    let centre = p + Z * Z / (2.0 * n);
    let spread = Z * (p * (1.0 - p) / n + Z * Z / (4.0 * n * n)).sqrt();
    let scale = 1.0 + Z * Z / n;
    ((centre - spread) / scale, (centre + spread) / scale)
}

/// Days late over the histories (above 0 late, below 0 early).
struct Lateness {
    median: i64,
    p90: i64,
    most: i64,
    least: i64,
    /// Histories that took longer than promised, of `of`.
    short: usize,
    of: usize,
}

impl Lateness {
    fn of(mut late: Vec<i64>) -> Self {
        late.sort_unstable();
        Self {
            median: at(&late, 0.5),
            p90: at(&late, 0.9),
            most: late[late.len() - 1],
            least: late[0],
            short: late.iter().filter(|&&d| d > 0).count(),
            of: late.len(),
        }
    }
}

impl std::fmt::Display for Lateness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[allow(clippy::cast_precision_loss, reason = "counts of histories")]
        let short = 100.0 * self.short as f64 / self.of as f64;
        write!(
            f,
            "days late: median {:+}, p90 {:+}, most {:+}, least {:+}; short {} ({:.1}%)",
            self.median, self.p90, self.most, self.least, self.short, short
        )
    }
}

/// A learner whose Again answers take no longer than any other, so the
/// promise is measured on its model of who comes back and when alone.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept() {
    keeps_its_promise(Again::AsCounted, HISTORIES);
}

/// A learner whose Again answers take longer, reading the answer: as
/// much longer as the FSRS simulator's default answer times have them
/// (see `kata_sim::learner`). The estimate prices the part of each answer
/// it expects forgotten at the person's own Again time, so the promise
/// holds for them too.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept_reading_forgotten_answers() {
    keeps_its_promise(Again::AsMeasured, HISTORIES);
}

/// A learner the estimate's models don't describe: the promise rests on
/// what their review log shows.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept_for_a_learner_of_their_own() {
    keeps_its_promise(Again::Own, HISTORIES);
}

/// The share of promises that run short when the learner's decks differ in
/// speed, quick topics and slow ones in turn (decision 110), held to
/// `most`. What waits is priced by the decks it waits in, but a topic that
/// arrived during the break has no answers of its own yet, so its new
/// prompts are priced at everyone's time until it does. No estimate can
/// know that topic's speed, so these aren't held to the single-speed
/// target: each limit is the share measured with each deck priced by its
/// own times plus about 2 points. The sums are seeded, so a change that
/// moves a share more than that is worth a look. With one set of times
/// for every deck, 30 to 31% ran short in each.
fn runs_short_rarely_with_decks_of_different_speeds(again: Again, most: f64) {
    let kept = measure_all(again, HISTORIES, Some(SPEEDS));
    let waited = Lateness::of(kept.iter().map(|k| k.late()).collect());
    println!("{} histories, decks of different speeds: {waited}", kept.len());
    #[allow(clippy::cast_precision_loss, reason = "counts of histories")]
    let short = waited.short as f64 / waited.of as f64;
    assert!(short <= most, "{:.1}% of promises ran short", 100.0 * short);
}

/// Measured 17.4%.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept_with_decks_of_different_speeds() {
    runs_short_rarely_with_decks_of_different_speeds(Again::AsCounted, 0.20);
}

/// Measured 19.2%.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept_with_decks_of_different_speeds_reading_forgotten_answers() {
    runs_short_rarely_with_decks_of_different_speeds(Again::AsMeasured, 0.22);
}

/// Measured 26.4%. This learner's first answers in a slow topic often run
/// past a minute, and count in full in the day's time, judged by their
/// deck's usual answer. Judged by everyone's, many counted as distracted:
/// 15.3% ran short then, only because the learner studied past its daily
/// time.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_promise_after_a_break_is_kept_with_decks_of_different_speeds_for_a_learner_of_their_own() {
    runs_short_rarely_with_decks_of_different_speeds(Again::Own, 0.28);
}

/// A few histories, quick enough for a debug run: each promise made is a
/// count of days the history can reach, and none is far out.
#[test]
fn a_few_promises_after_a_break_are_near() {
    let kept: Vec<Kept> = (0..4).filter_map(|n| measure(History::nth(n), Again::Own)).collect();
    assert!(!kept.is_empty(), "work waits the day back in some");
    for k in kept {
        println!("{k:?}");
        assert!((1..=AFTER).contains(&k.promised), "{k:?}");
        assert!(k.late().abs() <= 7, "{k:?}");
    }
}

/// A history whose last days back are nearly full: an estimate that
/// stopped only once under half a prompt of all due work waited promised
/// more than a year here, for a catch-up done in under a month.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_nearly_full_day_still_ends_the_promise() {
    let history = History { weeks_before: 10, per_topic: 60, minutes: 10, away: 26, seed: 1063 };
    let kept = measure(history, Again::AsMeasured).expect("work waits the day back");
    println!("promised {} took {}", kept.promised, kept.took);
    assert!(kept.late().abs() <= 7, "promised {} for {} days", kept.promised, kept.took);
}

/// A history whose most overdue prompts are the most forgotten: when a few
/// of them stood for all that waited, the estimate counted too many coming
/// back and promised 15 days for a catch-up done in 9.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_most_overdue_prompts_do_not_stand_for_all_that_waits() {
    let history = History { weeks_before: 5, per_topic: 60, minutes: 10, away: 28, seed: 807 };
    let kept = measure(history, Again::AsCounted).expect("work waits the day back");
    println!("promised {} took {}", kept.promised, kept.took);
    assert!(kept.late().abs() <= 3, "promised {} for {} days", kept.promised, kept.took);
}
