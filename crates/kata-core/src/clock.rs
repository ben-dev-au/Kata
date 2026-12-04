// SPDX-License-Identifier: AGPL-3.0-or-later
//! Wall clocks and the hybrid logical clock that orders every change.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde::{Deserialize, Serialize};

use crate::ids::DeviceId;

/// Milliseconds since the Unix epoch, UTC. Injected so tests control time.
pub trait WallClock: Send {
    fn now_ms(&self) -> i64;
}

/// The operating system's clock. Not available on the web, where the host page
/// supplies its own [`WallClock`].
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

#[cfg(not(target_arch = "wasm32"))]
impl WallClock for SystemClock {
    fn now_ms(&self) -> i64 {
        let since_epoch =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX)
    }
}

/// A clock moved by hand. Clones share the same time.
#[derive(Clone, Debug)]
pub struct ManualClock(Arc<AtomicI64>);

impl ManualClock {
    #[must_use]
    pub fn new(ms: i64) -> Self {
        Self(Arc::new(AtomicI64::new(ms)))
    }

    pub fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::SeqCst);
    }

    pub fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl WallClock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// A hybrid logical clock reading. Orders by wall time, then counter, then
/// device, so every pair of readings from different devices compares unequal.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hlc {
    pub wall_ms: i64,
    pub counter: u32,
    pub device: DeviceId,
}

/// How far ahead of this device's wall clock an observed reading may be and
/// still be followed: one hour.
pub const MAX_DRIFT_MS: i64 = 3_600_000;

/// Issues increasing [`Hlc`] readings for one device, even when its wall clock
/// jumps backwards, and stays ahead of every reading it has observed.
#[derive(Clone, Debug)]
pub struct HlcClock {
    device: DeviceId,
    last: Option<Hlc>,
}

impl HlcClock {
    #[must_use]
    pub fn new(device: DeviceId, last: Option<Hlc>) -> Self {
        Self { device, last }
    }

    /// The next reading: physical time when it has moved past the last reading,
    /// otherwise the last wall time with the counter raised.
    pub fn tick(&mut self, physical_ms: i64) -> Hlc {
        let (wall_ms, counter) = match self.last {
            Some(last) if physical_ms <= last.wall_ms => match last.counter.checked_add(1) {
                Some(counter) => (last.wall_ms, counter),
                // At the largest possible reading the clock holds still rather
                // than wrap. Bounded `observe` keeps real clocks far from it.
                None => last.wall_ms.checked_add(1).map_or((last.wall_ms, last.counter), |wall| (wall, 0)),
            },
            _ => (physical_ms, 0),
        };
        let next = Hlc { wall_ms, counter, device: self.device };
        self.last = Some(next);
        next
    }

    /// Takes in a reading from another device, so the next tick is later than it.
    /// A reading more than [`MAX_DRIFT_MS`] ahead of `physical_ms` is ignored,
    /// so one device with a badly wrong clock can't drag every clock forward.
    pub fn observe(&mut self, remote: Hlc, physical_ms: i64) {
        if remote.wall_ms <= physical_ms.saturating_add(MAX_DRIFT_MS) {
            self.follow(remote);
        }
    }

    /// A reading for a change made on top of `latest` (the changed entity's
    /// latest reading): the next tick, or if that isn't later, a reading just
    /// after `latest`. So a change is never lost to what it was made on top
    /// of, even on a slow device. The clock itself follows that reading only
    /// within [`MAX_DRIFT_MS`], as [`Self::observe`] does, so a fast device's
    /// reading on one entity doesn't carry this device's other changes ahead.
    pub fn tick_after(&mut self, latest: Hlc, physical_ms: i64) -> Hlc {
        let next = self.tick(physical_ms);
        if next > latest {
            return next;
        }
        let (wall_ms, counter) = match latest.counter.checked_add(1) {
            Some(counter) => (latest.wall_ms, counter),
            None => latest.wall_ms.checked_add(1).map_or((latest.wall_ms, latest.counter), |wall| (wall, 0)),
        };
        let reading = Hlc { wall_ms, counter, device: self.device };
        self.observe(reading, physical_ms);
        reading
    }

    fn follow(&mut self, reading: Hlc) {
        let ahead =
            self.last.is_none_or(|last| (reading.wall_ms, reading.counter) > (last.wall_ms, last.counter));
        if ahead {
            self.last = Some(Hlc { device: self.device, ..reading });
        }
    }

