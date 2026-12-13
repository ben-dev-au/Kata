// SPDX-License-Identifier: AGPL-3.0-or-later
//! A made-up learner studying with a real library, day by day, to measure
//! how a day's study is chosen: minutes a day, days catching up, recall on
//! assessment days. Dev only; never part of the app.

pub mod learner;
pub mod scenario;
pub mod workers;

use std::collections::{HashMap, HashSet};

use kata_core::clock::{ManualClock, WallClock as _};
use kata_core::date::LocalDate;
use kata_core::day::Day as LocalDay;
use kata_core::event::{CardField, DeckField};
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::scheduler::{DAY_MS, PromptSchedule};
use kata_core::settings::Setting;
use kata_core::store::{Library, ORDER, Order};

use crate::learner::{Asked, Learner};
use crate::scenario::{Course, Scenario};

/// Day 0, a Monday. Days run midnight to midnight, UTC.
const FIRST_DAY: &str = "2027-01-04";
/// The learner studies at 9 in the morning; assessments are earlier.
const STUDY_AT_MS: i64 = 9 * 3_600_000;
/// The share of each read answered before reading the day again: a quarter,
/// so reads come closer together as the time runs out, and the learner stops
/// within an answer or two of it, as the research's learner did.
const READ_AGAIN_AFTER: usize = 4;
/// No day answers more, whatever is offered: a guard, never reached by the
/// built-in scenarios.
const MOST_A_DAY: u32 = 5_000;

/// One simulated day.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Day {
    pub minutes: f64,
    /// Prompts the day offered when the learner opened it.
    pub offered: u32,
    pub answered: u32,
    /// Prompts answered for the first time.
    pub new_answered: u32,
    /// Prompts studied early, before a holiday.
    pub early_answered: u32,
    /// What the day said catching up would take, if anything.
    pub catching_up_days: Option<u32>,
    /// With [`Options::whole_offer`], the minutes the offer's answers were
    /// expected to take: each at the learner's mean time, recall in
    /// expectation.
    pub expected_minutes: f64,
    /// With [`Options::whole_offer`], each answer as it was asked.
    pub asked: Vec<Asked>,
}

/// One topic's assessment: the mean predicted recall of its must-learn
/// prompts that morning, 0 for one never answered.
#[derive(Clone, PartialEq, Debug)]
pub struct Assessed {
    pub topic: u32,
    pub day: u32,
    pub must_recall: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Outcome {
    pub per_day: Vec<Day>,
    pub assessments: Vec<Assessed>,
    /// With [`Options::watch_from`], the first day from it on whose first
    /// offer held every prompt that waited (was due) that day and is still
    /// to answer: not answered since, or come back due. `None` if no day did.
    pub caught_up: Option<u32>,
}

/// How a run is watched and studied, past its scenario.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Options {
    /// The day whose waiting prompts [`Outcome::caught_up`] follows.
    pub watch_from: Option<u32>,
    /// The learner answers the whole of each day's first offer and stops,
    /// so a day's minutes are the time its offer took.
    pub whole_offer: bool,
    /// How many times as long the learner takes over each topic's answers,
    /// topic by topic in turn (the first topic the first, and round again),
    /// or `None` for the same over every topic.
    pub topic_speed: Option<&'static [f64]>,
}

/// What waited on the watched day, and which of it has been answered since.
struct Watch {
    from: u32,
    waited: Option<Vec<PromptRef>>,
    answered: HashSet<PromptRef>,
    done: Option<u32>,
}

/// A course topic: its deck and must-learn prompts.
struct Topic {
    must: Vec<PromptRef>,
    assessed_on: Option<u32>,
}

struct Run {
    lib: Library,
    clock: ManualClock,
    learner: Learner,
    /// Each prompt's schedule after its latest answer: the learner is the
    /// library's only device, so its answers are every change.
    known: HashMap<PromptRef, PromptSchedule>,
    topics: Vec<Topic>,
    /// Each course card's topic.
    topic_of: HashMap<CardId, u32>,
    watch: Option<Watch>,
    options: Options,
}

/// Runs `scenario` for a learner `seed` makes, with today's order. The same
/// seed gives the same run.
///
/// # Panics
/// If the library refuses something the run does, which is a bug.
#[must_use]
pub fn run(scenario: &Scenario, seed: u64) -> Outcome {
    run_with(scenario, seed, ORDER)
}

/// [`run`] with older prompts taken in `order`.
///
/// # Panics
/// As [`run`].
#[must_use]
pub fn run_with(scenario: &Scenario, seed: u64, order: Order) -> Outcome {
    run_by(scenario, Learner::new(seed), order)
}

/// [`run_with`] for this `learner`, seeded as its own seed.
///
/// # Panics
/// As [`run`].
#[must_use]
pub fn run_by(scenario: &Scenario, learner: Learner, order: Order) -> Outcome {
    run_watched(scenario, learner, order, Options::default())
}

