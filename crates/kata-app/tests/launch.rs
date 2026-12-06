// SPDX-License-Identifier: AGPL-3.0-or-later
//! Launch timing: the library opening, the first command answered and the
//! first screen painted, each timed from the app's start and logged once a
//! launch, whatever order they arrive in.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use kata_app::launch::{LAUNCH_LOG, LAUNCH_LOG_CAP, Launch, Mark};
use kata_render::RenderClock;

/// A clock the test moves by hand, shared with the launch it times.
#[derive(Clone, Default)]
struct Fake(Arc<AtomicU64>);

impl Fake {
    fn at(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
}

impl RenderClock for Fake {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}

#[test]
fn launch_marks_are_in_order_and_logged() {
    let dir = tempfile::tempdir().unwrap();
    let log = || fs::read_to_string(dir.path().join(LAUNCH_LOG)).unwrap_or_default();
    let clock = Fake::default();
    let launch = Launch::new(Box::new(clock.clone()), dir.path());
    // The webview's report can come first: it paints while the library opens.
    clock.at(40);
    launch.mark(Mark::FirstPaint);
    // A second report before the line is written is not a first either.
    clock.at(90);
    launch.mark(Mark::FirstPaint);
    clock.at(120);
    launch.mark(Mark::LibraryOpen);
    assert_eq!(log(), "", "logged before every mark was in");
    clock.at(150);
    launch.mark(Mark::FirstAnswer);
    // Later ones are not firsts, and log nothing more.
    clock.at(400);
    launch.mark(Mark::FirstAnswer);
    launch.mark(Mark::FirstPaint);
    launch.mark(Mark::LibraryOpen);
    let log = log();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].starts_with("at="), "{log}");
    assert!(lines[0].ends_with(" library_open_ms=120 first_answer_ms=150 first_paint_ms=40"), "{log}");
}

#[test]
fn each_launch_adds_a_line() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..2 {
        let launch = Launch::new(Box::new(Fake::default()), dir.path());
        for mark in [Mark::LibraryOpen, Mark::FirstAnswer, Mark::FirstPaint] {
            launch.mark(mark);
        }
    }
    assert_eq!(fs::read_to_string(dir.path().join(LAUNCH_LOG)).unwrap().lines().count(), 2);
}

#[test]
fn a_full_launch_log_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let full = "x".repeat(usize::try_from(LAUNCH_LOG_CAP).unwrap());
    fs::write(dir.path().join(LAUNCH_LOG), &full).unwrap();
    let launch = Launch::new(Box::new(Fake::default()), dir.path());
    for mark in [Mark::LibraryOpen, Mark::FirstAnswer, Mark::FirstPaint] {
        launch.mark(mark);
    }
    assert_eq!(fs::read_to_string(dir.path().join(format!("{LAUNCH_LOG}.1"))).unwrap(), full);
    assert_eq!(fs::read_to_string(dir.path().join(LAUNCH_LOG)).unwrap().lines().count(), 1);
}

#[test]
fn a_launch_without_a_log_folder_still_runs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a file, not a folder");
    fs::write(&file, b"").unwrap();
    let launch = Launch::new(Box::new(Fake::default()), &file);
    for mark in [Mark::LibraryOpen, Mark::FirstAnswer, Mark::FirstPaint] {
        launch.mark(mark);
    }
}
