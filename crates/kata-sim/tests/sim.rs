// SPDX-License-Identifier: AGPL-3.0-or-later
//! The simulator itself: runs repeat exactly, and a year is quick enough to
//! run on every change.

use std::time::{Duration, Instant};

use kata_sim::run;
use kata_sim::scenario::{self, Scenario};

#[test]
fn the_same_seed_gives_the_same_run() {
    let short = Scenario { days: 60, ..scenario::missed_fortnight() };
    let first = run(&short, 7);
    assert_eq!(first.per_day.len(), 60);
    assert!(first.per_day.iter().map(|d| d.answered).sum::<u32>() > 0, "the learner studied");
    assert_eq!(run(&short, 7), first);
    assert_ne!(run(&short, 8), first, "another seed, another learner");
}

#[test]
fn days_away_are_not_studied() {
    let short = Scenario { days: 60, ..scenario::missed_fortnight() };
    let outcome = run(&short, 3);
    let (from, to) = short.away[0];
    for day in from..=to {
        assert_eq!(outcome.per_day[day as usize], kata_sim::Day::default(), "day {day}");
    }
    // The day back has the absence's work waiting.
    let back = &outcome.per_day[to as usize + 1];
    assert!(back.answered > outcome.per_day[from as usize - 1].answered, "{back:?}");
}

#[test]
fn each_topic_is_assessed() {
    let course = Scenario { days: 40, ..scenario::course_150_away_10() };
    let outcome = run(&course, 1);
    // Topics arrive weekly and are assessed 13 days on: weeks 0 to 3 by day 39.
    let topics: Vec<u32> = outcome.assessments.iter().map(|a| a.topic).collect();
    assert_eq!(topics, [0, 1, 2, 3]);
    assert!(outcome.assessments.iter().all(|a| (0.0..=1.0).contains(&a.must_recall)));
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timed in release only")]
fn a_year_runs_in_under_10_seconds() {
    let start = Instant::now();
    let outcome = run(&scenario::steady(), 1);
    let took = start.elapsed();
    assert_eq!(outcome.per_day.len(), 365);
    assert!(took < Duration::from_secs(10), "{took:?}");
}
