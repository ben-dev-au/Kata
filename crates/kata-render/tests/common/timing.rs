// SPDX-License-Identifier: AGPL-3.0-or-later
//! Growth timing shared by the unit and integration tests.

use std::time::Duration;

/// Whether this target has a clock of the time one thread has run.
macro_rules! thread_clock {
    ($($item:item)*) => {$(
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd", target_vendor = "apple"))]
        $item
    )*};
}

/// The same, for the targets without one.
macro_rules! no_thread_clock {
    ($($item:item)*) => {$(
        #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "freebsd", target_vendor = "apple")))]
        $item
    )*};
}

thread_clock! {
/// The time this thread has run: only its own running counts, though a
/// slower core still stretches it.
pub fn thread_time() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    Duration::new(u64::try_from(t.tv_sec).unwrap_or(0), u32::try_from(t.tv_nsec).unwrap_or(0))
}
}

no_thread_clock! {
/// The time since the first call: where no thread clock is to hand, the
/// wall clock stands in, and other work running beside counts too.
pub fn thread_time() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}
}

/// Assert `run` grows linearly from `small` to `large`, an input 8 times
/// its size: the large one takes under 12 times as long (8 when linear, 64
/// when quadratic). Each of 5 rounds times the small one, the large one
/// and the small one again, and compares the large with the slower small
/// beside it, so a move to a slower core between rounds can't skew one
/// size alone; the round with the lowest ratio counts. Both sizes run once
/// untimed first, so cold caches slow no timed run, and a round whose two
/// small runs differ by more than half (it changed core) counts only if
/// every round did: a slow small would hide growth. Time only what is
/// grown: checks on its output are linear too and would hide growth, so
/// the large run's output is returned to check untimed.
pub fn assert_grows_linearly<T>(small: &str, large: &str, run: impl Fn(&str) -> T) -> T {
    let time = |text: &str| {
        let start = thread_time();
        let out = run(text);
        (thread_time().saturating_sub(start), out)
    };
    drop(run(small));
    drop(run(large));
    // The lowest ratio of the steady rounds, then of all.
    let mut best = [(f64::MAX, Duration::ZERO, Duration::ZERO); 2];
    let mut out = None;
    for _ in 0..5 {
        let before = time(small).0;
        let (took, result) = time(large);
        let after = time(small).0;
        let small_took = before.max(after);
        let steady = small_took.as_secs_f64() <= 1.5 * before.min(after).as_secs_f64();
        let ratio = took.as_secs_f64() / small_took.as_secs_f64().max(1e-9);
        for (kind, counts) in best.iter_mut().zip([steady, true]) {
            if counts && ratio < kind.0 {
                *kind = (ratio, small_took, took);
            }
        }
        out = Some(result);
    }
    let best = if best[0].0 < f64::MAX { best[0] } else { best[1] };
    let (ratio, small_took, took) = best;
    assert!(ratio < 12.0, "{} bytes took {small_took:?}, {} took {took:?}", small.len(), large.len());
    out.expect("five rounds ran")
}

/// A stopwatch on this thread's time, for budgets: where the target has a
/// thread clock, other tests running beside it don't count against the
/// work it times.
pub struct Stopwatch(Duration);

impl Stopwatch {
    /// Start timing.
    pub fn now() -> Self {
        Self(thread_time())
    }

    /// The time since it started.
    pub fn elapsed(&self) -> Duration {
        thread_time().saturating_sub(self.0)
    }
}