/// [`run_by`] watched and studied as `options` says.
///
/// # Panics
/// As [`run`].
#[must_use]
pub fn run_watched(scenario: &Scenario, learner: Learner, order: Order, options: Options) -> Outcome {
    let seed = learner.seed();
    kata_core::ids::seed_ids(seed);
    let first: LocalDate = FIRST_DAY.parse().expect("a date");
    let midnight = first.days_since_1970() * DAY_MS;
    let clock = ManualClock::new(midnight);
    let lib = Library::open_in_memory(Box::new(clock.clone())).expect("an in-memory library opens");
    let watch =
        options.watch_from.map(|from| Watch { from, waited: None, answered: HashSet::new(), done: None });
    let mut run = Run {
        lib,
        clock,
        learner,
        known: HashMap::new(),
        topics: Vec::new(),
        topic_of: HashMap::new(),
        watch,
        options,
    };
    run.settings(scenario, first);
    let mut outcome = Outcome { per_day: Vec::new(), assessments: Vec::new(), caught_up: None };
    for day in 0..scenario.days {
        let day_start = midnight + i64::from(day) * DAY_MS;
        run.clock.set(day_start + STUDY_AT_MS);
        if let Some(course) = &scenario.course {
            run.arrive(course, day, first);
        }
        outcome.assessments.extend(run.assess(day));
        let away = scenario.away.iter().any(|&(from, to)| (from..=to).contains(&day));
        // Learners study in UTC, whose days are all 24 hours.
        let info = LocalDay::utc(day_start);
        outcome.per_day.push(if away {
            Day::default()
        } else {
            run.study(day, &info, order, scenario.study_early)
        });
    }
    outcome.caught_up = run.watch.and_then(|w| w.done);
    outcome
}

impl Run {
    fn settings(&mut self, scenario: &Scenario, first: LocalDate) {
        let minutes = scenario.daily_minutes.map_or_else(|| "null".to_owned(), |m| m.to_string());
        self.lib.set_setting(Setting::DailyMinutes, &minutes).expect("a daily time");
        let easy: Vec<String> = scenario.easy_days.iter().map(ToString::to_string).collect();
        self.lib.set_setting(Setting::EasyDays, &format!("[{}]", easy.join(","))).expect("easy days");
        let date = |day: u32| first.add_days(i64::from(day)).expect("within the calendar");
        let holidays: Vec<String> = scenario
            .holidays
            .iter()
            .map(|&(from, to)| format!(r#"{{"from":"{}","to":"{}"}}"#, date(from), date(to)))
            .collect();
        self.lib.set_setting(Setting::Holidays, &format!("[{}]", holidays.join(","))).expect("holidays");
    }

    /// A course's new topic arrives on each week's first day.
    fn arrive(&mut self, course: &Course, day: u32, first: LocalDate) {
        let topic = day / 7;
        if !day.is_multiple_of(7) || topic >= course.weeks {
            return;
        }
        let deck: DeckId = self.lib.create_deck(&format!("Topic {topic}"), None).expect("a deck");
        let cards = (0..course.per_topic)
            .map(|k| NewCard {
                kind: CardKind::Basic,
                front: format!("Topic {topic}, question {k}"),
                back: format!("Answer {k}"),
                extra: String::new(),
                tags: vec![],
            })
            .collect();
        let ids = self.lib.add_cards(deck, cards).expect("the topic's cards");
        self.topic_of.extend(ids.iter().map(|&id| (id, topic)));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a share of a few hundred cards"
        )]
        let must = (course.must_share * course.per_topic as f32).round() as usize;
        for &id in &ids[must.min(ids.len())..] {
            self.lib.edit_card(id, vec![CardField::Nice(true)]).expect("a nice-to-learn mark");
        }
        let assessed_on = course.assess_after.map(|after| day + after);
        if let Some(on) = assessed_on {
            let date = first.add_days(i64::from(on)).expect("within the calendar").to_string();
            self.lib.set_deck(deck, vec![DeckField::Assessments(vec![date])]).expect("an assessment date");
        }
        let must = ids[..must.min(ids.len())].iter().map(|&card| PromptRef { card, key: PromptKey::Front });
        self.topics.push(Topic { must: must.collect(), assessed_on });
    }

    /// Topics assessed this morning, before the day's study.
    fn assess(&self, day: u32) -> Vec<Assessed> {
        let now = self.clock.now_ms();
        let topics = self.topics.iter().zip(0u32..).filter(|(t, _)| t.assessed_on == Some(day));
        topics
            .map(|(t, topic)| {
                let total: f64 = t.must.iter().map(|p| self.learner.recall(*p, self.known.get(p), now)).sum();
                #[allow(clippy::cast_precision_loss, reason = "a count of cards")]
                let must_recall = if t.must.is_empty() { 0.0 } else { total / t.must.len() as f64 };
                Assessed { topic, day, must_recall }
            })
            .collect()
    }

