// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether a day's offer fits its daily time: made-up histories in which
//! the learner answers the whole of each day's first offer, answering by
//! its own memory, and the time that took is set against the day's time.

use kata_core::store::ORDER;
use kata_sim::learner::Learner;
use kata_sim::scenario::{Course, Scenario};
use kata_sim::{Options, run_watched};

/// The `n`th history: a course of weekly topics, studied every day but for
/// a break, at its daily time.
fn history(n: u32) -> Scenario {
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
            assess_after: None,
        }),
    }
}

/// How much longer than the day's time each full day's offer took, as a
/// share of the day's time (below 0, shorter). A full day's offer leaves
/// due work out, so the day's time, not the work, is what it fills.
fn overruns(n: u32) -> Vec<f64> {
    let scenario = history(n);
    let budget = f64::from(scenario.daily_minutes.unwrap_or(0));
    let options = Options { watch_from: None, whole_offer: true };
    let outcome = run_watched(&scenario, Learner::new(u64::from(n) + 1), ORDER, options);
    let full = outcome.per_day.iter().filter(|d| d.answered > 0 && d.catching_up_days.is_some());
    full.map(|d| d.minutes / budget - 1.0).collect()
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

/// The time a full day's offer lists is the time it takes: on the median
/// full day it fits, and nine in ten run at most a twentieth over (answers
/// are random, so some days run over). An offer is a list the learner sees
/// and plans by, so one that runs over most days breaks a promise each day.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_days_offer_fits_its_time() {
    let mut over: Vec<f64> = std::thread::scope(|s| {
        let runs: Vec<_> = (0..32).map(|n| s.spawn(move || overruns(n))).collect();
        runs.into_iter().flat_map(|r| r.join().expect("a run")).collect()
    });
    over.sort_unstable_by(f64::total_cmp);
    let longer = over.iter().filter(|&&o| o > 0.0).count();
    #[allow(clippy::cast_precision_loss, reason = "a few hundred days")]
    let share = longer as f64 / over.len() as f64;
    let (median, p90, most) = (at(&over, 0.5), at(&over, 0.9), over[over.len() - 1]);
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
