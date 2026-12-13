// SPDX-License-Identifier: AGPL-3.0-or-later
//! Days on real clock-change days. Every edge the core reads is that day's
//! own midnight in the user's time zone, never one found by adding 24 hours,
//! and every "today" runs from the day's start up to the next day's.

mod common;

use common::{card, device_at, send};
use kata_core::clock::{ManualClock, WallClock as _};
use kata_core::day::Day;
use kata_core::event::DeckField;
use kata_core::ids::{DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::scheduler::{DEFAULT_RETENTION, Scheduler};
use kata_core::settings::Setting;
use kata_core::store::{Ask, Library, Scope, StudyQuery};

const SYDNEY: &str = "Australia/Sydney";
const HOUR_MS: i64 = 3_600_000;

/// An instant written in RFC 3339, in ms.
fn at(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn sydney(instant: &str) -> Day {
    Day::in_zone(SYDNEY, at(instant)).unwrap()
}

/// A library on a clock set to `start`, with one deck.
fn library(start: &str) -> (Library, ManualClock, DeckId) {
    let (mut lib, clock) = device_at(at(start));
    let deck = lib.create_deck("Words", None).unwrap();
    (lib, clock, deck)
}

/// How long after a first answer of Easy its prompt falls due.
fn first_interval() -> i64 {
    let (mut lib, _) = device_at(at("2026-01-01T00:00:00Z"));
    let deck = lib.create_deck("Probe", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Basic, "Probe")).unwrap();
    lib.review(PromptRef { card: id, key: PromptKey::Front }, Grade::Easy, StudyMode::Flip, 5_000).unwrap();
    let s = lib.card(id).unwrap().unwrap().prompts[0].1;
    s.due_ms.unwrap() - s.last_review_ms.unwrap()
}

/// A card first answered Easy so that it falls due at `due`, the clock left
/// at the answer. Cards are made in time order.
fn due_at(lib: &mut Library, clock: &ManualClock, deck: DeckId, front: &str, due: i64) -> PromptRef {
    clock.set(due - first_interval());
    let prompt =
        PromptRef { card: lib.add_card(deck, card(CardKind::Basic, front)).unwrap(), key: PromptKey::Front };
    lib.review(prompt, Grade::Easy, StudyMode::Flip, 5_000).unwrap();
    let s = lib.card(prompt.card).unwrap().unwrap().prompts[0].1;
    assert_eq!(s.due_ms, Some(due), "{front} falls due when asked");
    prompt
}

fn holiday(lib: &mut Library, from: &str, to: &str) {
    lib.set_setting(Setting::Holidays, &format!(r#"[{{"from":"{from}","to":"{to}"}}]"#)).unwrap();
}

fn early_session(lib: &Library, day: Day) -> Vec<PromptRef> {
    let query = StudyQuery { scope: Scope::All, mode: StudyMode::Flip, day, cards: None, ask: Ask::Early };
    lib.study(&query, None, 50).unwrap().prompts.iter().map(|p| p.view.prompt).collect()
}

/// A holiday ending on the day Sydney's clocks go back (25 hours long):
/// what falls due in its last hour is studied early too, and nothing after.
#[test]
fn study_early_reaches_the_end_of_a_holiday_across_the_april_change() {
    let (mut lib, clock, deck) = library("2026-03-01T09:00:00+11:00");
    let last_hour = due_at(&mut lib, &clock, deck, "Last hour", at("2026-04-05T23:30:00+10:00"));
    due_at(&mut lib, &clock, deck, "After", at("2026-04-06T00:30:00+10:00"));
    holiday(&mut lib, "2026-04-04", "2026-04-05");
    clock.set(at("2026-04-03T09:00:00+11:00"));
    let today = sydney("2026-04-03T09:00:00+11:00");
    assert_eq!(lib.today(&today).unwrap().early, [last_hour]);
    assert_eq!(early_session(&lib, today), [last_hour]);
}

/// A holiday starting the day after Sydney's clocks go on (a 23-hour day):
/// what falls due in its first hour is studied early, and nothing before.
#[test]
fn study_early_starts_at_a_holidays_first_midnight_across_the_october_change() {
    let (mut lib, clock, deck) = library("2026-09-01T09:00:00+10:00");
    due_at(&mut lib, &clock, deck, "Before", at("2026-10-04T23:30:00+11:00"));
    let first_hour = due_at(&mut lib, &clock, deck, "First hour", at("2026-10-05T00:30:00+11:00"));
    holiday(&mut lib, "2026-10-05", "2026-10-06");
    lib.set_setting(Setting::DailyMinutes, "20").unwrap();
    clock.set(at("2026-10-03T09:00:00+10:00"));
    let today = sydney("2026-10-03T09:00:00+10:00");
    assert_eq!(lib.today(&today).unwrap().early, [first_hour]);
    assert_eq!(early_session(&lib, today), [first_hour]);
}

/// In an assessment's last days, a seen card is offered when its recall on
/// the date's own morning is under 0.95. Here the date follows Sydney's
/// 25-hour day, and the card's recall falls under 0.95 half an hour before
/// that morning: an hour early, it would still be over.
#[test]
fn the_last_days_read_recall_at_the_dates_own_midnight_across_a_change() {
    let (mut lib, clock, deck) = library("2026-03-01T09:00:00+11:00");
    let morning = at("2026-04-06T00:00:00+10:00");
    // How long after an Easy first answer recall reaches 0.95.
    let scheduler = Scheduler::new(DEFAULT_RETENTION).unwrap();
    let (mut probe, probe_clock) = device_at(at("2026-01-01T00:00:00Z"));
    let probe_deck = probe.create_deck("Probe", None).unwrap();
    let id = probe.add_card(probe_deck, card(CardKind::Basic, "Probe")).unwrap();
    probe.review(PromptRef { card: id, key: PromptKey::Front }, Grade::Easy, StudyMode::Flip, 5_000).unwrap();
    let memory = probe.card(id).unwrap().unwrap().prompts[0].1.memory.unwrap();
    let start = probe_clock.now_ms();
    let (mut low, mut high) = (start, start + 400 * 24 * HOUR_MS);
    while high - low > 1 {
        let mid = low + (high - low) / 2;
        if scheduler.recall(memory, start, mid) < 0.95 {
            high = mid;
        } else {
            low = mid;
        }
    }
    let to_95 = high - start;
    let answered = morning - HOUR_MS / 2 - to_95;
    clock.set(answered);
    let weak =
        PromptRef { card: lib.add_card(deck, card(CardKind::Basic, "Weak")).unwrap(), key: PromptKey::Front };
    lib.review(weak, Grade::Easy, StudyMode::Flip, 5_000).unwrap();
    let s = lib.card(weak.card).unwrap().unwrap().prompts[0].1;
    let recall = |t: i64| scheduler.recall(s.memory.unwrap(), s.last_review_ms.unwrap(), t);
    assert!(recall(morning) < 0.95 && recall(morning - HOUR_MS) >= 0.95, "the construction holds");
    lib.set_deck(deck, vec![DeckField::Assessments(vec!["2026-04-06".into()])]).unwrap();
    lib.set_setting(Setting::DailyMinutes, "30").unwrap();
    clock.set(at("2026-04-04T09:00:00+11:00"));
    let today = lib.today(&sydney("2026-04-04T09:00:00+11:00")).unwrap();
    assert!(answered < sydney("2026-04-04T09:00:00+11:00").start_ms() && s.due_ms.unwrap() > clock.now_ms());
    assert_eq!(today.offered, [weak], "likely forgotten by the date's morning");
}

/// A card added in the first hour of the first current day counts as
/// current, with Sydney's 25-hour day between: the cut is that day's own
/// midnight, not 7 times 24 hours back.
#[test]
fn the_current_cut_is_a_real_midnight_across_a_change() {
    let (mut lib, clock, deck) = library("2026-03-01T09:00:00+11:00");
    let older = due_at(&mut lib, &clock, deck, "Older", at("2026-03-31T09:00:00+11:00"));
    clock.set(at("2026-04-01T00:30:00+11:00"));
    let id = lib.add_card(deck, card(CardKind::Basic, "Current")).unwrap();
    let current = PromptRef { card: id, key: PromptKey::Front };
    clock.set(at("2026-04-01T08:00:00+11:00"));
    lib.review(current, Grade::Again, StudyMode::Flip, 5_000).unwrap();
    lib.set_setting(Setting::CurrentDays, "7").unwrap();
    lib.set_setting(Setting::DailyMinutes, "30").unwrap();
    clock.set(at("2026-04-08T09:00:00+10:00"));
    let today = lib.today(&sydney("2026-04-08T09:00:00+10:00")).unwrap();
    assert_eq!(today.offered, [current, older], "current first, though the older card is more overdue");
}

/// A card first answered on another device whose clock is a day fast is
/// begun on the day its answer is dated, tomorrow, and takes one of that
/// day's new-card slots, not one of today's as well.
#[test]
fn a_card_begun_on_a_clock_a_day_fast_takes_a_slot_on_its_own_day_only() {
    let now = "2026-04-05T20:00:00+10:00";
    let (mut lib, clock, deck) = library("2026-04-01T09:00:00+11:00");
    let ids =
        lib.add_cards(deck, (0..30).map(|i| card(CardKind::Basic, &format!("Q{i}"))).collect()).unwrap();
    clock.set(at(now));
    let (mut fast, _) = device_at(at(now) + 24 * HOUR_MS);
    send(&lib, &mut fast);
    fast.review(PromptRef { card: ids[0], key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 5_000)
        .unwrap();
    send(&fast, &mut lib);
    let today = sydney(now);
    let row = &lib.decks(&today).unwrap()[0];
    assert_eq!((row.new_left, row.started_cards, row.reviewed_today), (20, 0, 0), "today keeps its twenty");
    let flip = StudyQuery {
        scope: Scope::All,
        mode: StudyMode::Flip,
        day: today.clone(),
        cards: None,
        ask: Ask::Today,
    };
    assert_eq!(lib.study(&flip, None, 50).unwrap().total, Some(20));
    let offered = lib.today(&today).unwrap().offered;
    assert_eq!(offered.len(), 20);
    assert!(!offered.iter().any(|p| p.card == ids[0]));
    let tomorrow = Day::in_zone(SYDNEY, today.end_ms()).unwrap();
    let row = &lib.decks(&tomorrow).unwrap()[0];
    assert_eq!((row.new_left, row.reviewed_today), (19, 1), "tomorrow's slot");
}

/// Each call says its own zone, so a device flown from Sydney to New York
/// reads New York's day at once: an answer from Sydney's afternoon of
/// 6 April was New York's 5 April.
#[test]
fn a_device_that_changes_zone_reads_the_new_zones_day() {
    let (mut lib, clock, deck) = library("2026-04-06T09:00:00+10:00");
    let ids =
        lib.add_cards(deck, (0..25).map(|i| card(CardKind::Basic, &format!("Q{i}"))).collect()).unwrap();
    clock.set(at("2026-04-06T13:30:00+10:00"));
    lib.review(PromptRef { card: ids[0], key: PromptKey::Front }, Grade::Good, StudyMode::Flip, 5_000)
        .unwrap();
    let in_sydney = sydney("2026-04-06T13:30:00+10:00");
    let row = &lib.decks(&in_sydney).unwrap()[0];
    assert_eq!((row.reviewed_today, row.new_left), (1, 19));
    // Landed in New York the same afternoon, 6 April there too.
    clock.set(at("2026-04-06T14:30:00-04:00"));
    let in_new_york = Day::in_zone("America/New_York", clock.now_ms()).unwrap();
    assert_eq!(in_new_york.date().to_string(), "2026-04-06");
    let row = &lib.decks(&in_new_york).unwrap()[0];
    assert_eq!((row.reviewed_today, row.new_left), (0, 20), "Sydney's answer was New York's yesterday");
    assert_eq!(lib.today(&in_new_york).unwrap().used_ms, 0);
    let yesterday = Day::in_zone("America/New_York", in_new_york.start_ms() - 1).unwrap();
    assert_eq!(lib.today(&yesterday).unwrap().used_ms, 5_000);
}

/// Decision 104: a holiday's dates are calendar dates, read in the zone the
/// device is in now, like an all-day event. Set while in Sydney, 10 April
/// is a holiday on New York's 10 April, though Sydney's has already ended.
#[test]
fn a_holidays_dates_are_read_in_the_zone_the_device_is_in_now() {
    let (mut lib, clock, _) = library("2026-04-01T09:00:00+11:00");
    holiday(&mut lib, "2026-04-10", "2026-04-10");
    clock.set(at("2026-04-11T10:00:00+10:00"));
    let in_new_york = Day::in_zone("America/New_York", clock.now_ms()).unwrap();
    assert_eq!(in_new_york.date().to_string(), "2026-04-10");
    assert_eq!(lib.today(&in_new_york).unwrap().holiday_until, Some(in_new_york.local_day()));
    assert_eq!(lib.today(&sydney("2026-04-11T10:00:00+10:00")).unwrap().holiday_until, None);
}

/// Decision 104 for assessments: set while in Sydney, 13 April is three
/// days from New York's 10 April, so its new cards are still spread there;
/// from Sydney's 11 April it is two, the last days, with no spread.
#[test]
fn an_assessments_date_is_read_in_the_zone_the_device_is_in_now() {
    let (mut lib, clock, deck) = library("2026-04-01T09:00:00+11:00");
    lib.add_card(deck, card(CardKind::Basic, "New")).unwrap();
    lib.set_deck(deck, vec![DeckField::Assessments(vec!["2026-04-13".into()])]).unwrap();
    lib.set_setting(Setting::DailyMinutes, "30").unwrap();
    clock.set(at("2026-04-11T10:00:00+10:00"));
    let in_new_york = Day::in_zone("America/New_York", clock.now_ms()).unwrap();
    assert_eq!(lib.today(&in_new_york).unwrap().plans.len(), 1, "spread on New York's 10 April");
    assert_eq!(
        lib.today(&sydney("2026-04-11T10:00:00+10:00")).unwrap().plans,
        [],
        "Sydney's 11 April is in the last days"
    );
}
