// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings that sync: one value a name, the later change winning on every
//! device.

mod common;

use common::{HOUR_MS, T0, device_at, exchange};
use kata_core::CoreError;
use kata_core::clock::Hlc;
use kata_core::event::{Event, Op};
use kata_core::ids::{DeviceId, EventId};
use kata_core::settings::{Arrival, FinalCards, Holiday, Setting, Workload};
use kata_core::store::Library;

/// A change made by a device this test stands in for, as sync brings it.
fn from_elsewhere(name: &str, value: &str, wall_ms: i64) -> Event {
    let device = DeviceId::from_uuid(uuid::Uuid::from_u128(0xfeed));
    Event {
        id: EventId { device, seq: 1 },
        hlc: Hlc { wall_ms, counter: 0, device },
        op: Op::Setting { name: name.into(), value: value.into() },
    }
}

fn holiday(from: &str, to: &str) -> Holiday {
    Holiday { from: from.parse().unwrap(), to: to.parse().unwrap() }
}

#[test]
fn no_daily_time_means_no_limit() {
    let (mut lib, _) = device_at(T0);
    let workload = lib.workload().unwrap();
    assert_eq!(workload, Workload::default());
    assert_eq!(workload.daily_minutes, None, "no limit to begin with");
    lib.set_setting(Setting::DailyMinutes, "20").unwrap();
    assert_eq!(lib.workload().unwrap().daily_minutes, Some(20));
    lib.set_setting(Setting::DailyMinutes, "null").unwrap();
    assert_eq!(lib.workload().unwrap().daily_minutes, None, "taken off again");
}

#[test]
fn the_defaults_are_the_plans() {
    let w = Workload::default();
    assert_eq!(
        (w.new_per_day, w.early_days, w.current_share, w.current_days, w.near_days, w.final_days),
        (20, 2, 50, 14, 5, 2)
    );
    assert_eq!(w.final_cards, FinalCards::LikelyForget);
    assert!(w.easy_days.is_empty() && w.holidays.is_empty());
}

#[test]
fn values_are_kept_in_one_form() {
    let (mut lib, _) = device_at(T0);
    lib.set_setting(Setting::EasyDays, "[7, 6, 7]").unwrap();
    lib.set_setting(
        Setting::Holidays,
        r#"[{"from": "2027-01-10", "to": "2027-01-20"}, {"from": "2026-12-24", "to": "2026-12-26"}]"#,
    )
    .unwrap();
    let w = lib.workload().unwrap();
    assert_eq!(w.easy_days, [6, 7]);
    assert_eq!(w.holidays, [holiday("2026-12-24", "2026-12-26"), holiday("2027-01-10", "2027-01-20")]);
}

#[test]
fn the_later_setting_wins_on_every_device() {
    let (mut a, clock_a) = device_at(T0);
    let (mut b, clock_b) = device_at(T0);
    clock_a.advance(1_000);
    a.set_setting(Setting::DailyMinutes, "30").unwrap();
    clock_b.advance(2_000);
    b.set_setting(Setting::DailyMinutes, "15").unwrap();
    exchange(&mut a, &mut b);
    assert_eq!(a.workload().unwrap().daily_minutes, Some(15));
    assert_eq!(b.workload().unwrap().daily_minutes, Some(15));
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}

/// The phone sets its easy days offline; the Mac then sets the daily time.
/// The phone's change is older, yet it is the only change to its name.
#[test]
fn an_older_setting_that_arrives_late_still_counts() {
    let (mut mac, mac_clock) = device_at(T0);
    let (mut phone, phone_clock) = device_at(T0);
    phone_clock.set(T0 + HOUR_MS);
    phone.set_setting(Setting::EasyDays, "[6]").unwrap();
    mac_clock.set(T0 + 2 * HOUR_MS);
    mac.set_setting(Setting::DailyMinutes, "45").unwrap();
    exchange(&mut mac, &mut phone);
    let w = mac.workload().unwrap();
    assert_eq!((w.daily_minutes, w.easy_days.as_slice()), (Some(45), [6u8].as_slice()));
    assert_eq!(mac.snapshot().unwrap(), phone.snapshot().unwrap());
}

