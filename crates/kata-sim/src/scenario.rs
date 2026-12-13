// SPDX-License-Identifier: AGPL-3.0-or-later
//! What happens over the simulated days: the time set, days away, easy days,
//! holidays and the cards that arrive.

/// Days are counted from the first, 0. Ranges are first to last, inclusive.
#[derive(Clone, PartialEq, Debug)]
pub struct Scenario {
    pub days: u32,
    pub daily_minutes: Option<u32>,
    /// Days the learner doesn't open the app.
    pub away: Vec<(u32, u32)>,
    /// Weekdays, 1 Monday to 7 Sunday; the first day is a Monday.
    pub easy_days: Vec<u8>,
    /// Days set as holidays in the app.
    pub holidays: Vec<(u32, u32)>,
    /// Before a holiday, the learner studies early with the day's time left.
    pub study_early: bool,
    pub course: Option<Course>,
}

/// A deck a week, each a topic, for `weeks` weeks.
#[derive(Clone, PartialEq, Debug)]
pub struct Course {
    pub weeks: u32,
    pub per_topic: u32,
    /// The share of each topic that is must-learn; the rest is nice to learn.
    pub must_share: f32,
    /// Days after a topic arrives that it is assessed (its deck's date), or
    /// `None` for no assessments.
    pub assess_after: Option<u32>,
}

/// Every built-in scenario's name.
pub const NAMES: [&str; 6] =
    ["steady", "missed_fortnight", "holiday", "easy_days", "course_150_away_10", "exam_in_a_week"];

/// The built-in scenario named so.
#[must_use]
pub fn named(name: &str) -> Option<Scenario> {
    Some(match name {
        "steady" => steady(),
        "missed_fortnight" => missed_fortnight(),
        "holiday" => holiday(),
        "easy_days" => easy_days(),
        "course_150_away_10" => course_150_away_10(),
        "exam_in_a_week" => exam_in_a_week(),
        _ => return None,
    })
}

/// 40 new cards a week, all must-learn, unassessed.
const fn weekly(weeks: u32) -> Course {
    Course { weeks, per_topic: 40, must_share: 1.0, assess_after: None }
}

/// A year of 20 minutes a day, every day.
#[must_use]
pub fn steady() -> Scenario {
    Scenario {
        days: 365,
        daily_minutes: Some(20),
        away: vec![],
        easy_days: vec![],
        holidays: vec![],
        study_early: true,
        course: Some(weekly(52)),
    }
}

/// Two weeks not opening the app (days 40 to 53), unannounced.
#[must_use]
pub fn missed_fortnight() -> Scenario {
    Scenario { days: 120, away: vec![(40, 53)], course: Some(weekly(17)), ..steady() }
}

/// A week's holiday set in the app (days 40 to 46).
#[must_use]
pub fn holiday() -> Scenario {
    Scenario { days: 120, holidays: vec![(40, 46)], course: Some(weekly(17)), ..steady() }
}

/// Weekends easy.
#[must_use]
pub fn easy_days() -> Scenario {
    Scenario { days: 120, easy_days: vec![6, 7], course: Some(weekly(17)), ..steady() }
}

/// Round 23's course: 12 weekly topics of 150 cards, 70% must-learn, each
/// assessed two weeks after it arrives (day 13), 20 minutes a day, 10 days
/// missed (30 to 39). Runs to day 97, the research's final exam.
#[must_use]
pub fn course_150_away_10() -> Scenario {
    Scenario {
        days: 12 * 7 + 13 + 1,
        daily_minutes: Some(20),
        away: vec![(30, 39)],
        easy_days: vec![],
        holidays: vec![],
        study_early: true,
        course: Some(Course { weeks: 12, per_topic: 150, must_share: 0.7, assess_after: Some(13) }),
    }
}

/// Decision 96's case: 300 unseen cards, all must-learn, assessed in a week,
/// 60 minutes a day (the research's spike had no limit; the plan needs about
/// 50).
#[must_use]
pub fn exam_in_a_week() -> Scenario {
    Scenario {
        days: 8,
        daily_minutes: Some(60),
        away: vec![],
        easy_days: vec![],
        holidays: vec![],
        study_early: true,
        course: Some(Course { weeks: 1, per_topic: 300, must_share: 1.0, assess_after: Some(7) }),
    }
}
