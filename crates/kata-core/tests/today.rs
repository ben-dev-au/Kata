// SPDX-License-Identifier: AGPL-3.0-or-later
//! Today's view: with no daily time, Phase 6's rule; with one, the day's
//! time shared between current topics and older cards, must-learn first,
//! each prompt costing the time your own answers take.

mod common;

use std::collections::HashSet;

use common::{HOUR_MS, T0, card, device_at, send};
use kata_core::clock::{ManualClock, WallClock as _};
use kata_core::date::LocalDate;
use kata_core::day;
use kata_core::event::{CardField, DeckField, EntityRef};
use kata_core::ids::{DeckId, EventId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::scheduler::{DAY_MS, DEFAULT_RETENTION, Scheduler};
use kata_core::settings::Setting;
use kata_core::store::{Ask, DeckPlan, Library, Order, Scope, StudyQuery, Today};

/// Nine in the morning, 60 days after T0's day.
const NOW: i64 = (T0 / DAY_MS + 60) * DAY_MS + 9 * HOUR_MS;

/// A seen prompt's time with too few answers to measure, and an Again
/// answer's: half as long again, as FSRS's answer times have it (19.38 s to
/// a Good's 12.38 s).
const SEEN_MS: f64 = 10_000.0;
const AGAIN_MS: f64 = (10_000 * 1938 / 1238) as f64;

/// The UTC day holding `now`, as a device in UTC sees it.
fn day_of(now: i64) -> day::Day {
    day::Day::utc(now)
}

fn date_in(days: i64) -> String {
    LocalDate::from_days_since_1970(NOW.div_euclid(DAY_MS) + days).unwrap().to_string()
}

struct Day {
    lib: Library,
    clock: ManualClock,
}

impl Day {
    /// A library begun 400 days ago, so cards can be added in the past: its
    /// changes' clock only moves forward.
    fn new() -> Self {
        let (lib, clock) = device_at(NOW - 400 * DAY_MS);
        Self { lib, clock }
    }

    fn deck(&mut self, name: &str) -> DeckId {
        self.lib.create_deck(name, None).unwrap()
    }

    fn minutes(&mut self, minutes: u32) {
        self.clock.set(NOW);
        self.lib.set_setting(Setting::DailyMinutes, &minutes.to_string()).unwrap();
    }

    /// `n` cards added `days_ago`, never answered, in the order made.
    fn new_cards(&mut self, deck: DeckId, n: usize, days_ago: i64) -> Vec<PromptRef> {
        self.clock.set(NOW - days_ago * DAY_MS);
        let cards = (0..n).map(|i| card(CardKind::Basic, &format!("Card {i}"))).collect();
        let ids = self.lib.add_cards(deck, cards).unwrap();
        self.clock.set(NOW);
        ids.into_iter().map(|card| PromptRef { card, key: PromptKey::Front }).collect()
    }

    /// `n` cards added and first answered `days_ago`, a second apart: all
    /// due now, the first made the most overdue.
    fn due_cards(&mut self, deck: DeckId, n: usize, days_ago: i64) -> Vec<PromptRef> {
        let prompts = self.new_cards(deck, n, days_ago);
        self.clock.set(NOW - days_ago * DAY_MS);
        for &p in &prompts {
            self.clock.advance(1_000);
            self.lib.review(p, Grade::Good, StudyMode::Flip, 25_000).unwrap();
        }
        self.clock.set(NOW);
        prompts
    }

    fn mark_nice(&mut self, prompts: &[PromptRef]) {
        for p in prompts {
            self.lib.edit_card(p.card, vec![CardField::Nice(true)]).unwrap();
        }
    }

    /// An answer given now that took `ms`.
    fn answer(&mut self, prompt: PromptRef, ms: u32) -> EventId {
        self.clock.advance(1_000);
        self.lib.review(prompt, Grade::Good, StudyMode::Flip, ms).unwrap().review
    }

    fn today(&self) -> Today {
        self.lib.today(&day_of(self.clock.now_ms())).unwrap()
    }

    /// The catching-up estimate, read on its own after today's view.
    fn catching_up(&self) -> Option<u32> {
        self.lib.catching_up(&day_of(self.clock.now_ms())).unwrap()
    }

    /// What the offer prices each of `prompts` at now (decision 102): the
    /// seen time, and an Again answer's for the share expected forgotten.
    fn prices(&self, prompts: &[PromptRef]) -> Vec<u64> {
        let scheduler = Scheduler::new(DEFAULT_RETENTION).unwrap();
        let price = |p: &PromptRef| {
            let card = self.lib.card(p.card).unwrap().unwrap();
            let (_, s) = card.prompts.iter().find(|(key, _)| *key == p.key).unwrap();
            let recall = scheduler.recall(s.memory.unwrap(), s.last_review_ms.unwrap(), self.clock.now_ms());
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "ms of an answer")]
            let ms = (SEEN_MS + (1.0 - f64::from(recall)) * (AGAIN_MS - SEEN_MS)).round() as u64;
            ms
        };
        prompts.iter().map(price).collect()
    }

    /// The time the offer prices `prompts` at, together.
    fn cost(&self, prompts: &[PromptRef]) -> u64 {
        self.prices(prompts).iter().sum()
    }

    /// How many of due `prompts`, in order, fit in `room_ms` as the offer
    /// prices them, stopping at the first that doesn't.
    fn fit(&self, prompts: &[PromptRef], room_ms: u64) -> usize {
        let mut used = 0;
        let mut fits = |&ms: &u64| {
            used += ms;
            used <= room_ms
        };
        // Past the room's worth at the cheapest price, none can fit.
        let most = usize::try_from(room_ms / 10_000 + 1).unwrap().min(prompts.len());
        self.prices(&prompts[..most]).iter().take_while(|ms| fits(ms)).count()
    }
}

#[test]
fn no_daily_time_keeps_phase_6s_rule() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 30, 30);
    let fresh = d.new_cards(deck, 25, 30);
    for &p in &fresh[..3] {
        d.answer(p, 25_000);
    }
    let today = d.today();
    assert_eq!(today.budget_ms, None);
    assert_eq!((today.minutes_left, today.due_left_out, today.nice_waiting), (None, false, 0));
    assert_eq!(d.catching_up(), None);
    // Everything due, most overdue first; then 17 new, as 3 of 20 were begun today.
    let expected: Vec<PromptRef> = due.iter().chain(&fresh[3..20]).copied().collect();
    assert_eq!(today.offered, expected);
    assert_eq!(today.by_deck, [(deck, 47)]);
    let query = StudyQuery {
        scope: Scope::All,
        mode: StudyMode::Flip,
        day: day_of(NOW),
        cards: None,
        ask: Ask::Today,
    };
    let page = d.lib.study(&query, None, 100).unwrap();
    let studied: Vec<PromptRef> = page.prompts.iter().map(|p| p.view.prompt).collect();
    assert_eq!(studied, expected, "a session asks the same");
}

/// Decision 57's orders choose from every due prompt, not only the most
/// overdue ones a day's time would hold.
#[test]
fn an_order_by_recall_chooses_from_every_due_prompt() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let overdue = d.due_cards(deck, 100, 30);
    let [late] = d.new_cards(deck, 1, 30)[..] else { unreachable!() };
    d.clock.set(NOW - 15 * DAY_MS);
    d.lib.review(late, Grade::Good, StudyMode::Flip, 25_000).unwrap();
    d.clock.set(NOW);
    let day = day_of(NOW);
    d.minutes(60);
    assert!(d.lib.today_with(&day, Order::MostOverdue).unwrap().offered.contains(&late), "due today");
    d.minutes(5);
    let n = d.fit(&overdue, 300_000);
    let most_overdue = d.lib.today_with(&day, Order::MostOverdue).unwrap().offered;
    assert_eq!(most_overdue, overdue[..n]);
    let least = d.lib.today_with(&day, Order::LeastAtRisk).unwrap().offered;
    assert_eq!(least.first(), Some(&late), "the least at risk is the latest due");
    let most = d.lib.today_with(&day, Order::MostAtRisk).unwrap().offered;
    assert_eq!(most.len(), n);
    assert!(!most.contains(&late));
}

#[test]
fn new_cards_a_day_is_a_setting() {
    let mut d = Day::new();
    let deck = d.deck("New");
    let fresh = d.new_cards(deck, 30, 30);
    d.lib.set_setting(Setting::NewPerDay, "5").unwrap();
    assert_eq!(d.today().offered, fresh[..5]);
}

#[test]
fn the_offer_fits_the_time_left() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 100, 30);
    d.minutes(10);
    let today = d.today();
    assert_eq!(today.budget_ms, Some(600_000));
    assert_eq!(today.minutes_left, Some(10));
    // 10 s each, the time until 50 answers to seen prompts say otherwise,
    // and an Again answer's for the fifth or so expected forgotten: 54.
    let n = d.fit(&due, 600_000);
    assert_eq!(n, 54);
    assert_eq!(today.offered, due[..n]);
    for &p in &due[..6] {
        d.answer(p, 10_000);
    }
    let today = d.today();
    assert_eq!(today.used_ms, 60_000);
    assert_eq!(today.minutes_left, Some(9));
    assert_eq!(today.offered, due[6..n], "the rest of the same offer");
}

#[test]
fn current_gets_half_and_gives_back_what_it_leaves() {
    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    let old = d.due_cards(older, 100, 30);
    let new = d.due_cards(current, 100, 10);
    d.minutes(10);
    let n = d.fit(&new, 300_000);
    let o = d.fit(&old, 600_000 - d.cost(&new[..n]));
    let expected: Vec<PromptRef> = new[..n].iter().chain(&old[..o]).copied().collect();
    assert_eq!(d.today().offered, expected, "half each, current first");

    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    let old = d.due_cards(older, 100, 30);
    let new = d.due_cards(current, 5, 10);
    d.minutes(10);
    let o = d.fit(&old, 600_000 - d.cost(&new));
    let expected: Vec<PromptRef> = new.iter().chain(&old[..o]).copied().collect();
    assert_eq!(d.today().offered, expected, "what current leaves goes to older");
}