/// A change made on this device after seeing another's is ordered after
/// it, even when that one came from a clock so far ahead (over an hour)
/// that this device's clock doesn't follow it.
#[test]
fn a_change_after_seeing_one_wins_whatever_the_clock() {
    let (mut a, _) = device_at(T0 + 2 * HOUR_MS);
    let (mut b, _) = device_at(T0);
    a.set_setting(Setting::DailyMinutes, "30").unwrap();
    exchange(&mut a, &mut b);
    b.set_setting(Setting::DailyMinutes, "10").unwrap();
    exchange(&mut a, &mut b);
    assert_eq!(a.workload().unwrap().daily_minutes, Some(10));
}

#[test]
fn an_unknown_setting_is_kept_and_ignored() {
    let (mut lib, _) = device_at(T0);
    lib.apply_remote(&[from_elsewhere("from_a_newer_kata", r#"{"any": "thing"}"#, T0)]).unwrap();
    assert_eq!(lib.workload().unwrap(), Workload::default());
    let before = lib.snapshot().unwrap();
    let kept = before.tables.iter().find(|t| t.name == "settings").unwrap();
    assert_eq!(kept.rows.len(), 1, "kept, for a newer Kata on this file");
    lib.rebuild_projection().unwrap();
    assert_eq!(lib.snapshot().unwrap(), before);
}

#[test]
fn a_bad_value_is_refused_here_and_ignored_from_sync() {
    let (mut lib, _) = device_at(T0);
    let refused = [
        (Setting::DailyMinutes, "7"),
        (Setting::DailyMinutes, "\"20\""),
        (Setting::DailyMinutes, "20.0"),
        (Setting::EasyDays, "[0]"),
        (Setting::EasyDays, "[8]"),
        (Setting::EasyDays, "6"),
        (Setting::Holidays, r#"[{"from": "2027-01-20", "to": "2027-01-10"}]"#),
        (Setting::Holidays, r#"[{"from": "2027-02-30", "to": "2027-03-01"}]"#),
        (Setting::Holidays, r#"[{"from": "2027-01-10"}]"#),
        (Setting::Holidays, r#"[{"from": "2027-01-10", "to": "2027-01-10", "why": "x"}]"#),
        (Setting::NewPerDay, "-1"),
        (Setting::CurrentShare, "101"),
        (Setting::CurrentDays, "0"),
        (Setting::DailyMinutes, ""),
        (Setting::DailyMinutes, "20 20"),
    ];
    for (setting, value) in refused {
        let outcome = lib.set_setting(setting, value);
        assert!(matches!(outcome, Err(CoreError::InvalidInput(_))), "{setting:?} {value:?}: {outcome:?}");
    }
    assert_eq!(lib.workload().unwrap(), Workload::default(), "nothing written");
    // The same from another device is stored, and reads as the default.
    lib.apply_remote(&[from_elsewhere("daily_minutes", "\"lots\"", T0 + 1)]).unwrap();
    assert_eq!(lib.workload().unwrap().daily_minutes, None);
}

#[test]
fn setting_the_same_value_writes_nothing() {
    let (mut lib, _) = device_at(T0);
    lib.set_setting(Setting::EasyDays, "[6, 7]").unwrap();
    let before = lib.snapshot().unwrap();
    lib.set_setting(Setting::EasyDays, "[7,6]").unwrap();
    assert_eq!(lib.snapshot().unwrap(), before);
}

#[test]
fn every_setting_has_its_name() {
    for setting in Setting::ALL {
        assert_eq!(setting.name().parse::<Setting>().unwrap(), setting);
    }
    let names: Vec<_> = Setting::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(
        names,
        [
            "daily_minutes",
            "easy_days",
            "holidays",
            "new_per_day",
            "early_days",
            "current_share",
            "current_days",
            "near_days",
            "final_days",
            "final_cards",
            "assistant_cards",
            "tool_cards"
        ]
    );
}

#[test]
fn a_library_reopened_keeps_its_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    {
        let mut lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
        lib.set_setting(Setting::NearDays, "7").unwrap();
    }
    let lib = Library::open(&path, Box::new(kata_core::clock::ManualClock::new(T0))).unwrap();
    assert_eq!(lib.workload().unwrap().near_days, 7);
}

#[test]
fn the_last_days_settings_take_their_values_only() {
    let (mut lib, _) = device_at(T0);
    lib.set_setting(Setting::FinalCards, r#""every_card""#).unwrap();
    lib.set_setting(Setting::FinalDays, "14").unwrap();
    let w = lib.workload().unwrap();
    assert_eq!((w.final_cards, w.final_days), (FinalCards::EveryCard, 14));
    for (setting, value) in [
        (Setting::FinalCards, r#""all""#),
        (Setting::FinalCards, "1"),
        (Setting::FinalDays, "15"),
        (Setting::FinalDays, "-1"),
    ] {
        assert!(lib.set_setting(setting, value).is_err(), "{value} refused");
    }
    lib.set_setting(Setting::FinalCards, r#""likely_forget""#).unwrap();
    assert_eq!(lib.workload().unwrap().final_cards, FinalCards::LikelyForget);
}

#[test]
fn cards_from_assistants_arrive_as_drafts_and_from_tools_straight_in() {
    let (mut lib, _) = device_at(T0);
    let w = lib.workload().unwrap();
    assert_eq!((w.assistant_cards, w.tool_cards), (Arrival::Drafts, Arrival::Straight));
    lib.set_setting(Setting::AssistantCards, r#""straight""#).unwrap();
    lib.set_setting(Setting::ToolCards, r#""drafts""#).unwrap();
    let w = lib.workload().unwrap();
    assert_eq!((w.assistant_cards, w.tool_cards), (Arrival::Straight, Arrival::Drafts));
    for value in [r#""draft""#, "true", "1"] {
        assert!(lib.set_setting(Setting::ToolCards, value).is_err(), "{value} refused");
    }
}

/// One device's change to the rewinds done, by its number.
fn rewinds_from(device: u128, value: &str, wall_ms: i64) -> Event {
    let device = DeviceId::from_uuid(uuid::Uuid::from_u128(device));
    Event {
        id: EventId { device, seq: 1 },
        hlc: Hlc { wall_ms, counter: 0, device },
        op: Op::Setting { name: kata_core::store::REWINDS.into(), value: value.into() },
    }
}

/// A list of rewinds that doesn't read (a newer Kata's) between two that
/// do: every device keeps the same rewinds, whatever order they arrive in.
#[test]
fn rewinds_with_one_that_doesnt_read_end_the_same_in_any_order() {
    let record = |first: &str| format!(r#"[{{"point":"00","first_change":"{first}","at_ms":0}}]"#);
    let a = rewinds_from(0xa, &record("0a"), T0);
    let newer = rewinds_from(0xb, r#"{"any": "thing"}"#, T0 + HOUR_MS);
    let c = rewinds_from(0xc, &record("0c"), T0 + 2 * HOUR_MS);
    let (mut in_order, _) = device_at(T0);
    for event in [&a, &newer, &c] {
        in_order.apply_remote(std::slice::from_ref(event)).unwrap();
    }
    let (mut newer_last, _) = device_at(T0);
    for event in [&a, &c, &newer] {
        newer_last.apply_remote(std::slice::from_ref(event)).unwrap();
    }
    assert_eq!(newer_last.rewinds().unwrap(), in_order.rewinds().unwrap());
}
