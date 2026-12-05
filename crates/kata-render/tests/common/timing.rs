// SPDX-License-Identifier: AGPL-3.0-or-later
//! Growth timing shared by the unit and integration tests.

use std::time::Duration;

/// Whether this target has a clock of the time one thread has run. The
/// same list of targets is in both macros here and in the crate's
/// `Cargo.toml`, which pulls in the clock: change all three together.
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
/// wall clock stands in, and other work running beside counts too. (On
/// `wasm32-unknown-unknown` it has no clock at all, so these tests don't
/// run there.)
pub fn thread_time() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}
}

/// Assert `run` grows linearly from `small` to `large`, an input 8 times
/// its size: the large one takes under 12 times as long (8 when linear, 64
/// when quadratic). Each round times the small one, the large one and the
/// small one again, and compares the large with the slower small beside
/// it, so a move to a slower core between rounds can't skew one size
/// alone; the round with the lowest ratio counts. Both sizes run once
/// untimed first, so cold caches slow no timed run. A round whose two
/// small runs differ by more than half (a change of core or clock speed,
/// say) is unsteady: a slow small would hide growth, so rounds go on, 5 at
/// least and 15 at most, until one is steady, and only steady ones count
/// unless none is. A quadratic part is caught once it takes about a
/// fourteenth of the small run's time: with x its time over the linear
/// part's, (8 + 64x) / (1 + x) passes 12 at x = 1/13, a fourteenth of the
/// whole; less passes. Fixed costs count as linear here, so they raise the
/// floor: time a shape larger where they are a big share. Time only what is grown: checks on its output
/// are linear too and would hide growth, so the large run's output is
/// returned to check untimed.
pub fn assert_grows_linearly<T>(small: &str, large: &str, run: impl Fn(&str) -> T) -> T {
    let (s, l) = (small.len().max(1), large.len());
    assert!(l * 2 >= s * 15 && l * 2 <= s * 17, "the inputs are {s} and {l} bytes: not 7.5 to 8.5 times");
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
    for round in 0..15 {
        if round >= 5 && best[0].0 < f64::MAX {
            break;
        }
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
    let steady = best[0].0 < f64::MAX;
    let (ratio, small_took, took) = if steady { best[0] } else { best[1] };
    let note = if steady { "" } else { " (no round was steady)" };
    assert!(ratio < 12.0, "{} bytes took {small_took:?}, {} took {took:?}{note}", small.len(), large.len());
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
