// SPDX-License-Identifier: AGPL-3.0-or-later
//! Growth timing shared by the unit and integration tests.

use std::time::Duration;

/// The CPU time this thread has used: only its own running counts, though
/// a slower core still stretches it.
#[cfg(unix)]
pub fn cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(u64::try_from(t.tv_sec).unwrap_or(0), u32::try_from(t.tv_nsec).unwrap_or(0))
}

/// The time since the first call: where no thread clock is to hand, the
/// wall clock stands in.
#[cfg(not(unix))]
pub fn cpu() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// Assert `run` grows linearly from `small` to `large`, an input 8 times
/// its size: the large one takes under 12 times as long (8 when linear, 64
/// when quadratic). Each of 5 rounds times the small one, the large one
/// and the small one again, and compares the large with the slower small
/// beside it, so a move to a slower core between rounds can't skew one
/// size alone; the round with the lowest ratio counts. Time only what is
/// grown: checks on its output are linear too and would hide growth, so
/// the large run's output is returned to check untimed.
pub fn assert_grows_linearly<T>(small: &str, large: &str, run: impl Fn(&str) -> T) -> T {
    let time = |text: &str| {
        let start = cpu();
        let out = run(text);
        (cpu().saturating_sub(start), out)
    };
    let mut best = (f64::MAX, Duration::ZERO, Duration::ZERO);
    let mut out = None;
    for _ in 0..5 {
        let before = time(small).0;
        let (took, result) = time(large);
        let after = time(small).0;
        let small_took = before.max(after);
        let ratio = took.as_secs_f64() / small_took.as_secs_f64().max(1e-9);
        if ratio < best.0 {
            best = (ratio, small_took, took);
        }
        out = Some(result);
    }
    let (ratio, small_took, took) = best;
    assert!(ratio < 12.0, "{} bytes took {small_took:?}, {} took {took:?}", small.len(), large.len());
    out.expect("five rounds ran")
}

/// A stopwatch on this thread's time, for budgets: other tests running
/// beside it don't count against the work it times.
pub struct Stopwatch(Duration);

impl Stopwatch {
    /// Start timing.
    pub fn now() -> Self {
        Self(cpu())
    }

    /// The time since it started.
    pub fn elapsed(&self) -> Duration {
        cpu().saturating_sub(self.0)
    }
}
