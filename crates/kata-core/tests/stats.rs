// SPDX-License-Identifier: AGPL-3.0-or-later
//! Stats (decision 73): cards studied a day, right first time, mastered
//! over time and the next week's load.
//!
//! The day is Phase 8's `Day` (midnight); answers are filed in the zone the
//! stats are asked in, as Today files them.

mod common;

use common::{HOUR_MS, T0, card, device_at};
use kata_core::clock::ManualClock;
use kata_core::day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::scheduler::DAY_MS;
use kata_core::settings::Setting;
use kata_core::store::{
    ImportBatch, ImportCard, ImportCollection, ImportReview, Library, MASTERED_DAYS, StatsView,
};

/// Nine in the morning, 400 days after T0's day.
const NOW: i64 = (T0 / DAY_MS + 400) * DAY_MS + 9 * HOUR_MS;

struct Lib {
    lib: Library,
    clock: ManualClock,
}

impl Lib {
    /// A library begun 400 days before `NOW`.
    fn new() -> Self {
        let (lib, clock) = device_at(NOW - 400 * DAY_MS);
        Self { lib, clock }
    }

    /// `n` basic cards in a new deck, added `days_ago`.
    fn cards(&mut self, n: usize, days_ago: i64) -> Vec<PromptRef> {
        self.clock.set(NOW - days_ago * DAY_MS);
        let deck = self.lib.create_deck("Course", None).unwrap();
        let ids = self
            .lib
            .add_cards(deck, (0..n).map(|i| card(CardKind::Basic, &format!("Q{i}"))).collect())
            .unwrap();
        ids.into_iter().map(|card| PromptRef { card, key: PromptKey::Front }).collect()
    }

    /// An answer `days_ago`, at nine plus `minute` minutes.
    fn answer_at(
        &mut self,
        prompt: PromptRef,
        grade: Grade,
        days_ago: i64,
        minute: i64,
    ) -> kata_core::ids::EventId {
        self.clock.set(NOW - days_ago * DAY_MS + minute * 60_000);
        self.lib.review(prompt, grade, StudyMode::Flip, 10_000).unwrap().review
    }

    /// The stats at `NOW`, wherever the clock was left.
    fn stats(&mut self) -> StatsView {
        self.clock.set(NOW);
        self.lib.stats(&day::Day::utc(NOW)).unwrap()
    }
}

/// Today is the last of the 30 days.
const TODAY: usize = 29;

#[test]
fn studied_counts_cards_once_a_day() {
    let mut l = Lib::new();
    let p = l.cards(2, 10);
    // In time order: the library's clock only moves forward.
    l.answer_at(p[1], Grade::Good, 1, 0);
    l.answer_at(p[0], Grade::Again, 0, 0);
    l.answer_at(p[0], Grade::Good, 0, 1);
    l.answer_at(p[0], Grade::Good, 0, 2);
    l.answer_at(p[1], Grade::Good, 0, 3);
    let s = l.stats();
    assert_eq!(s.studied[TODAY], 2);
    assert_eq!(s.studied[TODAY - 1], 1);
    assert_eq!(s.studied.iter().sum::<u32>(), 3);
}

#[test]
fn right_first_time_uses_each_days_first_answer() {
    let mut l = Lib::new();
    let p = l.cards(3, 10);
    l.answer_at(p[0], Grade::Again, 0, 0);
    l.answer_at(p[0], Grade::Good, 0, 1);
    l.answer_at(p[1], Grade::Easy, 0, 2);
    // Hard was recalled, but not right first time: only Good or Easy is.
    l.answer_at(p[2], Grade::Hard, 0, 3);
    assert_eq!(l.stats().right_first_time, Some(1.0 / 3.0));
}

#[test]
fn an_undone_answer_leaves_the_stats() {
    let mut l = Lib::new();
    let p = l.cards(1, 10);
    let first = l.answer_at(p[0], Grade::Again, 0, 0);
    l.answer_at(p[0], Grade::Good, 0, 1);
    l.lib.retract(first).unwrap();
    let s = l.stats();
    assert_eq!(s.studied[TODAY], 1, "the card still has an answer today");
    assert_eq!(s.right_first_time, Some(1.0), "its first answer now is the Good one");
    let mut only = Lib::new();
    let q = only.cards(1, 10);
    let undone = only.answer_at(q[0], Grade::Good, 0, 0);
    only.lib.retract(undone).unwrap();
    assert_eq!(only.stats().studied[TODAY], 0);
    assert_eq!(only.stats().right_first_time, None);
}

