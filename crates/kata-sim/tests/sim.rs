// SPDX-License-Identifier: AGPL-3.0-or-later
//! The simulator itself (runs repeat exactly), and the day it runs: within
//! the time, back to normal when it said, must-learn kept near the research.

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

/// Days over the daily time, with the minute the research allowed for the
/// last answer running on.
fn days_over(outcome: &kata_sim::Outcome, minutes: u32) -> Vec<usize> {
    let limit = f64::from(minutes) + 1.0;
    outcome.per_day.iter().enumerate().filter(|(_, d)| d.minutes > limit).map(|(n, _)| n).collect()
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_missed_fortnight_has_no_day_over_the_time() {
    let scenario = scenario::missed_fortnight();
    for seed in 1..=4 {
        let outcome = run(&scenario, seed);
        assert_eq!(days_over(&outcome, 20), Vec::<usize>::new(), "seed {seed}");
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn it_is_back_to_normal_within_the_days_promised() {
    let scenario = scenario::missed_fortnight();
    let back = scenario.away[0].1 as usize + 1;
    for seed in 1..=4 {
        let outcome = run(&scenario, seed);
        let promised = outcome.per_day[back].catching_up_days.expect("work waits after two weeks away");
        let normal = (back..outcome.per_day.len()).find(|&d| outcome.per_day[d].catching_up_days.is_none());
        let normal = normal.expect("normal again");
        assert!(
            normal <= back + promised as usize,
            "seed {seed}: promised {promised} days, normal on day {normal}"
        );
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn current_new_cards_keep_coming_while_older_catch_up() {
    let scenario = scenario::missed_fortnight();
    let back = scenario.away[0].1 as usize + 1;
    let outcome = run(&scenario, 1);
    let catching_up: Vec<&kata_sim::Day> =
        outcome.per_day[back..].iter().take_while(|d| d.catching_up_days.is_some()).collect();
    assert!(catching_up.len() > 1, "{catching_up:?}");
    let first_answers: u32 = catching_up.iter().map(|d| d.new_answered).sum();
    assert!(first_answers > 0, "new cards wait for nothing: {catching_up:?}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn the_course_keeps_must_learn_near_the_research_figure() {
    let course = scenario::course_150_away_10();
    let outcomes: Vec<kata_sim::Outcome> = std::thread::scope(|s| {
        let runs: Vec<_> = (1..=20)
            .map(|seed| {
                s.spawn({
                    let course = &course;
                    move || run(course, seed)
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let recall: Vec<f64> =
        outcomes.iter().flat_map(|o| o.assessments.iter().map(|a| a.must_recall)).collect();
    #[allow(clippy::cast_precision_loss, reason = "a few hundred assessments")]
    let mean = recall.iter().sum::<f64>() / recall.len() as f64;
    assert!(mean >= 0.85, "mean must-learn recall on assessment days {mean:.3}; the research found 0.91");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug; run with --release")]
fn a_holiday_with_study_early_has_no_wall_after() {
    let holiday = scenario::holiday();
    let (from, to) = holiday.holidays[0];
    let back = to as usize + 1;
    for seed in 1..=4 {
        let outcome = run(&holiday, seed);
        for day in from..=to {
            assert_eq!(outcome.per_day[day as usize].answered, 0, "seed {seed}: a holiday offers nothing");
        }
        let before = &outcome.per_day[from as usize - 2..from as usize];
        assert!(before.iter().any(|d| d.early_answered > 0), "seed {seed}: {before:?}");
        let day_back = &outcome.per_day[back];
        assert_eq!(day_back.catching_up_days, None, "seed {seed}: {day_back:?}");
        // The wall: the week's reviews held over to the day back, crowding out
        // its new cards. Studying early takes most of them before.
        let skipped = run(&Scenario { study_early: false, ..holiday.clone() }, seed);
        let reviews = |d: &kata_sim::Day| d.answered - d.new_answered;
        assert!(
            2 * reviews(day_back) < reviews(&skipped.per_day[back]),
            "seed {seed}: {day_back:?} against {:?}",
            skipped.per_day[back]
        );
    }
}