#[test]
fn an_assessment_within_5_days_gets_three_quarters() {
    for (days, current) in [(3, 18), (10, 12)] {
        let mut d = Day::new();
        let older = d.deck("Older");
        let course = d.deck("Course");
        let old = d.due_cards(older, 100, 30);
        // Added long ago: current only by its deck's coming assessment.
        let topic = d.new_cards(course, 100, 30);
        d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(days)])]).unwrap();
        d.minutes(10);
        let older_count = d.fit(&old, 600_000 - current as u64 * 25_000);
        let expected: Vec<PromptRef> = topic[..current].iter().chain(&old[..older_count]).copied().collect();
        assert_eq!(d.today().offered, expected, "an assessment in {days} days");
    }
}

#[test]
fn must_learn_comes_first_and_nice_is_counted() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let nice = d.due_cards(deck, 50, 31);
    let must = d.due_cards(deck, 50, 30);
    d.mark_nice(&nice);
    d.minutes(10);
    let today = d.today();
    let n = d.fit(&nice, 600_000 - d.cost(&must));
    let expected: Vec<PromptRef> = must.iter().chain(&nice[..n]).copied().collect();
    assert_eq!(today.offered, expected, "must-learn first, though less overdue");
    assert_eq!(today.nice_waiting, u32::try_from(50 - n).unwrap());
}

/// Home says how many nice-to-learn cards wait, so a reversed card counts
/// once, whether both its sides wait or only one.
#[test]
fn nice_waiting_counts_cards_not_prompts() {
    // A month overdue, each due prompt is 10 s and an Again answer's time
    // for the fifth or so expected forgotten: 54 fit in 600 s.
    for (must, offered_nice, waiting) in [(53, 1, 2), (52, 2, 1)] {
        let mut d = Day::new();
        let deck = d.deck("Older");
        d.due_cards(deck, must, 31);
        d.clock.set(NOW - 30 * DAY_MS);
        let cards = (0..2).map(|i| card(CardKind::Reversed, &format!("Both ways {i}"))).collect();
        let ids = d.lib.add_cards(deck, cards).unwrap();
        let mut sides = Vec::new();
        for &card in &ids {
            for key in [PromptKey::Front, PromptKey::Back] {
                d.clock.advance(1_000);
                d.lib.review(PromptRef { card, key }, Grade::Good, StudyMode::Flip, 25_000).unwrap();
                sides.push(PromptRef { card, key });
            }
        }
        d.mark_nice(&sides[..1]);
        d.mark_nice(&sides[2..3]);
        d.minutes(10);
        let today = d.today();
        assert_eq!(today.offered[must..], sides[..offered_nice], "the most overdue nice side first");
        assert_eq!(today.nice_waiting, waiting, "nice prompts offered: {offered_nice}");
    }
}

#[test]
fn time_used_on_another_device_counts() {
    let mut a = Day::new();
    let deck = a.deck("Older");
    let due = a.due_cards(deck, 100, 30);
    a.minutes(10);
    let (mut b, b_clock) = device_at(NOW);
    send(&a.lib, &mut b);
    for &p in &due[..3] {
        b_clock.advance(1_000);
        b.review(p, Grade::Good, StudyMode::Flip, 40_000).unwrap();
    }
    send(&b, &mut a.lib);
    let today = a.today();
    assert_eq!(today.used_ms, 120_000);
    assert_eq!(today.offered, due[3..3 + a.fit(&due[3..], 480_000)]);
}

/// The offer's prices worked out by hand (decision 102), not by the
/// pricing rule this file's helpers share with the core: with no answer
/// times to go on, a remembered answer takes 10 s and an Again one
/// 10 × 19.38 / 12.38 = 15.654 s, so a prompt with a chance of recall R
/// costs 10 000 + (1 − R) × 5 654 ms. Each case: cards answered Good once,
/// `days` ago, FSRS's chance of recall for them now, and how many fit in
/// ten minutes (600 000 ms):
/// - 6 days, R 0.8916: 10 613 ms each; 56 × 10 613 = 594 328, a 57th
///   would make 604 941.
/// - 30 days, R 0.8128: 11 059 ms; 54 × 11 059 = 597 186 (55: 608 245).
/// - 200 days, R 0.7047: 11 670 ms; 51 × 11 670 = 595 170 (52: 606 840).
#[test]
fn the_offer_prices_as_worked_out_by_hand() {
    for (days, recall, fits) in [(6, 0.8916, 56), (30, 0.8128, 54), (200, 0.7047, 51)] {
        let mut d = Day::new();
        let deck = d.deck("Older");
        let due = d.due_cards(deck, 100, days);
        d.minutes(10);
        let scheduler = Scheduler::new(DEFAULT_RETENTION).unwrap();
        let card = d.lib.card(due[0].card).unwrap().unwrap();
        let s = card.prompts[0].1;
        let r = scheduler.recall(s.memory.unwrap(), s.last_review_ms.unwrap(), NOW);
        assert!((f64::from(r) - recall).abs() < 0.0001, "{days} days: recall {r}");
        assert_eq!(d.today().offered.len(), fits, "{days} days");
    }
}

/// A distracted answer, over a minute and five times the usual (decision
/// 108), uses the usual answer's time: a card left open for an hour, with
/// too few seen answers to judge by, uses the 10 s default, not the day.
/// An answer counts as 2 s at least.
#[test]
fn a_card_left_open_counts_as_a_usual_answer() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 100, 30);
    d.minutes(10);
    d.answer(due[0], 3_600_000);
    d.answer(due[1], 300);
    let today = d.today();
    assert_eq!(today.used_ms, 12_000);
    assert_eq!(today.minutes_left, Some(10));
}

/// Slow but real answers use their full time: among 50 one-minute
/// answers, 70 s is not distracted, and a 10 minute one is, using a minute.
#[test]
fn a_slow_answer_uses_its_full_time() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 100, 30);
    for &p in &due[..50] {
        d.answer(p, 60_000);
    }
    d.answer(due[50], 70_000);
    assert_eq!(d.today().used_ms, 3_070_000);
    d.answer(due[51], 600_000);
    assert_eq!(d.today().used_ms, 3_130_000);
}

/// First answers to `prompts`, a second apart from `hours_ago` hours ago,
/// each taking `ms`.
fn first_answers(d: &mut Day, prompts: &[PromptRef], ms: u32, hours_ago: i64) {
    d.clock.set(NOW - hours_ago * HOUR_MS);
    for &p in prompts {
        d.clock.advance(1_000);
        d.lib.review(p, Grade::Good, StudyMode::Flip, ms).unwrap();
    }
    d.clock.set(NOW);
}

/// Each deck's prompts are priced by its own answers, blended with
/// everyone's by n / (n + 5) for a deck with n of its own (decision 110).
/// Ten first answers at 5 s in one deck and ten at 45 s in another make a
/// new prompt's time 25 s overall, but the slow deck's own is
/// (10 x 45 + 5 x 25) / 15 = 38.333 s: 7 of its new prompts fit in five
/// minutes (8 would take 306.7 s), not 12.
#[test]
fn each_deck_prices_its_prompts_by_its_own_answers() {
    let mut d = Day::new();
    let quick = d.deck("Quick");
    let slow = d.deck("Slow");
    let quick_cards = d.new_cards(quick, 10, 3);
    let slow_cards = d.new_cards(slow, 40, 3);
    first_answers(&mut d, &quick_cards, 5_000, 26);
    first_answers(&mut d, &slow_cards[..10], 45_000, 25);
    d.minutes(5);
    let offered = d.today().offered;
    assert_eq!(offered.len(), 7);
    assert!(offered.iter().all(|p| slow_cards[10..].contains(p)));
}

/// A distracted answer is judged by its deck's usual answer: 30 first
/// answers at 5 s and 10 at 45 s make everyone's usual 5 s, but the slow
/// deck's (11 x 45 + 5 x 5) / 16 = 32.5 s once a 150 s answer joins its 10,
/// so that slow but real answer uses its full time, not 5 s.
#[test]
fn a_slow_decks_long_answer_is_judged_by_its_own_usual() {
    let mut d = Day::new();
    let quick = d.deck("Quick");
    let slow = d.deck("Slow");
    let quick_cards = d.new_cards(quick, 30, 3);
    let slow_cards = d.new_cards(slow, 20, 3);
    first_answers(&mut d, &quick_cards, 5_000, 26);
    first_answers(&mut d, &slow_cards[..10], 45_000, 25);
    d.minutes(10);
    d.answer(slow_cards[10], 150_000);
    assert_eq!(d.today().used_ms, 150_000);
}

#[test]
fn a_retracted_answer_gives_its_time_back() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 100, 30);
    d.minutes(10);
    let answer = d.answer(due[0], 60_000);
    assert_eq!(d.today().used_ms, 60_000);
    d.lib.retract(answer).unwrap();
    let today = d.today();
    assert_eq!(today.used_ms, 0);
    assert_eq!(today.offered, due[..d.fit(&due, 600_000)]);
}

#[test]
fn five_minutes_with_slow_cards_still_offers_one() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 10, 30);
    d.minutes(5);
    // Five answers at 59 s each: no one answer counts past 60 s.
    for &p in &due[..5] {
        d.answer(p, 59_000);
    }
    assert_eq!(d.today().offered, due[5..6], "5 s left, a prompt takes 10 s: one all the same");
    d.answer(due[5], 5_000);
    assert_eq!(d.today().offered, Vec::<PromptRef>::new(), "no time left");
}