#[test]
fn no_answers_yet_gives_empty_stats() {
    let mut l = Lib::new();
    l.cards(5, 3);
    let s = l.stats();
    assert_eq!(s.studied, [0; 30]);
    assert_eq!(s.right_first_time, None);
    assert!(s.mastered.iter().all(|&(_, n)| n == 0));
}

#[test]
fn a_year_away_shows_the_gap() {
    let mut l = Lib::new();
    let p = l.cards(1, 390);
    l.answer_at(p[0], Grade::Good, 380, 0);
    let s = l.stats();
    assert_eq!(s.studied, [0; 30], "nothing in the last 30 days");
}

#[test]
fn answers_from_a_clock_a_year_ahead_stay_out_of_the_30_days() {
    let mut l = Lib::new();
    let p = l.cards(1, 10);
    l.answer_at(p[0], Grade::Good, -365, 0);
    l.clock.set(NOW);
    let s = l.stats();
    assert_eq!(s.studied, [0; 30]);
}

/// A card mastered on a clock a year ahead counts as of today: the graph
/// ends at today, and its last point says one.
#[test]
fn mastered_with_a_clock_a_year_ahead_stops_at_today() {
    let mut l = Lib::new();
    let p = l.cards(1, 10);
    let mut at = NOW + 365 * DAY_MS;
    loop {
        l.clock.set(at);
        l.lib.review(p[0], Grade::Easy, StudyMode::Flip, 5_000).unwrap();
        let view = l.lib.card(p[0].card).unwrap().unwrap();
        let (_, schedule) = view.prompts.iter().find(|(k, _)| *k == p[0].key).unwrap();
        if f64::from(schedule.memory.unwrap().stability) >= MASTERED_DAYS {
            break;
        }
        at = schedule.due_ms.unwrap().max(at + DAY_MS);
    }
    let s = l.stats();
    let today = i32::try_from(NOW.div_euclid(DAY_MS)).unwrap();
    assert!(s.mastered.iter().all(|&(d, _)| d <= today), "{:?}", s.mastered);
    assert_eq!(s.mastered.last(), Some(&(today, 1)), "mastered now, so counted today");
}

/// A mastered card deleted on a clock a year ahead is gone now: the last
/// point says none.
#[test]
fn a_mastered_card_deleted_on_a_clock_ahead_counts_none_today() {
    let mut l = Lib::new();
    let p = l.cards(1, 300);
    master(&mut l, p[0], 300);
    l.clock.set(NOW + 365 * DAY_MS);
    l.lib.delete_cards(&[p[0].card]).unwrap();
    let s = l.stats();
    let today = i32::try_from(NOW.div_euclid(DAY_MS)).unwrap();
    assert_eq!(s.mastered.last(), Some(&(today, 0)), "{:?}", s.mastered);
}

/// An answer is filed by the day it fell on in the zone the stats are asked
/// in: near midnight, the same answer is on different days in two zones.
#[test]
fn stats_are_filed_in_the_zone_asked_in() {
    let mut l = Lib::new();
    let p = l.cards(1, 10);
    // 23:30 UTC yesterday: still yesterday in UTC, already today in Sydney.
    l.clock.set(NOW - 9 * HOUR_MS - 30 * 60_000);
    l.lib.review(p[0], Grade::Good, StudyMode::Flip, 10_000).unwrap();
    l.clock.set(NOW);
    let utc = l.lib.stats(&day::Day::utc(NOW)).unwrap();
    let sydney = l.lib.stats(&day::Day::in_zone("Australia/Sydney", NOW).unwrap()).unwrap();
    assert_eq!((utc.studied[TODAY - 1], utc.studied[TODAY]), (1, 0));
    assert_eq!((sydney.studied[TODAY - 1], sydney.studied[TODAY]), (0, 1));
}

