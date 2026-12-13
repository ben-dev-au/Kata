// SPDX-License-Identifier: AGPL-3.0-or-later
//! A year is quick enough to run on every change. Its own test binary, so
//! cargo runs it after `sim.rs`'s threads are done, not alongside them.

use std::time::Duration;

use kata_sim::run;
use kata_sim::scenario;

/// This thread's CPU time, where the system keeps it; the wall clock
/// elsewhere.
fn cpu_time() -> Duration {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd", target_vendor = "apple"))]
    {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Duration::new(u64::try_from(t.tv_sec).unwrap(), u32::try_from(t.tv_nsec).unwrap())
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_vendor = "apple"
    )))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed()
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timed in release only")]
fn a_year_runs_in_under_10_seconds() {
    let start = cpu_time();
    let outcome = run(&scenario::steady(), 1);
    let took = cpu_time().saturating_sub(start);
    assert_eq!(outcome.per_day.len(), 365);
    assert!(took < Duration::from_secs(10), "{took:?}");
}
