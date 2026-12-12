// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether a day's offer fits its daily time: made-up histories in which
//! the learner answers the whole of each day's first offer, answering by
//! its own memory, and the time that took is set against the day's time.

use kata_core::store::ORDER;
use kata_sim::learner::Learner;
use kata_sim::scenario::{Course, Scenario};
use kata_sim::{Options, run_watched};

/// The `n`th history: a course of weekly topics, studied every day but for
/// a break, at its daily time, each topic assessed 13 days on if
/// `assessed`.
fn history(n: u32, assessed: bool) -> Scenario {
    let from = 28 + 7 * (n % 4);
    Scenario {
        days: from + 60,
        daily_minutes: Some([10, 15, 20, 30][(n / 4 % 4) as usize]),
        away: vec![(from, from + 9 + n % 3 * 5)],
        easy_days: vec![],
        holidays: vec![],
        study_early: false,
        course: Some(Course {
            weeks: (from + 60) / 7,
            per_topic: [30, 50][(n / 16) as usize],
            must_share: 1.0,
            assess_after: assessed.then_some(13),
        }),
    }
}

/// Quick topics and slow ones in turn: about 8 s and 30 s a seen answer,
/// the learner's own times scaled by 0.8 and 3.
const SPEEDS: &[f64] = &[0.8, 3.0];

/// How a history is answered: by whom, over how many topics, at what
/// speeds.
#[derive(Clone, Copy)]
struct Way {
    own: bool,
    assessed: bool,
    speeds: Option<&'static [f64]>,
}

/// One full day: how much longer than the day's time its offer took, and
/// was expected to take, each as a share of the day's time (below 0,
/// shorter); and, for a learner of their own, how much longer than expected
/// it took each time its answers are drawn again. A full day's offer leaves
/// due work out, so the day's time, not the work, is what it fills.
struct Full {
    took: f64,
    expected: f64,
    luck: Vec<f64>,
}

/// Times each full day's answers are drawn again.
const REDRAWS: u64 = 200;

fn full_days(n: u32, Way { own, assessed, speeds }: Way) -> Vec<Full> {
    let scenario = history(n, assessed);
    let budget = f64::from(scenario.daily_minutes.unwrap_or(0));
    let options = Options { watch_from: None, whole_offer: true, topic_speed: speeds };
    let seed = u64::from(n) + 1;
    let learner = if own { Learner::own(seed) } else { Learner::new(seed) };
    let outcome = run_watched(&scenario, learner, ORDER, options);
    let full = outcome.per_day.iter().filter(|d| d.answered > 0 && d.catching_up_days.is_some());
    // The same learner, drawn from the same seed, answering again.
    let mut again = Learner::own(seed);
    full.map(|d| {
        let expected_ms = d.expected_minutes * 60_000.0;
        let luck = if own {
            (0..REDRAWS)
                .map(|_| {
                    let ms: u64 = d.asked.iter().map(|&a| u64::from(again.redraw_ms(a))).sum();
                    #[allow(clippy::cast_precision_loss, reason = "ms in a day")]
                    let ms = ms as f64;
                    ms / expected_ms - 1.0
                })
                .collect()
        } else {
            Vec::new()
        };
        Full { took: d.minutes / budget - 1.0, expected: d.expected_minutes / budget - 1.0, luck }
    })
    .collect()
}

/// The value at `share` of the way up the sorted `values`.
fn at(values: &[f64], share: f64) -> f64 {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an index into a few hundred values"
    )]
    let i = ((values.len() - 1) as f64 * share).round() as usize;
    values[i]
}

/// `values` sorted, with their median, 90th percentile and most.
fn spread(mut values: Vec<f64>) -> (Vec<f64>, f64, f64, f64) {
    values.sort_unstable_by(f64::total_cmp);
    let (median, p90, most) = (at(&values, 0.5), at(&values, 0.9), values[values.len() - 1]);
    (values, median, p90, most)
}

fn days(own: bool) -> Vec<Full> {
    days_by(Way { own, assessed: false, speeds: None })
}

fn days_by(way: Way) -> Vec<Full> {
    std::thread::scope(|s| {
        let runs: Vec<_> = (0..32).map(|n| s.spawn(move || full_days(n, way))).collect();
        runs.into_iter().flat_map(|r| r.join().expect("a run")).collect()
    })
}