#[test]
fn two_devices_offer_the_same_prompts() {
    let mut a = Day::new();
    let older = a.deck("Older");
    let current = a.deck("Current");
    a.due_cards(older, 40, 30);
    let nice = a.due_cards(current, 40, 10);
    a.mark_nice(&nice[..20]);
    a.new_cards(current, 40, 2);
    a.minutes(15);
    let (mut b, _clock) = device_at(NOW);
    send(&a.lib, &mut b);
    let day = day_of(NOW);
    assert_eq!(b.today(&day).unwrap(), a.today());
}

#[test]
fn twenty_thousand_due_after_a_year_away() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 20_000, 365);
    d.minutes(15);
    let today = d.today();
    assert_eq!(today.offered, due[..d.fit(&due, 900_000)]);
    // 200,000 s of due work at 900 s a day would be 223 days, but after a
    // year a third of the answers are forgotten and come back to be learned
    // again, and the rest come back for review within the year: more than
    // a year, the most the estimate counts.
    assert!(today.due_left_out);
    assert_eq!(d.catching_up(), Some(366));
}

#[test]
fn old_new_cards_follow_older_due_ones() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let fresh = d.new_cards(deck, 20, 60);
    let due = d.due_cards(deck, 20, 30);
    d.minutes(10);
    // The due cards, then new ones at 25 s each in the time they leave.
    let new = usize::try_from((600_000 - d.cost(&due)) / 25_000).unwrap();
    let expected: Vec<PromptRef> = due.iter().chain(&fresh[..new]).copied().collect();
    assert_eq!(d.today().offered, expected);
}

#[test]
fn a_library_of_only_old_new_cards_is_offered() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let fresh = d.new_cards(deck, 100, 60);
    d.minutes(10);
    let today = d.today();
    assert_eq!(today.offered, fresh[..24]);
    assert!(!today.due_left_out, "nothing due is left out");
    assert_eq!(d.catching_up(), None);
}

#[test]
fn two_near_assessments_take_the_nearest_first() {
    let mut d = Day::new();
    let later = d.deck("Later");
    let sooner = d.deck("Sooner");
    let late = d.new_cards(later, 30, 30);
    let soon = d.new_cards(sooner, 30, 30);
    d.lib.set_deck(later, vec![DeckField::Assessments(vec![date_in(4)])]).unwrap();
    d.lib.set_deck(sooner, vec![DeckField::Assessments(vec![date_in(2)])]).unwrap();
    d.minutes(20);
    // 900 s for current: the sooner deck's 30 (750 s), then 6 of the later's.
    let expected: Vec<PromptRef> = soon.iter().chain(&late[..6]).copied().collect();
    assert_eq!(d.today().offered[..36], expected);
}

/// Past the 63 places near decks have in the day's order, a near deck with
/// must-learn cards to learn still gets three quarters, after the rest.
#[test]
fn a_64th_near_deck_still_gets_three_quarters() {
    let mut d = Day::new();
    let older = d.deck("Older");
    let due = d.due_cards(older, 300, 60);
    for n in 0..63 {
        let learned = d.deck(&format!("Learned {n}"));
        d.lib.set_deck(learned, vec![DeckField::Assessments(vec![date_in(2)])]).unwrap();
    }
    let last = d.deck("Last");
    let fresh = d.new_cards(last, 40, 30);
    d.lib.set_deck(last, vec![DeckField::Assessments(vec![date_in(3)])]).unwrap();
    d.lib.set_setting(Setting::FinalDays, "14").unwrap();
    d.minutes(10);
    // 450 s for current: 18 new (25 s each); 150 s for older's due.
    let expected: Vec<PromptRef> = fresh[..18].iter().chain(&due[..d.fit(&due, 150_000)]).copied().collect();
    assert_eq!(d.today().offered, expected);
}

#[test]
fn the_three_quarters_end_when_must_learn_is_all_seen() {
    let mut d = Day::new();
    let older = d.deck("Older");
    let course = d.deck("Course");
    let old = d.due_cards(older, 100, 30);
    let topic = d.new_cards(course, 10, 30);
    d.mark_nice(&topic[5..]);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(3)])]).unwrap();
    d.minutes(10);
    assert_eq!(d.today().offered[..10], topic[..], "must-learn unseen: three quarters, nice after");
    for &p in &topic[..5] {
        d.answer(p, 25_000);
    }
    // Half again: 300 s for current, less the 125 s its answers took; the
    // five nice-to-learn (125 s) fit, and older has its 300 s and the 50 s
    // current leaves.
    let expected: Vec<PromptRef> = topic[5..].iter().chain(&old[..d.fit(&old, 350_000)]).copied().collect();
    assert_eq!(d.today().offered, expected);
}

#[test]
fn an_answer_a_day_ahead_is_not_counted_today() {
    let mut a = Day::new();
    let deck = a.deck("Older");
    let due = a.due_cards(deck, 100, 30);
    a.minutes(10);
    let (mut b, b_clock) = device_at(NOW + DAY_MS);
    send(&a.lib, &mut b);
    b_clock.advance(1_000);
    b.review(due[0], Grade::Good, StudyMode::Flip, 100_000).unwrap();
    send(&b, &mut a.lib);
    assert_eq!(a.today().used_ms, 0, "answered on a clock a day fast: tomorrow's");
    // 100 s is over a minute and five times the 10 s usual: distracted.
    assert_eq!(a.lib.today(&day_of(NOW + DAY_MS)).unwrap().used_ms, 10_000, "counted as the usual 10 s");
}

#[test]
fn catching_up_counts_easy_days_and_holidays_ahead() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    d.due_cards(deck, 300, 30);
    d.minutes(10);
    // 3,000 s of due work, 600 s a day, would be today and 4 more. But the
    // fifth or so of each day's answers are forgotten (a month overdue),
    // taking an Again answer's time (with too few to go by, half as long
    // again as the rest) and back the next day: today and 7 more, the
    // last day's offer holding all that waits.
    assert_eq!(d.catching_up(), Some(8));
    // Tomorrow and the day after easy (300 s each): two days more, the
    // day's work they lose and its forgotten coming back.
    let weekday =
        |days: i64| LocalDate::from_days_since_1970(NOW.div_euclid(DAY_MS) + days).unwrap().weekday();
    d.lib.set_setting(Setting::EasyDays, &format!("[{},{}]", weekday(1), weekday(2))).unwrap();
    assert_eq!(d.catching_up(), Some(10));
    // Days 3 to 5 a holiday, none of them counting, and days 8 and 9 the
    // easy weekdays again: three days more.
    let holiday = format!(r#"[{{"from":"{}","to":"{}"}}]"#, date_in(3), date_in(5));
    d.lib.set_setting(Setting::Holidays, &holiday).unwrap();
    assert_eq!(d.catching_up(), Some(13));
}

/// The estimate shares each day as the offer does: what one side doesn't
/// need goes to the other.
/// Cards not due today that fall due while older ones wait take current's
/// share on the days they fall due (decision 102), so they hold the
/// catching up back.
#[test]
fn catching_up_counts_cards_falling_due_on_the_way() {
    let estimate = |falling: usize| {
        let mut d = Day::new();
        let older = d.deck("Older");
        let current = d.deck("Current");
        d.due_cards(older, 300, 30);
        // Learned two days ago, so due in about three days.
        d.due_cards(current, falling, 2);
        d.minutes(10);
        d.catching_up().expect("work waits")
    };
    let (alone, with) = (estimate(0), estimate(120));
    // 120 at 10 s are two days of current's half.
    assert!(with >= alone + 2, "{alone} days alone, {with} with cards falling due");
}

/// The part of each answer the estimate expects to be forgotten costs
/// what the person's own Again answers take (decision 102): an Again answer
/// usually takes longer, reading the answer. A remembered answer costs the
/// Good answers' time, 10 s either way.
#[test]
fn catching_up_prices_forgotten_answers_at_their_own_time() {
    let estimate = |again_ms: u32| {
        let mut d = Day::new();
        // A log of 60 Good answers at 10 s and 25 Again answers.
        let log = d.deck("Log");
        let past = d.due_cards(log, 85, 200);
        d.clock.set(NOW - 100 * DAY_MS);
        for (i, &p) in past.iter().enumerate() {
            d.clock.advance(1_000);
            let (grade, ms) = if i < 60 { (Grade::Good, 10_000) } else { (Grade::Again, again_ms) };
            d.lib.review(p, grade, StudyMode::Flip, ms).unwrap();
        }
        let older = d.deck("Older");
        d.due_cards(older, 300, 30);
        d.minutes(10);
        let seen = d.lib.answer_times().unwrap().seen_ms;
        (seen, d.catching_up().expect("work waits"))
    };
    let ((quick_seen, quick), (slow_seen, slow)) = (estimate(10_000), estimate(40_000));
    // The mean of all seen answers holds the Again ones: (60 x 10 s +
    // 25 x 40 s) / 85.
    assert_eq!((quick_seen, slow_seen), (10_000, 18_823));
    assert!(slow > quick, "{quick} days with Again answers at 10 s, {slow} at 40 s");
}

/// New cards are current for the days a setting gives (14 by default),
/// then older: the estimate ages them as the offer will on each day ahead,
/// so new cards about to age out stop taking current's share before older
/// due work.
#[test]
fn catching_up_ages_new_cards_out_of_current() {
    let estimate = |added_days_ago: i64| {
        let mut d = Day::new();
        let older = d.deck("Older");
        let current = d.deck("Current");
        d.due_cards(older, 300, 30);
        d.new_cards(current, 200, added_days_ago);
        d.minutes(10);
        d.catching_up().expect("work waits")
    };
    let (ageing, fresh) = (estimate(13), estimate(1));
    // Added 13 days ago, they are older from tomorrow, after older's due
    // cards; added yesterday, they take current's half for 13 days more.
    assert!(ageing + 3 <= fresh, "{ageing} days with cards ageing tomorrow, {fresh} with fresh ones");
}

