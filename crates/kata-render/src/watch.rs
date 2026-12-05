// SPDX-License-Identifier: AGPL-3.0-or-later
//! Time limits on a field, by a clock the app supplies: the renderer never
//! reads one itself, since the web has no system clock it can reach.

use std::time::Duration;

/// How long a field may take before its raw HTML shows as text. A backstop
/// for HTML the probe misjudges; normal fields take a few milliseconds.
pub const MAX_FIELD_TIME: Duration = Duration::from_secs(2);

/// How long a field may take before it is reported as slow, so the cause
/// can be found and fixed.
pub const SLOW_FIELD_TIME: Duration = Duration::from_millis(500);

/// Watches how long fields take to render, on the app's behalf.
pub trait RenderWatch: Send + Sync {
    /// The time since some fixed point; it never goes back.
    fn now(&self) -> Duration;

    /// Be told of a field that took over `SLOW_FIELD_TIME`, and whether any
    /// of its HTML was shown as text. The app logs it.
    fn slow(&self, field: &str, took: Duration, as_text: bool);
}

/// A field's start, by the watch, if there is one.
pub(crate) struct Deadline<'w> {
    watch: Option<&'w dyn RenderWatch>,
    start: Duration,
}

impl<'w> Deadline<'w> {
    /// Start timing a field now.
    pub(crate) fn start(watch: Option<&'w dyn RenderWatch>) -> Self {
        Self { watch, start: watch.map_or(Duration::ZERO, RenderWatch::now) }
    }

    /// A deadline that never passes.
    pub(crate) const fn none() -> Self {
        Self { watch: None, start: Duration::ZERO }
    }

    /// Whether the field has taken longer than `MAX_FIELD_TIME`.
    pub(crate) fn passed(&self) -> bool {
        self.watch.is_some_and(|w| w.now().saturating_sub(self.start) > MAX_FIELD_TIME)
    }

    /// Report `field` to the watch if it was slow.
    pub(crate) fn finish(&self, field: &str, as_text: bool) {
        if let Some(watch) = self.watch {
            let took = watch.now().saturating_sub(self.start);
            if took > SLOW_FIELD_TIME {
                watch.slow(field, took, as_text);
            }
        }
    }
}