    #[must_use]
    pub fn last(&self) -> Option<Hlc> {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::DeviceId;

    fn device(n: u128) -> DeviceId {
        DeviceId::from_uuid(uuid::Uuid::from_u128(n))
    }

    #[test]
    fn tick_after_passes_a_reading_far_ahead_without_following_it() {
        let mut clock = HlcClock::new(device(1), None);
        let far = Hlc { wall_ms: 10 * MAX_DRIFT_MS, counter: 4, device: device(2) };
        let after = clock.tick_after(far, 1_000);
        assert!(after > far);
        assert_eq!((after.wall_ms, after.counter, after.device), (far.wall_ms, 5, device(1)));
        assert_eq!(clock.tick(2_000).wall_ms, 2_000, "the clock itself stays put");
    }

    #[test]
    fn tick_after_follows_a_reading_within_drift() {
        let mut clock = HlcClock::new(device(1), None);
        let near = Hlc { wall_ms: 5_000, counter: 0, device: device(2) };
        let after = clock.tick_after(near, 1_000);
        assert_eq!((after.wall_ms, after.counter), (5_000, 1));
        assert!(clock.tick(2_000) > after);
    }

    #[test]
    fn tick_is_monotonic_when_wall_clock_goes_backwards() {
        let mut clock = HlcClock::new(device(1), None);
        let first = clock.tick(1_000);
        let second = clock.tick(500);
        assert!(second > first);
        assert_eq!(second.wall_ms, 1_000);
        assert_eq!(second.counter, 1);
    }

    #[test]
    fn tick_uses_physical_time_when_it_moves_forward() {
        let mut clock = HlcClock::new(device(1), None);
        clock.tick(1_000);
        let next = clock.tick(2_000);
        assert_eq!((next.wall_ms, next.counter), (2_000, 0));
    }

    #[test]
    fn tick_after_observe_exceeds_remote() {
        let mut clock = HlcClock::new(device(1), None);
        let remote = Hlc { wall_ms: 5_000, counter: 3, device: device(2) };
        clock.observe(remote, 1_000);
        let next = clock.tick(1_000);
        assert!(next > remote);
        assert_eq!((next.wall_ms, next.counter), (5_000, 4));
    }

    #[test]
    fn observe_never_moves_backwards() {
        let mut clock = HlcClock::new(device(1), None);
        let mine = clock.tick(9_000);
        clock.observe(Hlc { wall_ms: 1_000, counter: 0, device: device(2) }, 9_000);
        assert!(clock.tick(0) > mine);
    }

    #[test]
    fn ties_break_by_device() {
        let a = Hlc { wall_ms: 7, counter: 2, device: device(1) };
        let b = Hlc { wall_ms: 7, counter: 2, device: device(2) };
        assert_ne!(a, b);
        assert!(a < b);
        assert!(b > a);
    }

    #[test]
    fn counter_overflow_moves_wall_forward() {
        let last = Hlc { wall_ms: 10, counter: u32::MAX, device: device(1) };
        let mut clock = HlcClock::new(device(1), Some(last));
        let next = clock.tick(10);
        assert_eq!((next.wall_ms, next.counter), (11, 0));
        assert!(next > last);
    }

    #[test]
    fn restored_clock_continues_after_last() {
        let last = Hlc { wall_ms: 50_000, counter: 0, device: device(1) };
        let mut clock = HlcClock::new(device(1), Some(last));
        let next = clock.tick(10);
        assert!(next > last);
        assert_eq!(clock.last(), Some(next));
    }

    #[test]
    fn reading_far_ahead_is_not_followed() {
        let now = 1_764_800_000_000;
        let mut clock = HlcClock::new(device(1), None);
        clock.observe(Hlc { wall_ms: now + MAX_DRIFT_MS + 1, counter: 0, device: device(2) }, now);
        assert_eq!(clock.tick(now), Hlc { wall_ms: now, counter: 0, device: device(1) });
        let extreme = Hlc { wall_ms: i64::MAX, counter: u32::MAX, device: device(2) };
        clock.observe(extreme, now);
        assert_eq!(clock.tick(now).wall_ms, now);
    }

    #[test]
    fn reading_within_drift_is_followed() {
        let now = 1_764_800_000_000;
        let mut clock = HlcClock::new(device(1), None);
        let remote = Hlc { wall_ms: now + MAX_DRIFT_MS, counter: 4, device: device(2) };
        clock.observe(remote, now);
        assert!(clock.tick(now) > remote);
    }

    #[test]
    fn tick_at_the_largest_reading_does_not_panic() {
        let top = Hlc { wall_ms: i64::MAX, counter: u32::MAX, device: device(1) };
        let mut clock = HlcClock::new(device(1), Some(top));
        assert!(clock.tick(0) >= top);
    }

    #[test]
    fn hlc_serde_round_trip() {
        let hlc = Hlc { wall_ms: 1_733_000_000_000, counter: 4, device: device(9) };
        let json = serde_json::to_string(&hlc).unwrap();
        assert_eq!(serde_json::from_str::<Hlc>(&json).unwrap(), hlc);
    }

    #[test]
    fn manual_clock_advances() {
        let clock = ManualClock::new(1_000);
        let shared = clock.clone();
        clock.advance(500);
        assert_eq!(shared.now_ms(), 1_500);
        shared.set(42);
        assert_eq!(clock.now_ms(), 42);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn system_clock_is_after_2025() {
        assert!(SystemClock.now_ms() > 1_735_689_600_000);
    }
}
