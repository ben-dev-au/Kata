// SPDX-License-Identifier: AGPL-3.0-or-later
//! The time limit on a field, with a clock the test drives, so the outcome
//! never depends on how fast the machine is; and what each field reports.

use std::sync::Mutex;
use std::time::Duration;

mod common;
use common::assert_linear;
use kata_render::{Fallback, RenderClock, Rendered, Renderer};

/// A clock that moves on by `step` each time it is read.
struct Ticking {
    step: Duration,
    now: Mutex<Duration>,
}

impl Ticking {
    fn new(step: Duration) -> Self {
        Self { step, now: Mutex::new(Duration::ZERO) }
    }
}

impl RenderClock for Ticking {
    fn now(&self) -> Duration {
        let mut now = self.now.lock().unwrap();
        *now += self.step;
        *now
    }
}

/// A clock running so slow the limit can't be reached.
fn quick() -> Ticking {
    Ticking::new(Duration::from_micros(1))
}

/// A clock passing the probe's share of the limit at its first look.
fn stalled() -> Ticking {
    Ticking::new(Duration::from_millis(1_500))
}

/// Raw HTML long enough to be judged in many chunks.
fn long_html() -> String {
    "<span>word</span> ".repeat(3_000)
}

/// One `</b>` whose adoption removes tens of thousands of open elements,
/// each removal shifting every element open above it (found by review:
/// 0.4 s in a single tag, past any check between chunks).
fn shift(n: usize, depth: usize) -> String {
    shift_by("<b>", "</b>", n, depth)
}

/// The shift shape, opened by `open` and let go of by `close`.
fn shift_by(open: &str, close: &str, n: usize, depth: usize) -> String {
    let run = |n: usize| format!("{}<i>", "<span>".repeat(depth)).repeat(n / depth);
    format!("<div>{open}{}<div>{}{close}", run(n), run(n))
}

fn render(clock: Option<Ticking>, field: &str, clozes: bool) -> Rendered {
    let renderer = match clock {
        Some(clock) => Renderer::with_clock(Box::new(clock)),
        None => Renderer::new(),
    };
    renderer.render_field(field, clozes)
}

#[test]
fn a_field_past_the_time_limit_shows_its_raw_html_as_text() {
    let field = long_html();
    assert!(render(None, &field, false).html.contains("<span>word</span>"));
    let timed = render(Some(stalled()), &field, false);
    assert!(timed.html.contains("&lt;span&gt;word&lt;/span&gt;"), "{}", &timed.html[..200]);
    assert_eq!((timed.fallback, timed.timed_out), (Fallback::RawHtmlAsText, true));
}

#[test]
fn a_timed_out_field_keeps_its_markdown() {
    let field = format!("**bold** {}", long_html());
    let timed = render(Some(stalled()), &field, false);
    assert!(timed.html.contains("<strong>bold</strong>"), "{}", &timed.html[..200]);
    assert!(timed.html.contains("&lt;span&gt;"));
}

/// Time spent on a field with no raw HTML loses nothing: the same HTML,
/// nothing reported as shown as text (found by review).
#[test]
fn markdown_alone_past_the_limit_is_kept() {
    let field = "word ".repeat(3_000);
    let timed = render(Some(stalled()), &field, false);
    assert_eq!(timed.html, render(None, &field, false).html);
    assert_eq!((timed.fallback, timed.timed_out), (Fallback::None, false));
}

/// Raw HTML that shows the same either way (in an image's alt text, which
/// is text) loses nothing either (found by review: reported as shown as
/// text, so stored as timed out).
#[test]
fn html_shown_as_text_anyway_loses_nothing() {
    let filler = "Some ordinary words of a card, long enough to be probed. ".repeat(40);
    let field = format!("{filler}\n\n![a <b>bold</b> alt](pic.png)");
    let timed = render(Some(stalled()), &field, false);
    assert_eq!(timed.html, render(None, &field, false).html);
    assert_eq!((timed.fallback, timed.timed_out), (Fallback::None, false));
}

/// A hint's raw HTML is the card's like any other: past the limit it shows
/// as text in the hint, and the fallback says so (owner decision 22: tags
/// in a hint are dropped where the hint is made, after this choice).
#[test]
fn a_hint_s_raw_html_past_the_limit_shows_as_text() {
    let filler = "Some ordinary words of a card, long enough to be probed. ".repeat(40);
    let field = format!("{filler}\n\n{{{{c1::answer::<b>hint</b>}}}}");
    assert!(render(None, &field, true).html.contains(r#"data-hint="hint""#));
    let timed = render(Some(stalled()), &field, true);
    assert!(
        timed.html.contains(r#"data-hint="&lt;b&gt;hint&lt;/b&gt;""#),
        "{}",
        &timed.html[timed.html.len() - 120..]
    );
    assert_eq!((timed.fallback, timed.timed_out), (Fallback::RawHtmlAsText, true));
}

#[test]
fn a_cloze_field_past_the_limit_falls_back_too() {
    let field = format!("{}{{{{c1::x}}}}", long_html());
    let timed = render(Some(stalled()), &field, true);
    assert_eq!((timed.fallback, timed.timed_out), (Fallback::RawHtmlAsText, true));
}

#[test]
fn each_field_reports_its_time_given_a_clock() {
    let timed = render(Some(quick()), &long_html(), false);
    assert!(
        timed.took.is_some_and(|t| t > Duration::ZERO && t < Duration::from_millis(1)),
        "{:?}",
        timed.took
    );
    assert_eq!((timed.fallback, timed.timed_out), (Fallback::None, false));
    assert_eq!(render(None, &long_html(), false).took, None);
}

/// A fallback is reported however quick, so every cause can be found.
#[test]
fn every_fallback_is_reported() {
    let shifted = render(None, &shift(50_000, 200), false);
    assert_eq!((shifted.fallback, shifted.timed_out), (Fallback::RawHtmlAsText, false));
    let plain = render(None, &"\u{b0}".repeat(500_000), false);
    assert_eq!(plain.fallback, Fallback::PlainText);
}

/// A second `<a>` or `<nobr>` lets go of the first as an out-of-order end
/// tag does, and is charged the same (found by review: 0.98 s judged light).
#[test]
fn start_tags_that_let_go_are_charged() {
    for tag in ["<a>", "<nobr>"] {
        let shifted = render(None, &shift_by(tag, tag, 50_000, 200), false);
        assert_eq!(shifted.fallback, Fallback::RawHtmlAsText, "{tag}");
    }
}

/// Shifts too small to judge before their tag runs still add up (found by
/// review: each out-of-order close moves the square of what it lets go).
#[test]
fn repeated_shifts_are_charged() {
    let run = format!("{}<i>", "<span>".repeat(200)).repeat(75);
    for (open, close) in [("<b>", "</b>"), ("<a>", "<a>"), ("<nobr>", "<nobr>")] {
        let block = format!("<div>{open}{run}<div>{run}{close}</div></div>");
        let shifted = render(None, &block.repeat(4), false);
        assert_eq!(shifted.fallback, Fallback::RawHtmlAsText, "{close}");
    }
}

/// Raw HTML shown as text after the probe runs out of time grows linearly
/// (found by review: no growth test reached this fallback).
#[test]
fn raw_html_shown_as_text_grows_linearly() {
    let renderer = Renderer::with_clock(Box::new(stalled()));
    let html = assert_linear(|n| "<b>x</b> ".repeat(n), 4_000, |text| renderer.render(text, false));
    assert!(html.contains("&lt;b&gt;"), "shown as text");
}