    /// A day's study as the app asks it: today's offer, a page at a time,
    /// read again after each page, until it offers nothing.
    fn study(&mut self, n: u32, day: &LocalDay, order: Order, study_early: bool) -> Day {
        let mut result = Day::default();
        let mut spent_ms: u64 = 0;
        let mut first_read = true;
        while result.answered < MOST_A_DAY {
            let today = self.lib.today_with(day, order).expect("today's view");
            if first_read {
                result.offered = u32::try_from(today.offered.len()).unwrap_or(u32::MAX);
                // As Home reads it: on its own, after the counts.
                result.catching_up_days = if today.due_left_out {
                    self.lib.catching_up_with(day, order).expect("catching up")
                } else {
                    None
                };
                first_read = false;
                self.watch_offer(n, &today.offered);
                if self.options.whole_offer {
                    for prompt in today.offered {
                        let new = !self.known.contains_key(&prompt);
                        let asked = self.asked(prompt);
                        let expected = self.learner.expected_ms(asked) * self.speed(prompt) / 60_000.0;
                        result.expected_minutes += expected;
                        result.asked.push(asked);
                        spent_ms += u64::from(self.answer(prompt));
                        result.answered += 1;
                        result.new_answered += u32::from(new);
                    }
                    break;
                }
            }
            if today.offered.is_empty() {
                // What's left of the day's time can go to studying early.
                let left = today.budget_ms.map_or(0, |b| b.saturating_sub(today.used_ms));
                if !study_early || left == 0 || today.early.is_empty() {
                    break;
                }
                let mut early_ms = 0;
                for prompt in today.early {
                    if early_ms >= left {
                        break;
                    }
                    let ms = u64::from(self.answer(prompt));
                    (early_ms, spent_ms) = (early_ms + ms, spent_ms + ms);
                    result.answered += 1;
                    result.early_answered += 1;
                }
                continue;
            }
            let take = today.offered.len().div_ceil(READ_AGAIN_AFTER);
            for prompt in today.offered.into_iter().take(take) {
                let new = !self.known.contains_key(&prompt);
                spent_ms += u64::from(self.answer(prompt));
                result.answered += 1;
                result.new_answered += u32::from(new);
            }
        }
        #[allow(clippy::cast_precision_loss, reason = "minutes in a day")]
        let minutes = spent_ms as f64 / 60_000.0;
        result.minutes = minutes;
        result
    }

    /// On day `n`'s first read: notes what waits on the watched day, and
    /// whether this offer holds all of it still to answer.
    fn watch_offer(&mut self, n: u32, offered: &[PromptRef]) {
        let now = self.clock.now_ms();
        let Some(watch) = &mut self.watch else { return };
        if n < watch.from || watch.done.is_some() {
            return;
        }
        let due = |p: &PromptRef| self.known.get(p).and_then(|s| s.due_ms).is_some_and(|due| due <= now);
        let waited =
            watch.waited.get_or_insert_with(|| self.known.keys().filter(|p| due(p)).copied().collect());
        let offered: HashSet<&PromptRef> = offered.iter().collect();
        let open = waited.iter().filter(|p| !watch.answered.contains(p) || due(p));
        if open.into_iter().all(|p| offered.contains(p)) {
            watch.done = Some(n);
        }
    }

    /// How many times as long the learner takes over `prompt`'s topic.
    fn speed(&self, prompt: PromptRef) -> f64 {
        self.options
            .topic_speed
            .zip(self.topic_of.get(&prompt.card))
            .and_then(|(speeds, &topic)| speeds.get(topic as usize % speeds.len().max(1)).copied())
            .unwrap_or(1.0)
    }

    /// `prompt` as it is asked now.
    fn asked(&self, prompt: PromptRef) -> Asked {
        let schedule = self.known.get(&prompt);
        let new = schedule.is_none_or(|s| s.memory.is_none());
        Asked { new, recall: self.learner.recall(prompt, schedule, self.clock.now_ms()) }
    }

    /// The learner answers one prompt; gives the time it took.
    fn answer(&mut self, prompt: PromptRef) -> u32 {
        let now = self.clock.now_ms();
        if let Some(watch) = &mut self.watch
            && watch.waited.is_some()
        {
            watch.answered.insert(prompt);
        }
        let schedule = self.known.get(&prompt);
        let new = schedule.is_none_or(|s| s.memory.is_none());
        let again = !self.learner.remembers(prompt, schedule, now);
        let ms = self.learner.time_ms(new, again);
        let speed = self.speed(prompt);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "an answer's ms")]
        let ms = (f64::from(ms) * speed).round() as u32;
        self.clock.advance(i64::from(ms));
        let grade = if again { Grade::Again } else { Grade::Good };
        let done = self.lib.review(prompt, grade, StudyMode::Flip, ms).expect("an answer");
        self.known.insert(prompt, done.schedule);
        ms
    }
}
