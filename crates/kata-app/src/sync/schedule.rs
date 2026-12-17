// SPDX-License-Identifier: AGPL-3.0-or-later
//! When sync runs a round (decisions 73 and 93): 2 s after the last of a
//! run of writes, soon after the folder changes, at once on opening and on
//! focus, and a safety round every 60 s. On a device that can't watch its
//! folder, every 5 s while Kata is in front instead. Times are milliseconds
//! on any steady clock, so tests drive it by hand.

/// The waits a schedule keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Quiet after the last write before its round.
    pub quiet_ms: i64,
    /// From a change in the folder to its round, so a burst of files (a
    /// segment, then its neighbours) is taken in one round.
    pub settle_ms: i64,
    /// The longest between rounds, whatever happens.
    pub safety_ms: i64,
    /// Between rounds while in front, on a device that can't watch.
    pub poll_ms: Option<i64>,
}

impl Timing {
    /// The Mac, which watches its folder.
    pub const WATCHING: Timing = Timing { quiet_ms: 2_000, settle_ms: 250, safety_ms: 60_000, poll_ms: None };
    /// A device that checks instead of watching.
    pub const POLLING: Timing = Timing { poll_ms: Some(5_000), ..Timing::WATCHING };
}

/// Something that may call for a round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nudge {
    /// The library was written here.
    Wrote,
    /// A file in the folder changed.
    FolderChanged,
    /// Kata came to the front.
    Focus,
    /// The person asked ("Sync now"), or Kata is going to the background.
    Now,
}

/// The rounds owed, by when.
#[derive(Debug, Clone)]
pub struct Schedule {
    timing: Timing,
    in_front: bool,
    /// The last write's time, while its round is owed.
    wrote: Option<i64>,
    /// The first folder change's time, while its round is owed.
    changed: Option<i64>,
    /// When a round was asked for at once, while it is owed.
    asked: Option<i64>,
    /// When the last round started.
    last: i64,
}

impl Schedule {
    /// A schedule that owes a round at once: the one on opening. An app
    /// just opened counts as in front.
    #[must_use]
    pub fn new(timing: Timing, now_ms: i64) -> Self {
        Schedule { timing, in_front: true, wrote: None, changed: None, asked: Some(now_ms), last: now_ms }
    }

    /// Take note of `nudge` at `now_ms`.
    pub fn nudge(&mut self, nudge: Nudge, now_ms: i64) {
        match nudge {
            // Each write starts the quiet again.
            Nudge::Wrote => self.wrote = Some(now_ms),
            // The first change of a burst sets its round.
            Nudge::FolderChanged => {
                self.changed.get_or_insert(now_ms);
            }
            Nudge::Focus | Nudge::Now => {
                self.asked.get_or_insert(now_ms);
            }
        }
    }

    /// Whether Kata is in front (polling runs only then).
    pub fn set_in_front(&mut self, in_front: bool, now_ms: i64) {
        // Going to the back, a write still owed goes at once: the system
        // may stop the app before its quiet passes.
        if self.in_front && !in_front && self.wrote.is_some() {
            self.asked = Some(self.asked.map_or(now_ms, |a| a.min(now_ms)));
        }
        self.in_front = in_front;
    }