#[test]
fn catching_up_shares_each_day_as_the_offer_does() {
    // Only current cards (a new learner): 1,200 s due, 600 s a day, all of
    // it theirs as nothing older waits. Today and one more, and one more for
    // those of today's that are forgotten and back tomorrow.
    let mut d = Day::new();
    let deck = d.deck("Current");
    d.due_cards(deck, 120, 10);
    d.minutes(10);
    assert_eq!(d.catching_up(), Some(3));

    // Current's share at 100% with one current card due: the older cards
    // get the day it leaves. 59 older due, each 10 s and an Again answer's
    // time for the fifth or so expected forgotten: 26 today beside the
    // current one, 27 tomorrow, and the rest with today's forgotten the day
    // after.
    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    d.due_cards(older, 59, 30);
    d.due_cards(current, 1, 10);
    d.minutes(5);
    d.lib.set_setting(Setting::CurrentShare, "100").unwrap();
    assert_eq!(d.catching_up(), Some(3));

    // Current new cards waiting keep current's share: older gets half.
    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    d.due_cards(older, 120, 30);
    d.new_cards(current, 200, 5);
    d.minutes(10);
    // 1,200 s of older due work at 10 s, 300 s a day, would be 4 days; the
    // fifth or so expected forgotten take an Again answer's time and come
    // back, making it 6.
    assert_eq!(d.catching_up(), Some(6));

    // Current's share at 100% with 31 current cards due and 300 s a day:
    // 27 today at 10 s and more for the tenth or so expected forgotten, and
    // the other 4 tomorrow with the three or so of today's forgotten.
    let mut d = Day::new();
    let current = d.deck("Current");
    d.due_cards(current, 31, 10);
    d.minutes(5);
    d.lib.set_setting(Setting::CurrentShare, "100").unwrap();
    assert_eq!(d.today().offered.len(), 27);
    assert_eq!(d.catching_up(), Some(2));

    // Current's share at 100% with one current new card: the older due
    // today beside it (25 s, and 51 of 101 older in the 575 s left), and
    // the other 50 with the 10 or so of today's that are forgotten are more
    // than tomorrow holds: today and two more.
    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    let due = d.due_cards(older, 101, 30);
    let fresh = d.new_cards(current, 1, 5);
    d.minutes(10);
    d.lib.set_setting(Setting::CurrentShare, "100").unwrap();
    let expected: Vec<PromptRef> = fresh.iter().chain(&due[..d.fit(&due, 575_000)]).copied().collect();
    assert_eq!(d.today().offered, expected);
    assert_eq!(d.catching_up(), Some(3));
}

#[test]
fn a_session_asks_todays_offer_page_by_page() {
    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    d.due_cards(older, 100, 30);
    d.due_cards(current, 100, 10);
    d.minutes(10);
    let offer = d.today().offered;
    let query =
        |scope| StudyQuery { scope, mode: StudyMode::Flip, day: day_of(NOW), cards: None, ask: Ask::Today };
    // Read a page ahead while the one before is still being answered.
    let mut asked = Vec::new();
    let mut held: Vec<PromptRef> = Vec::new();
    let mut page = d.lib.study(&query(Scope::All), None, 20).unwrap();
    assert_eq!(page.total, Some(u32::try_from(offer.len()).unwrap()));
    loop {
        let prompts: Vec<PromptRef> = page.prompts.iter().map(|p| p.view.prompt).collect();
        let next = page.next.clone();
        held.extend(&prompts);
        // Each answer takes what the offer priced it at, so the day's time
        // left holds the rest of the offer.
        for p in held.drain(..prompts.len() / 2).collect::<Vec<_>>() {
            let ms = d.prices(&[p])[0];
            d.answer(p, u32::try_from(ms).unwrap());
        }
        asked.extend(prompts);
        let Some(after) = next else { break };
        // The session holds every prompt it was given.
        page = d.lib.study_holding(&query(Scope::All), Some(&after), 20, &asked).unwrap();
    }
    assert_eq!(asked, offer, "each once, in the day's order");

    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    d.due_cards(older, 100, 30);
    let new = d.due_cards(current, 100, 10);
    d.minutes(10);
    let page = d.lib.study(&query(Scope::Deck(current)), None, 50).unwrap();
    let prompts: Vec<PromptRef> = page.prompts.iter().map(|p| p.view.prompt).collect();
    let n = d.fit(&new, 300_000);
    assert_eq!(prompts, new[..n], "a deck's part of today");
    assert_eq!(page.total, Some(u32::try_from(n).unwrap()));
}

/// The local day `days` from now.
fn local(days: i64) -> i32 {
    i32::try_from(NOW.div_euclid(DAY_MS) + days).unwrap()
}

/// Holidays from and to these days from now.
fn holidays(d: &mut Day, spans: &[(i64, i64)]) {
    let list: Vec<String> = spans
        .iter()
        .map(|&(from, to)| format!(r#"{{"from":"{}","to":"{}"}}"#, date_in(from), date_in(to)))
        .collect();
    d.lib.set_setting(Setting::Holidays, &format!("[{}]", list.join(","))).unwrap();
}

fn flip_session(d: &Day, day: day::Day) -> Vec<PromptRef> {
    let query = StudyQuery { scope: Scope::All, mode: StudyMode::Flip, day, cards: None, ask: Ask::Today };
    d.lib.study(&query, None, 100).unwrap().prompts.iter().map(|p| p.view.prompt).collect()
}

#[test]
fn an_easy_day_gets_half() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 100, 30);
    d.minutes(15);
    let weekday = LocalDate::from_days_since_1970(NOW.div_euclid(DAY_MS)).unwrap().weekday();
    d.lib.set_setting(Setting::EasyDays, &format!("[{weekday}]")).unwrap();
    let today = d.today();
    // Half of 15 minutes, rounded down to whole minutes: 420 s.
    assert_eq!(today.budget_ms, Some(420_000));
    assert_eq!(today.minutes_left, Some(7));
    assert_eq!(today.offered, due[..d.fit(&due, 420_000)]);
    // Easy days need a daily time to halve.
    d.lib.set_setting(Setting::DailyMinutes, "null").unwrap();
    assert_eq!(d.today().offered, due);
}

#[test]
fn a_holiday_offers_nothing() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    d.due_cards(deck, 50, 30);
    let fresh = d.new_cards(deck, 10, 1);
    d.mark_nice(&fresh[..5]);
    holidays(&mut d, &[(0, 6)]);
    for minutes in [None, Some(20)] {
        if let Some(m) = minutes {
            d.minutes(m);
        }
        let today = d.today();
        assert_eq!(today.offered, [], "{minutes:?}");
        assert_eq!(today.holiday_until, Some(local(6)));
        assert_eq!((today.due_left_out, today.nice_waiting), (false, 0), "nothing counts as waiting");
        assert_eq!(d.catching_up(), None);
        assert_eq!(today.early, []);
        assert_eq!(flip_session(&d, day_of(NOW)), [], "a session asks nothing either");
    }
    assert_eq!(d.today().budget_ms, Some(0));
    assert_eq!(d.today().minutes_left, Some(0));
}

#[test]
fn a_holiday_that_started_yesterday() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 20, 30);
    d.minutes(20);
    holidays(&mut d, &[(-1, 1)]);
    assert_eq!(d.today().offered, []);
    assert_eq!(d.today().holiday_until, Some(local(1)));
    d.clock.set(NOW + 2 * DAY_MS);
    let back = d.lib.today(&day_of(NOW + 2 * DAY_MS)).unwrap();
    assert_eq!((back.offered, back.holiday_until), (due, None));
}

#[test]
fn a_holiday_a_year_long() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    d.due_cards(deck, 20, 30);
    d.minutes(20);
    holidays(&mut d, &[(-3, 362)]);
    let today = d.today();
    assert_eq!((today.offered.len(), today.holiday_until, d.catching_up()), (0, Some(local(362)), None));
    d.clock.set(NOW + 363 * DAY_MS);
    let back = d.lib.today(&day_of(NOW + 363 * DAY_MS)).unwrap();
    assert_eq!((back.offered.len(), back.holiday_until), (20, None));
}

#[test]
fn overlapping_holidays_merge() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    d.due_cards(deck, 20, 30);
    d.minutes(20);
    // 0 to 3 and 2 to 8 overlap; 9 to 10 follows on; 20 to 25 is apart.
    holidays(&mut d, &[(0, 3), (2, 8), (9, 10), (20, 25)]);
    assert_eq!(d.today().holiday_until, Some(local(10)));
    let later = |days: i64| d.lib.today(&day_of(NOW + days * DAY_MS)).unwrap().holiday_until;
    assert_eq!(later(5), Some(local(10)));
    assert_eq!(later(11), None);
    assert_eq!(later(22), Some(local(25)));
}

#[test]
fn a_holiday_removed_while_away_brings_catching_up() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 300, 30);
    d.minutes(10);
    holidays(&mut d, &[(-10, 2)]);
    assert_eq!((d.today().offered.len(), d.catching_up()), (0, None));
    holidays(&mut d, &[]);
    let today = d.today();
    // The work waited: 3,000 s of it, 600 s a day, and the forgotten taking
    // longer and back the next day.
    assert_eq!(today.offered, due[..d.fit(&due, 600_000)]);
    assert_eq!((today.holiday_until, d.catching_up()), (None, Some(8)));
}