/// The next 7 days: the prompts due each day (today's with all overdue),
/// the minutes they take, and the daily time to hold them against.
#[test]
fn next_week_counts_whats_due_each_day() {
    let mut l = Lib::new();
    let p = l.cards(3, 20);
    for &prompt in &p {
        l.answer_at(prompt, Grade::Good, 10, 0);
    }
    l.clock.set(NOW);
    l.lib.set_setting(Setting::DailyMinutes, "20").unwrap();
    let s = l.stats();
    let today = day::Day::utc(NOW).local_day();
    assert_eq!(
        s.next_week.iter().map(|d| d.local_day).collect::<Vec<_>>(),
        (today..today + 7).collect::<Vec<_>>()
    );
    assert_eq!(
        s.next_week.iter().map(|d| d.prompts).sum::<u32>(),
        3,
        "each due once in the week, or overdue"
    );
    assert!(s.next_week.iter().all(|d| d.daily_minutes == Some(20)));
    assert!(s.next_week.iter().all(|d| (d.prompts == 0) == (d.minutes == 0)));
}

/// Each prompt is filed on the day it falls due (an overdue one today), and
/// each day's minutes are its prompts at the recent pace, rounded up.
#[test]
fn next_week_files_each_prompt_on_its_day_and_rounds_minutes_up() {
    let mut l = Lib::new();
    let p = l.cards(4, 30);
    l.answer_at(p[0], Grade::Again, 20, 0);
    l.answer_at(p[1], Grade::Good, 3, 0);
    l.answer_at(p[2], Grade::Easy, 2, 0);
    l.answer_at(p[3], Grade::Good, 1, 0);
    let s = l.stats();
    let today_start = NOW / DAY_MS * DAY_MS;
    let mut expected = [0_u32; 7];
    for prompt in &p {
        let card = l.lib.card(prompt.card).unwrap().unwrap();
        let due = card.prompts[0].1.due_ms.unwrap();
        let at = usize::try_from((due - today_start).max(0) / DAY_MS).unwrap();
        if at < 7 {
            expected[at] += 1;
        }
    }
    assert!(expected[0] >= 1, "the overdue one is today's: {expected:?}");
    assert!(expected[1..].iter().any(|&n| n > 0), "some fall on later days: {expected:?}");
    assert_eq!(s.next_week.map(|d| d.prompts), expected);
    // Ten seconds an answer: one prompt is a sixth of a minute, shown as 1.
    assert_eq!(s.next_week.map(|d| d.minutes), expected.map(|n| (n * 10_000).div_ceil(60_000)));
}

/// Mastered over time follows the cards' progress: today's count is the
/// cards mastered now, and a card that loses it leaves the count that day.
#[test]
fn todays_mastered_count_matches_cards_progress() {
    let mut l = Lib::new();
    let p = l.cards(3, 300);
    for prompt in &p[..2] {
        master(&mut l, *prompt, 300);
    }
    let s = l.stats();
    let mastered_now = l.lib.decks(&day::Day::utc(NOW)).unwrap().iter().map(|d| d.mastered).sum::<u32>();
    assert_eq!(s.mastered.last().map(|&(_, n)| n), Some(mastered_now));
    assert_eq!(mastered_now, 2);
}

#[test]
fn mastered_over_time_follows_the_fold() {
    let mut l = Lib::new();
    let p = l.cards(1, 300);
    let reached = master(&mut l, p[0], 300);
    l.answer_at(p[0], Grade::Again, 5, 0);
    let s = l.stats();
    let on = |days_ago: i64| {
        let local = i32::try_from((NOW - days_ago * DAY_MS).div_euclid(DAY_MS)).unwrap();
        s.mastered.iter().rev().find(|&&(d, _)| d <= local).map_or(0, |&(_, n)| n)
    };
    assert_eq!(on(reached + 1), 0, "before it was mastered");
    assert_eq!(on(reached - 1), 1, "once mastered");
    assert_eq!(on(4), 0, "after the lapse");
}

#[test]
fn an_edit_that_drops_a_prompt_moves_mastery() {
    let mut l = Lib::new();
    let deck = l.lib.create_deck("Words", None).unwrap();
    let id = l.lib.add_card(deck, card(CardKind::Reversed, "chat")).unwrap();
    master(&mut l, PromptRef { card: id, key: PromptKey::Front }, 300);
    assert_eq!(l.stats().mastered.last().map_or(0, |&(_, n)| n), 0, "the back is still weak");
    l.clock.set(NOW);
    l.lib.edit_card(id, vec![CardField::Kind(CardKind::Basic)]).unwrap();
    assert_eq!(l.stats().mastered.last().map(|&(_, n)| n), Some(1), "only the front is asked now");
}

