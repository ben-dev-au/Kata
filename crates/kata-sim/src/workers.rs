// SPDX-License-Identifier: AGPL-3.0-or-later
//! Many runs spread over a few threads, so a long measurement leaves the
//! machine usable while it runs.
//!
//! Every call in one process shares the same limit: the test harness runs
//! tests side by side, and each test's own workers would otherwise add up to
//! many times the cores there are. The limit is half the cores the machine
//! reports, or `KATA_SIM_THREADS` when set.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

/// How many runs go at once, across every call in this process.
#[must_use]
pub fn limit() -> usize {
    static LIMIT: OnceLock<usize> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let set = std::env::var("KATA_SIM_THREADS").ok().and_then(|v| v.parse::<usize>().ok());
        let half = std::thread::available_parallelism().map_or(2, |n| n.get() / 2);
        set.unwrap_or(half).max(1)
    })
}

/// The runs going now, and a wait for one to finish.
fn slots() -> &'static (Mutex<usize>, Condvar) {
    static SLOTS: OnceLock<(Mutex<usize>, Condvar)> = OnceLock::new();
    SLOTS.get_or_init(|| (Mutex::new(0), Condvar::new()))
}

/// Holds one of the shared places while a run goes, and gives it back
/// however the run ends.
struct Slot;

impl Slot {
    fn take() -> Self {
        let (going, freed) = slots();
        let mut going = going.lock().expect("no run panics holding it");
        while *going >= limit() {
            going = freed.wait(going).expect("no run panics holding it");
        }
        *going += 1;
        Self
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let (going, freed) = slots();
        if let Ok(mut going) = going.lock() {
            *going -= 1;
        }
        freed.notify_one();
    }
}

/// `run(0)` to `run(count - 1)`, at most [`limit`] at once across the
/// process, in the order of `n` whatever order they finish in.
///
/// # Panics
///
/// When a run panics: the panic is carried to the caller, as a test's
/// failing assertion should be.
pub fn each<R: Send>(count: u32, run: impl Fn(u32) -> R + Sync) -> Vec<R> {
    let next = AtomicU32::new(0);
    let done = Mutex::new(Vec::with_capacity(count as usize));
    let threads = limit().min(count as usize);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= count {
                        break;
                    }
                    let slot = Slot::take();
                    let r = run(n);
                    drop(slot);
                    done.lock().expect("no run panics holding it").push((n, r));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no run panicked holding it");
    done.sort_unstable_by_key(|&(n, _)| n);
    done.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_run_comes_back_in_order() {
        assert_eq!(each(50, |n| n * 2), (0..50).map(|n| n * 2).collect::<Vec<_>>());
    }

    /// Two calls at once, as two tests side by side, each with as many runs
    /// as the limit. Each run waits until more than the limit are going, or
    /// 50 ms: a wait that only decides how surely a broken limit is seen;
    /// with the limit kept, the count can never pass it.
    #[test]
    fn calls_side_by_side_share_one_limit() {
        let going = AtomicU32::new(0);
        let most = AtomicU32::new(0);
        let limit = u32::try_from(limit()).expect("a few cores");
        let run = |_| {
            let now = going.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            let until = std::time::Instant::now() + std::time::Duration::from_millis(50);
            while going.load(Ordering::SeqCst) <= limit && std::time::Instant::now() < until {
                std::thread::yield_now();
            }
            going.fetch_sub(1, Ordering::SeqCst);
        };
        std::thread::scope(|s| {
            s.spawn(|| each(limit, run));
            s.spawn(|| each(limit, run));
        });
        assert!(most.load(Ordering::SeqCst) <= limit, "{} going at once", most.load(Ordering::SeqCst));
    }
}