#[test]
fn study_early_offers_what_falls_due_while_away() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let overdue = d.due_cards(deck, 10, 30);
    // Answered yesterday: due in a day or two, during the holiday.
    let soon = d.due_cards(deck, 10, 1);
    d.minutes(20);
    holidays(&mut d, &[(1, 14)]);
    let today = d.today();
    assert_eq!((today.offered, today.holiday_until), (overdue.clone(), None));
    assert_eq!(today.early, soon, "the holiday's prompts, soonest first");
    // The same with no daily time.
    d.lib.set_setting(Setting::DailyMinutes, "null").unwrap();
    assert_eq!(d.today().early, soon);
    // Three days before, not yet: early is 2 days by default, then a setting.
    assert_eq!(d.lib.today(&day_of(NOW - 2 * DAY_MS)).unwrap().early, []);
    d.lib.set_setting(Setting::EarlyDays, "3").unwrap();
    assert_eq!(d.lib.today(&day_of(NOW - 2 * DAY_MS)).unwrap().early, soon);
    d.lib.set_setting(Setting::EarlyDays, "0").unwrap();
    assert_eq!(d.today().early, []);
    d.lib.set_setting(Setting::EarlyDays, "2").unwrap();
    // One studied early leaves the list.
    d.answer(soon[0], 10_000);
    assert_eq!(d.today().early, soon[1..]);
}

#[test]
fn all_due_asks_phase_6s_rule_with_a_daily_time() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 100, 30);
    let fresh = d.new_cards(deck, 30, 30);
    d.minutes(5);
    assert_eq!(flip_session(&d, day_of(NOW)), due[..d.fit(&due, 300_000)], "today's share: 300 s");
    let query = StudyQuery {
        scope: Scope::Deck(deck),
        mode: StudyMode::Flip,
        day: day_of(NOW),
        cards: None,
        ask: Ask::AllDue,
    };
    let page = d.lib.study(&query, None, 200).unwrap();
    let asked: Vec<PromptRef> = page.prompts.iter().map(|p| p.view.prompt).collect();
    let expected: Vec<PromptRef> = due.iter().chain(&fresh[..20]).copied().collect();
    assert_eq!(asked, expected, "everything due, then the day's new cards");
}

#[test]
fn studying_early_asks_the_early_list_page_by_page() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    d.due_cards(deck, 10, 30);
    let soon = d.due_cards(deck, 10, 1);
    d.minutes(20);
    holidays(&mut d, &[(1, 14)]);
    let query = StudyQuery {
        scope: Scope::All,
        mode: StudyMode::Flip,
        day: day_of(NOW),
        cards: None,
        ask: Ask::Early,
    };
    let first = d.lib.study(&query, None, 4).unwrap();
    assert_eq!(first.total, Some(10));
    let mut asked: Vec<PromptRef> = first.prompts.iter().map(|p| p.view.prompt).collect();
    // One studied early meanwhile doesn't move the rest along.
    d.answer(asked[0], 10_000);
    let mut next = first.next;
    while let Some(after) = next {
        let page = d.lib.study_holding(&query, Some(&after), 4, &asked).unwrap();
        asked.extend(page.prompts.iter().map(|p| p.view.prompt));
        next = page.next;
    }
    assert_eq!(asked, soon, "soonest first, each once");
    let other = StudyQuery { scope: Scope::Deck(d.deck("Other")), ..query };
    assert_eq!(d.lib.study(&other, None, 4).unwrap().prompts, []);
}

/// A prompt answered elsewhere after an early session began isn't asked by
/// its later pages, even when its new due time still falls while away.
#[test]
fn studying_early_leaves_out_what_was_answered_since() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let soon = d.due_cards(deck, 10, 1);
    d.minutes(20);
    holidays(&mut d, &[(1, 14)]);
    let query = StudyQuery { ask: Ask::Early, ..flip_query(day_of(NOW)) };
    let first = d.lib.study(&query, None, 4).unwrap();
    let mut asked: Vec<PromptRef> = first.prompts.iter().map(|p| p.view.prompt).collect();
    assert_eq!(asked, soon[..4]);
    d.clock.advance(1_000);
    d.lib.review(soon[6], Grade::Hard, StudyMode::Typed, 10_000).unwrap();
    assert!(d.today().early.contains(&soon[6]), "still due while away");
    let mut next = first.next;
    while let Some(after) = next {
        let page = d.lib.study_holding(&query, Some(&after), 4, &asked).unwrap();
        asked.extend(page.prompts.iter().map(|p| p.view.prompt));
        next = page.next;
    }
    let expected: Vec<PromptRef> = soon.iter().filter(|p| **p != soon[6]).copied().collect();
    assert_eq!(asked, expected, "each once, and not the one answered since");
}

fn flip_query(day: day::Day) -> StudyQuery {
    StudyQuery { scope: Scope::All, mode: StudyMode::Flip, day, cards: None, ask: Ask::Today }
}

/// The prompts a session's second page asks, of `day`, once `between` has
/// run after its first page (asked of today, 20 prompts).
fn second_page(
    d: &mut Day,
    day: day::Day,
    between: impl FnOnce(&mut Day),
) -> kata_core::Result<Vec<PromptRef>> {
    let first = d.lib.study(&flip_query(day_of(NOW)), None, 20).unwrap();
    let held: Vec<PromptRef> = first.prompts.iter().map(|p| p.view.prompt).collect();
    let next = first.next.expect("more to ask");
    between(d);
    let page = d.lib.study_holding(&flip_query(day), Some(&next), 20, &held)?;
    Ok(page.prompts.iter().map(|p| p.view.prompt).collect())
}

/// A session keeps its own kind of page when a holiday begins at midnight.
#[test]
fn a_page_after_a_holiday_begins_keeps_its_session() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 30, 30);
    holidays(&mut d, &[(1, 3)]);
    assert_eq!(second_page(&mut d, day_of(NOW + DAY_MS), |_| ()).unwrap(), due[20..]);
}

/// A session keeps its own kind of page when the daily time changes
/// meanwhile, on another device or this one, either way.
#[test]
fn a_page_after_the_daily_time_changes_keeps_its_session() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 30, 30);
    d.minutes(60);
    let rest =
        second_page(&mut d, day_of(NOW), |d| d.lib.set_setting(Setting::DailyMinutes, "null").unwrap());
    // Begun on today's offer, it may end early (Home then offers the rest),
    // but never fails and never asks a card twice.
    assert!(rest.unwrap().iter().all(|p| due[20..].contains(p)), "begun on today's offer");

    let mut d = Day::new();
    let deck = d.deck("Older");
    let due = d.due_cards(deck, 30, 30);
    let rest = second_page(&mut d, day_of(NOW), |d| d.minutes(60));
    assert_eq!(rest.unwrap(), due[20..], "begun with no daily time");
}

/// Studies each day's whole offer from now, a day at a time, until nothing
/// waits: the days Home promised today, and the day it was normal again.
/// Each answer takes the time the promise counted for its kind, new or seen,
/// so the answers never make later days faster than promised; each is Easy,
/// so nothing answered comes back due before the work is done (the promise
/// counts only what waits today).
fn promise_and_normal(d: &mut Day) -> (u32, i64) {
    let promised = d.catching_up().expect("work waits");
    let times = d.lib.answer_times().unwrap();
    for n in 0..120 {
        d.clock.set(NOW + n * DAY_MS);
        let today = d.today();
        if !today.due_left_out {
            return (promised, n + 1);
        }
        for p in today.offered {
            let card = d.lib.card(p.card).unwrap().unwrap();
            let new = card.prompts.iter().any(|(key, s)| *key == p.key && s.due_ms.is_none());
            d.clock.advance(1_000);
            d.lib
                .review(p, Grade::Easy, StudyMode::Flip, if new { times.new_ms } else { times.seen_ms })
                .unwrap();
        }
    }
    panic!("never normal again");
}

/// The estimate takes what waits today in the offer's order, so new cards
/// that come before due work hold it back there too. It counts only what
/// waits today (nothing newly due is added), so these cases have nothing
/// coming back due before they are done.
#[test]
fn catching_up_counts_what_waits_in_the_days_order() {
    // Older new cards take what current leaves, so current's due work gets
    // only its share.
    let mut d = Day::new();
    let older = d.deck("Older");
    let current = d.deck("Current");
    d.new_cards(older, 400, 60);
    d.due_cards(current, 300, 10);
    d.minutes(10);
    let (promised, normal) = promise_and_normal(&mut d);
    assert!(normal <= i64::from(promised), "older new: promised {promised}, normal on day {normal}");

    // A near deck's new cards come before other current due work.
    let mut d = Day::new();
    let course = d.deck("Course");
    let current = d.deck("Current");
    d.new_cards(course, 400, 60);
    d.due_cards(current, 120, 10);
    d.clock.set(NOW);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(4)])]).unwrap();
    d.minutes(10);
    let (promised, normal) = promise_and_normal(&mut d);
    assert!(normal <= i64::from(promised), "near deck: promised {promised}, normal on day {normal}");

    // Must-learn new cards come before nice-to-learn due ones.
    let mut d = Day::new();
    let older = d.deck("Older");
    d.new_cards(older, 300, 60);
    let nice = d.due_cards(older, 120, 30);
    d.mark_nice(&nice);
    d.minutes(10);
    let (promised, normal) = promise_and_normal(&mut d);
    assert!(normal <= i64::from(promised), "nice due: promised {promised}, normal on day {normal}");
}

/// A near deck with no must-learn cards left is passed over; the decks after
/// it are estimated as the offer ranks them, as if it were not there.
#[test]
fn a_learned_nearest_deck_leaves_the_estimate_alone() {
    let estimate = |with_learned: bool| {
        let mut d = Day::new();
        let learned = d.deck("Learned");
        let b = d.deck("B");
        let c = d.deck("C");
        d.due_cards(b, 5, 30);
        d.new_cards(b, 400, 60);
        d.due_cards(c, 3, 30);
        d.new_cards(c, 1, 60);
        d.clock.set(NOW);
        d.lib.set_setting(Setting::NearDays, "60").unwrap();
        if with_learned {
            d.lib.set_deck(learned, vec![DeckField::Assessments(vec![date_in(10)])]).unwrap();
        }
        d.lib.set_deck(b, vec![DeckField::Assessments(vec![date_in(40)])]).unwrap();
        d.lib.set_deck(c, vec![DeckField::Assessments(vec![date_in(50)])]).unwrap();
        // Five minutes leave C's due cards waiting behind B's new ones.
        d.minutes(5);
        d.catching_up().expect("work waits")
    };
    assert_eq!(estimate(true), estimate(false));
}