    /// When the next round is owed: now or earlier means at once.
    #[must_use]
    pub fn next_ms(&self) -> i64 {
        let t = self.timing;
        let poll = self.timing.poll_ms.filter(|_| self.in_front).map(|p| self.last.saturating_add(p));
        [
            self.asked,
            self.wrote.map(|w| w.saturating_add(t.quiet_ms)),
            self.changed.map(|c| c.saturating_add(t.settle_ms)),
            poll,
            Some(self.last.saturating_add(t.safety_ms)),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(self.last)
    }

    /// Whether a write is still waiting for its round.
    #[must_use]
    pub const fn owes_write(&self) -> bool {
        self.wrote.is_some()
    }

    /// Whether a round is owed at `now_ms`.
    #[must_use]
    pub fn due(&self, now_ms: i64) -> bool {
        self.next_ms() <= now_ms
    }

    /// A round that started at `started_ms` has finished. What happened
    /// during it is still owed: a write it may have missed gets its own.
    pub fn ran(&mut self, started_ms: i64) {
        let after = |t: Option<i64>| t.filter(|&t| t > started_ms);
        self.wrote = after(self.wrote);
        self.changed = after(self.changed);
        self.asked = after(self.asked);
        self.last = started_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_000_000;

    /// The times rounds start, from `start` to `end`, running each at once.
    fn rounds(
        schedule: &mut Schedule,
        start: i64,
        end: i64,
        mut at: impl FnMut(&mut Schedule, i64),
    ) -> Vec<i64> {
        let mut ran = Vec::new();
        for now in start..=end {
            at(schedule, now);
            if schedule.due(now) {
                schedule.ran(now);
                ran.push(now - start);
            }
        }
        ran
    }

    #[test]
    fn a_round_runs_on_opening() {
        let schedule = Schedule::new(Timing::WATCHING, T0);
        assert!(schedule.due(T0));
    }

    #[test]
    fn a_write_syncs_after_two_quiet_seconds() {
        let mut s = Schedule::new(Timing::WATCHING, T0);
        s.ran(T0);
        // Three writes a second apart: one round, 2 s after the last.
        let ran = rounds(&mut s, T0, T0 + 10_000, |s, now| {
            if [T0 + 1_000, T0 + 2_000, T0 + 3_000].contains(&now) {
                s.nudge(Nudge::Wrote, now);
            }
        });
        assert_eq!(ran, vec![5_000]);
    }

    #[test]
    fn a_change_in_the_folder_starts_a_round() {
        let mut s = Schedule::new(Timing::WATCHING, T0);
        s.ran(T0);
        // A burst of files is one round, soon after the first.
        let ran = rounds(&mut s, T0, T0 + 5_000, |s, now| {
            if (T0 + 1_000..T0 + 1_200).contains(&now) && now % 50 == 0 {
                s.nudge(Nudge::FolderChanged, now);
            }
        });
        assert_eq!(ran, vec![1_250]);
    }

    #[test]
    fn a_safety_round_runs_every_60_seconds() {
        let mut s = Schedule::new(Timing::WATCHING, T0);
        s.ran(T0);
        let ran = rounds(&mut s, T0, T0 + 130_000, |_, _| {});
        assert_eq!(ran, vec![60_000, 120_000]);
    }

    #[test]
    fn nothing_runs_while_nothing_changes() {
        let mut s = Schedule::new(Timing::WATCHING, T0);
        s.ran(T0);
        assert_eq!(s.next_ms(), T0 + 60_000);
        assert!(!s.due(T0 + 59_999));
    }

    #[test]
    fn a_round_runs_on_focus() {
        let mut s = Schedule::new(Timing::WATCHING, T0);
        s.ran(T0);
        s.nudge(Nudge::Focus, T0 + 10);
        assert!(s.due(T0 + 10));
        s.nudge(Nudge::Now, T0 + 20);
        assert!(s.due(T0 + 20));
    }

    #[test]
    fn a_write_during_a_round_gets_its_own() {
        let mut s = Schedule::new(Timing::WATCHING, T0);
        s.ran(T0);
        s.nudge(Nudge::Wrote, T0 + 1_000);
        // Its round starts at 3 s; another write lands while it runs.
        s.nudge(Nudge::Wrote, T0 + 3_100);
        s.ran(T0 + 3_000);
        assert_eq!(s.next_ms(), T0 + 5_100);
    }

    #[test]
    fn polling_runs_every_5_seconds_only_in_front() {
        let mut s = Schedule::new(Timing::POLLING, T0);
        s.ran(T0);
        s.set_in_front(true, T0);
        assert_eq!(s.next_ms(), T0 + 5_000);
        s.set_in_front(false, T0);
        assert_eq!(s.next_ms(), T0 + 60_000);
        // Watching never polls.
        let mut w = Schedule::new(Timing::WATCHING, T0);
        w.ran(T0);
        w.set_in_front(true, T0);
        assert_eq!(w.next_ms(), T0 + 60_000);
    }

    #[test]
    fn a_new_schedule_counts_as_in_front() {
        // An app just opened is in front, whether or not the window says so.
        let mut s = Schedule::new(Timing::POLLING, T0);
        s.ran(T0);
        assert_eq!(s.next_ms(), T0 + 5_000);
    }

    #[test]
    fn going_to_the_back_with_a_write_owed_runs_it_at_once() {
        let mut s = Schedule::new(Timing::POLLING, T0);
        s.ran(T0);
        s.nudge(Nudge::Wrote, T0 + 100);
        s.set_in_front(false, T0 + 500);
        assert_eq!(s.next_ms(), T0 + 500, "the system may stop the app before two quiet seconds pass");
        let mut quiet = Schedule::new(Timing::POLLING, T0);
        quiet.ran(T0);
        quiet.set_in_front(false, T0 + 500);
        assert_eq!(quiet.next_ms(), T0 + 60_000, "nothing owed: nothing to hurry");
    }
}
