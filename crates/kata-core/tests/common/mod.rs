// SPDX-License-Identifier: AGPL-3.0-or-later
//! Helpers shared by the integration tests.
#![allow(dead_code, reason = "each test file uses a different subset")]

use kata_core::clock::ManualClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{ApplyReport, Library};

pub const T0: i64 = 1_764_800_000_000;
pub const HOUR_MS: i64 = 3_600_000;

/// A library on a clock the test controls.
pub fn device_at(ms: i64) -> (Library, ManualClock) {
    let clock = ManualClock::new(ms);
    (Library::open_in_memory(Box::new(clock.clone())).unwrap(), clock)
}

pub fn card(kind: CardKind, front: &str) -> NewCard {
    NewCard { kind, front: front.into(), back: "A".into(), extra: String::new(), tags: vec![] }
}

/// Sends `from` everything `to` hasn't seen.
pub fn send(from: &Library, to: &mut Library) -> ApplyReport {
    to.apply_remote(&from.events_since(&to.version_vector().unwrap()).unwrap()).unwrap()
}

/// Both devices send each other what the other hasn't seen.
pub fn exchange(a: &mut Library, b: &mut Library) {
    let to_b = a.events_since(&b.version_vector().unwrap()).unwrap();
    let to_a = b.events_since(&a.version_vector().unwrap()).unwrap();
    a.apply_remote(&to_a).unwrap();
    b.apply_remote(&to_b).unwrap();
}