/// The offer takes whole prompts, so a day's last few seconds go unused;
/// the estimate counts them the same way.
#[test]
fn catching_up_counts_whole_prompts() {
    let mut d = Day::new();
    // Fifty answers of 7 s make 7 s the time for a seen prompt.
    let warm = d.deck("Warm");
    let w = d.due_cards(warm, 60, 200);
    d.clock.set(NOW - 150 * DAY_MS);
    for &p in &w {
        d.answer(p, 7_000);
    }
    d.lib.delete(EntityRef::Deck(warm)).unwrap();
    let older = d.deck("Older");
    d.due_cards(older, 598, 30);
    d.minutes(10);
    assert_eq!(d.lib.answer_times().unwrap().seen_ms, 7_000);
    let (promised, normal) = promise_and_normal(&mut d);
    assert!(normal <= i64::from(promised), "promised {promised}, normal on day {normal}");
}

/// Once the nearest deck's last must-learn card is answered mid-session, the
/// next near deck keeps its rank, so the session's later pages still ask it.
#[test]
fn a_session_keeps_the_next_near_decks_cards() {
    let mut d = Day::new();
    let a = d.deck("A");
    let b = d.deck("B");
    d.new_cards(a, 3, 60);
    d.new_cards(b, 30, 60);
    d.clock.set(NOW);
    d.lib.set_setting(Setting::NearDays, "30").unwrap();
    d.lib.set_deck(a, vec![DeckField::Assessments(vec![date_in(5)])]).unwrap();
    d.lib.set_deck(b, vec![DeckField::Assessments(vec![date_in(10)])]).unwrap();
    // Both in their last days, so all 33 are offered today: A's 3 are
    // answered before the second page is read.
    d.lib.set_setting(Setting::FinalDays, "14").unwrap();
    d.minutes(60);
    let offer = d.today().offered;
    assert_eq!(offer.len(), 33);
    let query = flip_query(day_of(NOW));
    let mut asked = Vec::new();
    let mut held: Vec<PromptRef> = Vec::new();
    let mut page = d.lib.study(&query, None, 20).unwrap();
    assert!(page.next.is_some(), "a second page");
    loop {
        let prompts: Vec<PromptRef> = page.prompts.iter().map(|p| p.view.prompt).collect();
        held.extend(&prompts);
        // The next page is read once 5 are left to answer.
        while held.len() > 5 {
            d.answer(held.remove(0), 25_000);
        }
        asked.extend(prompts);
        let Some(after) = page.next.clone() else { break };
        page = d.lib.study_holding(&query, Some(&after), 20, &asked).unwrap();
    }
    assert_eq!(asked.len(), offer.len(), "as many asked as offered");
    assert_eq!(asked, offer, "each of today's offer once, in order");
}

/// A near deck whose last must-learn card today's offer takes is not near
/// tomorrow, so the estimate gives current its own share from then on.
#[test]
fn the_estimate_ends_a_near_share_once_its_deck_is_learned() {
    let mut d = Day::new();
    let older = d.deck("Older");
    d.new_cards(older, 1000, 60);
    let current = d.deck("Current");
    d.due_cards(current, 300, 12);
    let course = d.deck("Course");
    d.new_cards(course, 1, 5);
    d.clock.set(NOW);
    d.lib.set_setting(Setting::NearDays, "30").unwrap();
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(20)])]).unwrap();
    d.minutes(10);
    let today = d.today();
    let promised = d.catching_up().expect("work waits");
    let seen = d.lib.answer_times().unwrap().seen_ms;
    for p in today.offered {
        d.answer(p, seen);
    }
    d.clock.set(NOW + DAY_MS);
    let tomorrow = d.catching_up().expect("work still waits");
    // Today's estimate counted tomorrow as tomorrow counts itself, but for
    // the part of today's answers it counted as forgotten and back
    // tomorrow: every answer here was Good, so tomorrow may be a day short.
    // Keeping the near share past today would make it shorter still.
    assert!(
        (tomorrow + 1..=tomorrow + 2).contains(&promised),
        "promised {promised}, tomorrow says {tomorrow}"
    );
}

/// A Flip session on today's offer as the review screen runs one: pages of
/// 20, the next read once 5 are left to answer, the rest answered at the
/// end. `between` runs once, after the first page's first answers. Gives
/// what was answered, in order.
fn run_session(d: &mut Day, mut between: impl FnMut(&mut Day)) -> Vec<PromptRef> {
    let query = flip_query(day_of(NOW));
    let mut held: Vec<PromptRef> = Vec::new();
    let mut answered = Vec::new();
    let mut next: Option<String> = None;
    let mut first = true;
    loop {
        // The session holds every prompt it was given, answered or not.
        let given = [answered.as_slice(), held.as_slice()].concat();
        let page = d.lib.study_holding(&query, next.as_deref(), 20, &given).unwrap();
        held.extend(page.prompts.iter().map(|p| p.view.prompt));
        next = page.next;
        let keep = if next.is_some() { 5 } else { 0 };
        while held.len() > keep {
            let p = held.remove(0);
            d.answer(p, 25_000);
            answered.push(p);
            if first {
                between(d);
                first = false;
            }
        }
        if next.is_none() {
            return answered;
        }
    }
}

/// How many prompts were answered twice, and how many of today's offer
/// were left unasked: both 0 for a whole session.
fn twice_and_left(d: &Day, answered: &[PromptRef]) -> (usize, usize) {
    let mut seen = HashSet::new();
    let twice = answered.iter().filter(|p| !seen.insert(**p)).count();
    (twice, d.today().offered.len())
}

/// Two near decks, A nearer than B; A's must-learn cards are `a_new`.
fn two_near_decks(a_new: usize, b_new: usize) -> (Day, DeckId, DeckId) {
    let mut d = Day::new();
    let a = d.deck("A");
    let b = d.deck("B");
    d.new_cards(a, a_new, 60);
    d.new_cards(b, b_new, 60);
    d.clock.set(NOW);
    d.lib.set_setting(Setting::NearDays, "30").unwrap();
    d.lib.set_deck(a, vec![DeckField::Assessments(vec![date_in(5)])]).unwrap();
    d.lib.set_deck(b, vec![DeckField::Assessments(vec![date_in(10)])]).unwrap();
    // Both in their last days, so no spread holds new cards back (decision 96).
    d.lib.set_setting(Setting::FinalDays, "14").unwrap();
    d.minutes(60);
    (d, a, b)
}

/// Whatever changes the near decks mid-session, a session asks each of
/// today's prompts once.
#[test]
fn a_session_holds_still_when_near_decks_change() {
    let mut found = Vec::new();
    // The nearest deck's last must-learn card is answered.
    let (mut d, _, _) = two_near_decks(3, 30);
    let answered = run_session(&mut d, |_| {});
    found.push(twice_and_left(&d, &answered));

    // The nearest deck's assessment is removed.
    let (mut d, a, _) = two_near_decks(3, 30);
    let answered = run_session(&mut d, |d| d.lib.set_deck(a, vec![DeckField::Assessments(vec![])]).unwrap());
    found.push(twice_and_left(&d, &answered));

    // A deck with nothing to learn is given a nearer assessment.
    let (mut d, _, _) = two_near_decks(0, 30);
    let x = d.deck("X");
    let answered = run_session(&mut d, |d| {
        d.lib.set_deck(x, vec![DeckField::Assessments(vec![date_in(3)])]).unwrap();
    });
    found.push(twice_and_left(&d, &answered));

    // A learned deck (only due cards) loses its assessment.
    let (mut d, a, _) = two_near_decks(0, 30);
    d.due_cards(a, 2, 30);
    d.clock.set(NOW);
    let answered = run_session(&mut d, |d| d.lib.set_deck(a, vec![DeckField::Assessments(vec![])]).unwrap());
    found.push(twice_and_left(&d, &answered));

    // The near days are raised, so another deck turns near.
    let (mut d, _, _) = two_near_decks(10, 0);
    let c = d.deck("C");
    d.new_cards(c, 20, 2);
    d.clock.set(NOW);
    d.lib.set_deck(c, vec![DeckField::Assessments(vec![date_in(20)])]).unwrap();
    d.lib.set_setting(Setting::NearDays, "10").unwrap();
    let answered = run_session(&mut d, |d| d.lib.set_setting(Setting::NearDays, "30").unwrap());
    found.push(twice_and_left(&d, &answered));

    // The nearest deck is learned while its nice cards wait.
    let (mut d, a, _) = two_near_decks(1, 14);
    let nice = d.new_cards(a, 10, 60);
    d.mark_nice(&nice);
    d.clock.set(NOW);
    let answered = run_session(&mut d, |_| {});
    found.push(twice_and_left(&d, &answered));

    // A learned deck's nice card is unmarked, so it is near again.
    let (mut d, a, _) = two_near_decks(2, 30);
    let nice = d.new_cards(a, 1, 60);
    d.mark_nice(&nice);
    d.clock.set(NOW);
    let answered =
        run_session(&mut d, |d| d.lib.edit_card(nice[0].card, vec![CardField::Nice(false)]).unwrap());
    found.push(twice_and_left(&d, &answered));
    assert_eq!(found, vec![(0, 0); 7], "(asked twice, left unasked) for each change");
}