#[test]
fn a_deleted_card_leaves_mastered_from_its_delete() {
    let mut l = Lib::new();
    let p = l.cards(1, 300);
    master(&mut l, p[0], 300);
    l.clock.set(NOW - 3 * DAY_MS);
    l.lib.delete(EntityRef::Card(p[0].card)).unwrap();
    l.clock.set(NOW);
    let s = l.stats();
    assert_eq!(s.mastered.last().map(|&(_, n)| n), Some(0));
    assert!(s.mastered.iter().any(|&(_, n)| n == 1), "it counted before its delete");
}

/// An imported card's answers fill mastered over time from when they were
/// given, not from the day of the import.
#[test]
fn imported_history_fills_mastered_over_time() {
    let mut l = Lib::new();
    l.clock.set(NOW);
    let reviews = [300, 296, 285, 255, 180]
        .iter()
        .map(|&days| ImportReview {
            key: PromptKey::Front,
            grade: Grade::Easy,
            at_ms: NOW - days * DAY_MS,
            duration_ms: 5_000,
        })
        .collect();
    let card = ImportCard {
        matched: None,
        take_fields: true,
        keep_edits: false,
        deck: vec!["Imported".into()],
        here: Vec::new(),
        new: card(CardKind::Basic, "Q"),
        source: None,
        added: Some(NOW - 301 * DAY_MS),
        suspended: false,
        reviews,
    };
    l.lib
        .import_batch(&ImportBatch {
            collection: ImportCollection::New("File".into()),
            cards: vec![card],
            started_ms: NOW,
        })
        .unwrap();
    let s = l.stats();
    assert_eq!(s.mastered.last().map(|&(_, n)| n), Some(1));
    let today = day::Day::utc(NOW).local_day();
    let since = s.mastered.iter().find(|&&(_, n)| n == 1).map(|&(d, _)| d).unwrap();
    assert!(since < today - 150, "mastered from its answers, {} days ago", today - since);
}

#[test]
fn rebuild_gives_the_same_stats() {
    let mut l = Lib::new();
    let p = l.cards(4, 300);
    master(&mut l, p[0], 300);
    l.answer_at(p[1], Grade::Again, 2, 0);
    l.answer_at(p[2], Grade::Good, 0, 0);
    let before = l.stats();
    l.lib.rebuild_projection().unwrap();
    assert_eq!(l.stats(), before);
}

/// Answers Easy at each due time from `days_ago` until the card is
/// mastered; how many days ago that was.
fn master(l: &mut Lib, prompt: PromptRef, days_ago: i64) -> i64 {
    let mut at = NOW - days_ago * DAY_MS;
    loop {
        l.clock.set(at);
        l.lib.review(prompt, Grade::Easy, StudyMode::Flip, 5_000).unwrap();
        let view = l.lib.card(prompt.card).unwrap().unwrap();
        let (_, schedule) = view.prompts.iter().find(|(k, _)| *k == prompt.key).unwrap();
        if f64::from(schedule.memory.unwrap().stability) >= MASTERED_DAYS {
            return (NOW - at).div_euclid(DAY_MS);
        }
        at = schedule.due_ms.unwrap().max(at + DAY_MS);
        assert!(at < NOW, "mastered before now");
    }
}

/// A version 13 file works out its prompts' strong spans when it opens, so
/// mastered over time has its history at once.
#[test]
fn upgrading_fills_mastered_over_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let clock = ManualClock::new(NOW - 400 * DAY_MS);
    let before = {
        let mut l = Lib { lib: Library::open(&path, Box::new(clock.clone())).unwrap(), clock: clock.clone() };
        let p = l.cards(2, 300);
        master(&mut l, p[0], 300);
        l.stats()
    };
    assert_eq!(before.mastered.last().map(|&(_, n)| n), Some(1));
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(&format!("{} PRAGMA user_version = 13;", common::UNDO_V14))
        .unwrap();
    let mut l = Lib { lib: Library::open(&path, Box::new(clock.clone())).unwrap(), clock };
    assert_eq!(l.stats(), before);
}
