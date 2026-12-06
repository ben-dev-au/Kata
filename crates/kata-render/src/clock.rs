// SPDX-License-Identifier: AGPL-3.0-or-later
//! Time limits on a field, by a clock the app supplies: the renderer never
//! reads one itself, since the web has no system clock it can reach.

use std::time::Duration;

/// About the longest a field of raw HTML up to a few hundred KB may take
/// with a clock given. A backstop for raw HTML the probe misjudges; normal
/// fields take a few milliseconds. Larger fields can take longer whatever
/// their HTML: Markdown and the sanitiser after a finished probe aren't
/// stopped part way.
pub const MAX_FIELD_TIME: Duration = Duration::from_secs(2);

/// How long a field may take before the app should log it as slow, so the
/// cause can be found and fixed.
pub const SLOW_FIELD_TIME: Duration = Duration::from_millis(500);

/// The probe's share of the limit: the sanitiser repeats the probe's parse,
/// in about as long again, so a field stopped here stays near the limit.
const PROBE_TIME: Duration = Duration::from_secs(1);

/// A steady clock, supplied by the app.
pub trait RenderClock: Send + Sync {
    /// The time since some fixed point; it never goes back.
    fn now(&self) -> Duration;
}

/// When the probe of one field started, by the clock, if there is one.
pub(crate) struct Deadline<'c> {
    clock: Option<&'c dyn RenderClock>,
    start: Duration,
}

impl<'c> Deadline<'c> {
    /// Start timing the probe now.
    pub(crate) fn start(clock: Option<&'c dyn RenderClock>) -> Self {
        Self { clock, start: clock.map_or(Duration::ZERO, RenderClock::now) }
    }

    /// Whether the probe has taken longer than its share of the limit.
    pub(crate) fn passed(&self) -> bool {
        self.clock.is_some_and(|c| c.now().saturating_sub(self.start) > PROBE_TIME)
    }
}