/// A later page of today's offer needs every prompt the session was given:
/// without them it would give the same prompts again, page after page.
#[test]
fn a_later_page_without_what_the_session_was_given_is_refused() {
    let (d, _, _) = two_near_decks(3, 30);
    let query = flip_query(day_of(NOW));
    let first = d.lib.study(&query, None, 20).unwrap();
    let next = first.next.expect("more to ask");
    let given: Vec<PromptRef> = first.prompts.iter().map(|p| p.view.prompt).collect();
    assert!(matches!(d.lib.study(&query, Some(&next), 20), Err(kata_core::CoreError::InvalidInput(_))));
    assert!(matches!(
        d.lib.study_holding(&query, Some(&next), 20, &given[1..]),
        Err(kata_core::CoreError::InvalidInput(_))
    ));
    let page = d.lib.study_holding(&query, Some(&next), 20, &given).unwrap();
    assert!(page.prompts.iter().all(|p| !given.contains(&p.view.prompt)));
}

/// The prompts of `all` that are in `of`, in `all`'s order.
fn only(all: &[PromptRef], of: &[PromptRef]) -> Vec<PromptRef> {
    all.iter().filter(|p| of.contains(p)).copied().collect()
}

#[test]
fn an_assessed_decks_new_cards_are_spread() {
    let mut d = Day::new();
    let other = d.deck("Other");
    let course = d.deck("Course");
    let others = d.new_cards(other, 10, 1);
    let topic = d.new_cards(course, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(7)])]).unwrap();
    d.minutes(60);
    // Seven days to go, the last 2 for review: 30 cards over 5 days, 6 today.
    let offered = d.today().offered;
    assert_eq!(only(&offered, &topic), topic[..6]);
    assert_eq!(only(&offered, &others), others, "other decks' new cards as usual");
    for &p in &topic[..6] {
        d.answer(p, 25_000);
    }
    assert_eq!(only(&d.today().offered, &topic), [], "today's share is done");
    // Tomorrow: 24 over 4 days.
    d.clock.set(NOW + DAY_MS);
    let tomorrow = d.lib.today(&day_of(NOW + DAY_MS)).unwrap().offered;
    assert_eq!(only(&tomorrow, &topic), topic[6..12]);
    // Two days before: the first day's 6, due again, then every card still
    // unseen.
    d.clock.set(NOW + 5 * DAY_MS);
    let last = d.lib.today(&day_of(NOW + 5 * DAY_MS)).unwrap().offered;
    assert_eq!(only(&last, &topic), topic);
}

/// A deck of 40 seen prompts with varied histories (first answered 200 to 83
/// days ago, then up to 3 more times at widely varied gaps, so their memories
/// differ in strength) and 5 unseen, assessed in 2
/// days, with an hour a day; the second seen prompt answered today.
fn a_deck_two_days_out() -> (Day, Vec<PromptRef>, Vec<PromptRef>) {
    let mut d = Day::new();
    let course = d.deck("Course");
    let seen = d.new_cards(course, 40, 80);
    let unseen = d.new_cards(course, 5, 80);
    let mut answers: Vec<(i64, PromptRef)> = Vec::new();
    for (i, &p) in (0i64..).zip(&seen) {
        let mut days_ago = 200 - 3 * i;
        for j in 0..=i % 4 {
            answers.push((days_ago, p));
            days_ago -= 2 + (i * 7 + j * 11) % 30 * (j + 1);
            if days_ago < 1 {
                break;
            }
        }
    }
    answers.sort_by_key(|&(days_ago, _)| -days_ago);
    for (days_ago, p) in answers {
        d.clock.set(NOW - days_ago * DAY_MS);
        d.lib.review(p, Grade::Good, StudyMode::Flip, 10_000).unwrap();
    }
    d.clock.set(NOW);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(2)])]).unwrap();
    d.minutes(60);
    d.answer(seen[1], 10_000);
    (d, seen, unseen)
}

/// What a deck two days out offers: what's due now in due order, then every
/// unseen one, then (with the time the day's other work leaves) the seen
/// prompts not answered today whose recall on the date's morning is under
/// `under`, weakest first. How many seen
/// prompts were left out.
fn last_day_offer(d: &Day, seen: &[PromptRef], unseen: &[PromptRef], under: f32) -> (Vec<PromptRef>, usize) {
    let exam = day_of(NOW).start_ms() + 2 * DAY_MS;
    let scheduler = Scheduler::new(DEFAULT_RETENTION).unwrap();
    let (mut due_now, mut weak) = (Vec::new(), Vec::new());
    let mut kept = 0;
    for &p in seen {
        let card = d.lib.card(p.card).unwrap().unwrap();
        let s = card.prompts[0].1;
        let (due, last) = (s.due_ms.unwrap(), s.last_review_ms.unwrap());
        let recall = scheduler.recall(s.memory.unwrap(), last, exam);
        if due <= NOW + 1_000 {
            due_now.push((due, p));
        } else if recall < under && p != seen[1] {
            weak.push((recall, p));
        } else {
            kept += 1;
        }
    }
    due_now.sort_by_key(|&(due, p)| (due, p.card));
    let mut by_due: Vec<PromptRef> = weak.iter().map(|&(_, p)| p).collect();
    by_due.sort_by_key(|p| {
        let s = d.lib.card(p.card).unwrap().unwrap().prompts[0].1;
        (s.due_ms, p.card)
    });
    weak.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.card.cmp(&b.1.card)));
    assert_ne!(
        by_due,
        weak.iter().map(|&(_, p)| p).collect::<Vec<_>>(),
        "weakest first isn't due order here"
    );
    let offer = due_now
        .into_iter()
        .map(|(_, p)| p)
        .chain(unseen.iter().copied())
        .chain(weak.into_iter().map(|(_, p)| p));
    (offer.collect(), kept)
}

#[test]
fn the_last_two_days_offer_what_would_be_forgotten_weakest_first() {
    let (d, seen, unseen) = a_deck_two_days_out();
    // Due now, then every card still unseen, then those likely forgotten by
    // the morning of the date (recall under 0.95), weakest first.
    let (expected, kept) = last_day_offer(&d, &seen, &unseen, 0.95);
    assert!(kept > 1 && expected.len() > unseen.len() + 1, "the cut is tested both ways: {kept} kept");
    assert_eq!(d.today().offered, expected);
}

#[test]
fn the_last_days_can_offer_every_card() {
    let (mut d, seen, unseen) = a_deck_two_days_out();
    d.lib.set_setting(Setting::FinalCards, r#""every_card""#).unwrap();
    // Every seen card not answered today, weakest first.
    let (expected, kept) = last_day_offer(&d, &seen, &unseen, f32::INFINITY);
    assert_eq!(kept, 1, "only the card answered today");
    assert_eq!(d.today().offered, expected);
}

#[test]
fn the_number_of_last_days_is_a_setting() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let topic = d.new_cards(course, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(7)])]).unwrap();
    d.minutes(60);
    d.lib.set_setting(Setting::FinalDays, "3").unwrap();
    assert_eq!(only(&d.today().offered, &topic), topic[..8], "30 cards over 4 days");
    d.lib.set_setting(Setting::FinalDays, "0").unwrap();
    assert_eq!(only(&d.today().offered, &topic), topic[..5], "over all 7 days");
}

#[test]
fn with_no_daily_time_an_assessment_changes_nothing() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let topic = d.new_cards(course, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(7)])]).unwrap();
    assert_eq!(d.today().offered, topic[..20], "Phase 6's rule: 20 new");
}

/// With a daily time, today says each assessed deck's plan while its new
/// cards are spread: how many are left to learn, the last day of the
/// spread, and about how many minutes a day they take (decision 96).
#[test]
fn today_says_an_assessed_decks_plan() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let topic = d.new_cards(course, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(7)])]).unwrap();
    assert_eq!(d.today().plans, [], "no plan without a daily time");
    d.minutes(60);
    let plan = |new_prompts, minutes_a_day| DeckPlan {
        deck: course,
        new_prompts,
        until: date_in(4).parse().unwrap(),
        minutes_a_day,
    };
    // 30 over 5 days, 6 a day at 25 s each: 2.5 minutes, so about 3.
    assert_eq!(d.today().plans, [plan(30, 3)]);
    for &p in &topic[..2] {
        d.answer(p, 25_000);
    }
    assert_eq!(d.today().plans, [plan(30, 3)], "those begun today still count");
    for &p in &topic[2..] {
        d.answer(p, 25_000);
    }
    assert_eq!(d.today().plans, [], "nothing left to learn");
    // In the last days there's no spread to plan.
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(2)])]).unwrap();
    assert_eq!(d.today().plans, []);
}

/// A spread deck's new prompts, read on their own, leave the rest of the
/// current side's read to other decks: 10 minutes, Course's share of 10
/// (250 s), then 14 of Other fill the day.
#[test]
fn a_spread_deck_leaves_the_day_to_other_current_decks() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let other = d.deck("Other");
    let topic = d.new_cards(course, 100, 2);
    let others = d.new_cards(other, 50, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(12)])]).unwrap();
    d.minutes(10);
    let offered = d.today().offered;
    assert_eq!(only(&offered, &topic), topic[..10]);
    assert_eq!(only(&offered, &others), others[..14]);
}

/// The last days' extra prompts wait for the day's real current work: a
/// recent deck's due cards come before any of them.
#[test]
fn the_last_days_extras_come_after_other_current_work() {
    let (mut d, seen, unseen) = a_deck_two_days_out();
    let (expected, _) = last_day_offer(&d, &seen, &unseen, 0.95);
    // The expected offer is due, then unseen, then the extras: those after
    // the last unseen one.
    let after_unseen = expected.iter().rposition(|p| unseen.contains(p)).unwrap() + 1;
    let extras = &expected[after_unseen..];
    assert_ne!(extras, &[] as &[PromptRef]);
    let recent = d.deck("Recent");
    let due = d.due_cards(recent, 3, 10);
    let offered = d.today().offered;
    let at = |p: &PromptRef| offered.iter().position(|o| o == p);
    let last_due = due.iter().map(|p| at(p).expect("due offered")).max().unwrap();
    let first_extra = extras.iter().filter_map(at).min().expect("an extra offered");
    assert!(last_due < first_extra, "due at {last_due}, first extra at {first_extra}");
}