/// The time a full day's offer lists is the time it takes: on the median
/// full day it fits, and nine in ten run at most a twentieth over (answers
/// are random, so some days run over). An offer is a list the learner sees
/// and plans by, so one that runs over most days breaks a promise each day.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_days_offer_fits_its_time() {
    let (over, median, p90, most) = spread(days(false).iter().map(|d| d.took).collect());
    let longer = over.iter().filter(|&&o| o > 0.0).count();
    #[allow(clippy::cast_precision_loss, reason = "a few hundred days")]
    let share = longer as f64 / over.len() as f64;
    println!(
        "{} full days; over the daily time on {:.0}%; overrun: median {:+.1}%, p90 {:+.1}%, most {:+.1}%",
        over.len(),
        100.0 * share,
        100.0 * median,
        100.0 * p90,
        100.0 * most
    );
    assert!(median <= 0.0, "the median day's offer ran {:.1}% over", 100.0 * median);
    assert!(p90 <= 0.05, "one day in ten ran {:.1}% over or more", 100.0 * p90);
}

/// The same for learners of their own, whose answer times spread about
/// their medians (see `kata_sim::learner`). Their days spread with answer
/// luck no offer can size away, so the time a day takes isn't what is
/// held: a full day's offer, priced perfectly, still runs about 13% over
/// one day in ten (printed). What Kata controls is what it offers: each
/// full day's expected time for its prompts, at the learner's own mean
/// times with recall in expectation, is held to the day's time, the median
/// within 3% and nine in ten at most a twentieth over. What the days took
/// is printed alongside.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_days_offer_fits_its_time_for_a_learner_of_their_own() {
    let full = days(true);
    let (_, luck_median, luck_p90, _) = spread(full.iter().flat_map(|d| d.luck.iter().copied()).collect());
    let (_, took_median, took_p90, took_most) = spread(full.iter().map(|d| d.took).collect());
    let (expected, median, p90, most) = spread(full.iter().map(|d| d.expected).collect());
    println!(
        "{} full days; expected over the daily time: median {:+.1}%, p90 {:+.1}%, most {:+.1}%; \
         took: median {:+.1}%, p90 {:+.1}%, most {:+.1}%; answer luck alone: median {:+.1}%, p90 {:+.1}%",
        expected.len(),
        100.0 * median,
        100.0 * p90,
        100.0 * most,
        100.0 * took_median,
        100.0 * took_p90,
        100.0 * took_most,
        100.0 * luck_median,
        100.0 * luck_p90
    );
    assert!(median.abs() <= 0.03, "the median day's offer was expected to run {:+.1}% over", 100.0 * median);
    assert!(p90 <= 0.05, "one day in ten was expected to run {:.1}% over or more", 100.0 * p90);
}

/// A full day's expected time over its daily time, nine in ten days, for
/// a learner whose decks differ in speed, quick topics and slow ones in
/// turn (decision 110).
fn expected_p90(assessed: bool) -> f64 {
    let full = days_by(Way { own: false, assessed, speeds: Some(SPEEDS) });
    let (expected, median, p90, most) = spread(full.iter().map(|d| d.expected).collect());
    println!(
        "{} full days, decks of different speeds{}: expected over the daily time: median {:+.1}%, p90 {:+.1}%, most {:+.1}%",
        expected.len(),
        if assessed { ", assessed" } else { "" },
        100.0 * median,
        100.0 * p90,
        100.0 * most
    );
    p90
}

/// Each deck's prompts are priced by its own answer times, blended with
/// everyone's by credibility (decision 110), so a slow deck's offer isn't
/// priced at the quick decks' times. A new deck's first prompts still lean
/// on everyone's, which is most of what is left: measured, nine in ten
/// full days are expected to run at most 14.5% over. The limit is that
/// plus about 3 points. With one set of times for every deck, 40.3%.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_days_offer_fits_its_time_with_decks_of_different_speeds() {
    let p90 = expected_p90(false);
    assert!(p90 <= 0.18, "one day in ten was expected to run {:.1}% over or more", 100.0 * p90);
}

/// The same with each topic assessed 13 days on: measured 12.4%, limited
/// to that plus about 3 points. With one set of times, 38.6%.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_days_offer_fits_its_time_with_assessed_decks_of_different_speeds() {
    let p90 = expected_p90(true);
    assert!(p90 <= 0.15, "one day in ten was expected to run {:.1}% over or more", 100.0 * p90);
}
