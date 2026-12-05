// SPDX-License-Identifier: AGPL-3.0-or-later
//! The time limit on a field, with a watch whose clock the test sets, so
//! the outcome never depends on how fast the machine is.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kata_render::{RenderWatch, Renderer};

/// A clock that reads zero at a field's start and `later` after it, and a
/// list of the slow fields reported.
struct Fake {
    later: Duration,
    calls: Mutex<u32>,
    slow: Reports,
}

/// Slow fields reported: the field's length, how long it took, and whether
/// it was shown as text.
type Reports = Arc<Mutex<Vec<(usize, Duration, bool)>>>;

impl Fake {
    /// A watch reading `later` once a field has started, and its reports.
    fn new(later: Duration) -> (Box<Self>, Reports) {
        let slow = Reports::default();
        (Box::new(Self { later, calls: Mutex::new(0), slow: Arc::clone(&slow) }), slow)
    }
}

impl RenderWatch for Fake {
    fn now(&self) -> Duration {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        if *calls == 1 { Duration::ZERO } else { self.later }
    }

    fn slow(&self, field: &str, took: Duration, as_text: bool) {
        self.slow.lock().unwrap().push((field.len(), took, as_text));
    }
}

/// Raw HTML long enough to be parsed in many chunks.
fn long_html() -> String {
    "<span>word</span> ".repeat(3_000)
}

#[test]
fn a_field_past_the_time_limit_shows_as_text() {
    let field = long_html();
    assert!(Renderer::new().render(&field, false).contains("<span>word</span>"));
    let (watch, slow) = Fake::new(Duration::from_millis(2_500));
    let html = Renderer::with_watch(watch).render(&field, false);
    assert!(html.contains("&lt;span&gt;word&lt;/span&gt;"), "{}", &html[..200]);
    assert_eq!(*slow.lock().unwrap(), [(field.len(), Duration::from_millis(2_500), true)]);
}

#[test]
fn a_slow_field_is_reported_and_kept() {
    let field = long_html();
    let (watch, slow) = Fake::new(Duration::from_millis(900));
    let html = Renderer::with_watch(watch).render(&field, false);
    assert!(html.contains("<span>word</span>"));
    assert_eq!(*slow.lock().unwrap(), [(field.len(), Duration::from_millis(900), false)]);
}

#[test]
fn a_quick_field_is_not_reported() {
    let (watch, slow) = Fake::new(Duration::from_millis(400));
    let html = Renderer::with_watch(watch).render(&long_html(), false);
    assert!(html.contains("<span>word</span>"));
    assert_eq!(*slow.lock().unwrap(), []);
}