/// A deck whose cards are all nice to learn offers its unseen ones in its
/// last days before the extras, as a must-learn deck does.
#[test]
fn the_last_days_extras_come_after_nice_unseen_cards() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let seen = d.due_cards(course, 5, 1);
    let unseen = d.new_cards(course, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Nice(true), DeckField::Assessments(vec![date_in(2)])]).unwrap();
    d.lib.set_setting(Setting::FinalCards, r#""every_card""#).unwrap();
    d.minutes(60);
    let all = d.today().offered;
    assert!(seen.iter().all(|p| all.contains(p)), "the seen cards are extras: {all:?}");
    // 300 s: 12 unseen at 25 s each, and no time left for the extras.
    d.minutes(5);
    assert_eq!(d.today().offered, unseen[..12]);
}

/// A spread shares the new cards by each day's time: a holiday learns none,
/// an easy day half.
#[test]
fn a_spread_follows_holidays_and_easy_days() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let topic = d.new_cards(course, 80, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(10)])]).unwrap();
    d.minutes(60);
    let plan = |until: i64, minutes_a_day| DeckPlan {
        deck: course,
        new_prompts: 80,
        until: date_in(until).parse().unwrap(),
        minutes_a_day,
    };
    // Days 0 to 7 before the last two: 10 a day, at 25 s about 5 minutes.
    assert_eq!(only(&d.today().offered, &topic).len(), 10);
    assert_eq!(d.today().plans, [plan(7, 5)]);
    // Days 4 to 7 a holiday: 20 a day over days 0 to 3, about 9 minutes.
    holidays(&mut d, &[(4, 7)]);
    assert_eq!(only(&d.today().offered, &topic).len(), 20);
    assert_eq!(d.today().plans, [plan(3, 9)]);
    // No holiday, and every weekday but today's easy: today and day 7 give
    // 60 minutes, days 1 to 6 30, so today gets 2 parts of 10: 16. A full
    // day learns 16 at 25 s, about 7 minutes.
    holidays(&mut d, &[]);
    let weekday =
        |days: i64| LocalDate::from_days_since_1970(NOW.div_euclid(DAY_MS) + days).unwrap().weekday();
    let easy: Vec<String> = (1..7).map(|n| weekday(n).to_string()).collect();
    d.lib.set_setting(Setting::EasyDays, &format!("[{}]", easy.join(","))).unwrap();
    assert_eq!(only(&d.today().offered, &topic).len(), 16);
    assert_eq!(d.today().plans, [plan(7, 7)]);
}

/// Catching up counts a spread's new cards at the plan's pace: each day
/// gives the plan its share first, and the rest goes to what's waiting.
#[test]
fn catching_up_follows_a_spread() {
    let mut d = Day::new();
    let old = d.deck("Old");
    let course = d.deck("Course");
    let due = d.due_cards(old, 300, 60);
    let topic = d.new_cards(course, 500, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(52)])]).unwrap();
    d.minutes(10);
    let today = d.today();
    // 10 a day of the 500 over 50 days (250 s), and the older in the 350 s
    // left: 35 at 10 s would be today and 8 more. But the older waited two
    // months, so nearly a quarter of each day's are forgotten, taking
    // longer and back the next day, and from the fifth day the course's
    // learned cards come back due, taking current's time before its new
    // ones: today and 15 more.
    assert_eq!(only(&today.offered, &topic).len(), 10);
    assert_eq!(only(&today.offered, &due).len(), d.fit(&due, 350_000));
    assert_eq!(d.catching_up(), Some(16));
    let (promised, normal) = promise_and_normal(&mut d);
    assert!(normal <= i64::from(promised), "promised {promised}, normal on day {normal}");
}

/// A near deck's spread brings its must-learn cards first, then its nice
/// ones; once the must-learn ones are seen the deck is near no more, so
/// the days after give current its own share, not three quarters.
#[test]
fn catching_up_follows_a_spread_of_nice_cards() {
    let mut d = Day::new();
    let old = d.deck("Old");
    let due = d.due_cards(old, 300, 60);
    let course = d.deck("Course");
    let topic = d.new_cards(course, 200, 1);
    d.mark_nice(&topic[1..]);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(5)])]).unwrap();
    d.minutes(10);
    let today = d.today();
    // A spread of 200 over 3 days is 67 a day. Today is near: 450 s for
    // current (the must-learn card and 17 nice) and 150 s for older (13,
    // each 10 s and more for the quarter or so expected forgotten).
    assert_eq!(only(&today.offered, &topic), topic[..18]);
    assert_eq!(only(&today.offered, &due), due[..d.fit(&due, 150_000)]);
    // Then near no more, so half each: 12 nice and about 26 older a day. The
    // spread's 182 left come 67, 67 and 48; the 287 older left at 10 s each
    // would take today and 10 more. Nearly a quarter of each day's are
    // forgotten, more the longer they have waited, taking longer and back
    // the next day; and those back are still the work that waited today, so
    // it is done only on a day that answers them too: today and 20 more.
    assert_eq!(d.catching_up(), Some(21));
}

/// A topic inside a course takes the course's learn-by date (decision 119).
#[test]
fn a_topic_takes_its_course_s_learn_by_date() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let topic = d.deck("Topic");
    d.lib.set_deck(topic, vec![DeckField::Parent(Some(course))]).unwrap();
    d.new_cards(topic, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(7)])]).unwrap();
    d.minutes(60);
    let plans = d.today().plans;
    assert_eq!(plans.iter().map(|p| p.deck).collect::<Vec<_>>(), [topic]);
    assert_eq!(plans[0].until, date_in(4).parse().unwrap());
}

/// A topic with its own earlier date keeps it (decision 119).
#[test]
fn a_topic_with_its_own_date_keeps_it() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let topic = d.deck("Topic");
    d.lib
        .set_deck(topic, vec![DeckField::Parent(Some(course)), DeckField::Assessments(vec![date_in(6)])])
        .unwrap();
    d.new_cards(topic, 30, 1);
    d.lib.set_deck(course, vec![DeckField::Assessments(vec![date_in(9)])]).unwrap();
    d.minutes(60);
    let plans = d.today().plans;
    assert_eq!(plans.iter().map(|p| p.deck).collect::<Vec<_>>(), [topic]);
    assert_eq!(plans[0].until, date_in(3).parse().unwrap(), "its own date, less the last 3 days");
}

/// An archived deck's cards leave today's offer, and their schedules stay
/// as they were (decision 118).
#[test]
fn a_hidden_deck_is_not_in_today_s_offer_but_stays_scheduled() {
    let mut d = Day::new();
    let course = d.deck("Course");
    let due = d.due_cards(course, 3, 5);
    assert!(due.iter().all(|p| d.today().offered.contains(p)));
    let before = d.lib.snapshot().unwrap();
    d.lib.set_deck(course, vec![DeckField::Archived(true)]).unwrap();
    assert_eq!(d.today().offered, []);
    d.lib.set_deck(course, vec![DeckField::Archived(false)]).unwrap();
    assert!(due.iter().all(|p| d.today().offered.contains(p)), "back, due as before");
    let due_of = |s: &kata_core::store::LibrarySnapshot| {
        let t = s.tables.iter().find(|t| t.name == "prompts").unwrap();
        let at = t.columns.iter().position(|c| c == "due").unwrap();
        t.rows.iter().map(|r| r[at].clone()).collect::<Vec<_>>()
    };
    assert_eq!(due_of(&d.lib.snapshot().unwrap()), due_of(&before));
}

/// Home's ring splits today's offer into new and due (decision 129): the
/// offered cards asked only for new prompts, with or without a daily time.
#[test]
fn today_says_how_many_offered_cards_are_new() {
    let mut d = Day::new();
    let deck = d.deck("Older");
    d.due_cards(deck, 30, 30);
    let fresh = d.new_cards(deck, 25, 30);
    let new: HashSet<_> = fresh.iter().map(|p| p.card).collect();
    let count = |today: &Today| today.offered.iter().filter(|p| new.contains(&p.card)).count();
    let today = d.today();
    assert_eq!(today.offered_new_cards, 20, "the day's 20 new cards");
    // Ten minutes hold the 30 due and some of the new.
    d.minutes(10);
    let today = d.today();
    assert!(
        count(&today) > 0 && count(&today) < 25,
        "some new: {} of {}",
        count(&today),
        today.offered.len()
    );
    assert_eq!(today.offered_new_cards as usize, count(&today));
}

/// A deck deleted here but brought back by a card added to it elsewhere is
/// on Home again, and so are its learn-by dates, for it and the decks inside.
#[test]
fn a_deck_a_card_brought_back_keeps_its_dates() {
    let (mut a, _) = device_at(NOW);
    let (mut b, _) = device_at(NOW);
    let course = a.create_deck("Course", None).unwrap();
    let topic = a.create_deck("Topic", None).unwrap();
    a.move_deck(topic, Some(course), None).unwrap();
    a.add_card(topic, card(CardKind::Basic, "Q1")).unwrap();
    a.set_deck(course, vec![DeckField::Assessments(vec![date_in(30)])]).unwrap();
    a.set_setting(Setting::DailyMinutes, "60").unwrap();
    send(&a, &mut b);
    a.delete(EntityRef::Deck(course)).unwrap();
    b.add_card(course, card(CardKind::Basic, "Q2")).unwrap();
    send(&b, &mut a);
    let listed: Vec<DeckId> = a.decks(&day_of(NOW)).unwrap().into_iter().map(|d| d.id).collect();
    assert!(listed.contains(&course), "{listed:?}");
    let planned: Vec<DeckId> = a.today(&day_of(NOW)).unwrap().plans.into_iter().map(|p| p.deck).collect();
    assert!(planned.contains(&course) && planned.contains(&topic), "{planned:?}");
}
