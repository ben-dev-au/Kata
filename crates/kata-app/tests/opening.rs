// SPDX-License-Identifier: AGPL-3.0-or-later
//! Opening the library in the background: every command waiting for it
//! hears how it went, however opening ends, and an opened library always
//! times its renders.

use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::Duration;

use kata_app::commands::CommandError;
use kata_app::state::{self, OpenFailed, OpenFailure, Shared};
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{FieldReport, RenderLog};

/// Commands waiting at once, as at launch (decks and collections, and more).
const WAITERS: usize = 4;
/// A fixed bound on each answer, so a lost wake-up fails rather than hangs.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// Start `WAITERS` commands that each wait for the library and report
/// whether they got it, once all of them are about to wait.
fn waiting(shared: &Arc<Shared>) -> Receiver<Result<(), CommandError>> {
    let (tx, rx) = mpsc::channel();
    let ready = Arc::new(Barrier::new(WAITERS + 1));
    for _ in 0..WAITERS {
        let (shared, tx, ready) = (Arc::clone(shared), tx.clone(), Arc::clone(&ready));
        thread::spawn(move || {
            ready.wait();
            let _ = tx.send(shared.with(|_| Ok(())));
        });
    }
    ready.wait();
    // Give each a moment to reach its wait; one that is late finds the
    // library already settled, which the test also accepts.
    thread::sleep(Duration::from_millis(50));
    rx
}

fn answers(rx: &Receiver<Result<(), CommandError>>) -> Vec<Result<(), CommandError>> {
    (0..WAITERS)
        .map(|i| rx.recv_timeout(ANSWER_WITHIN).unwrap_or_else(|_| panic!("waiter {i} never woke")))
        .collect()
}

#[test]
fn every_command_waiting_for_the_library_wakes_when_it_opens() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::default());
    let rx = waiting(&shared);
    shared.opener().finish(state::open_in(Some(dir.path()), None));
    for answer in answers(&rx) {
        answer.unwrap();
    }
}

#[test]
fn every_command_waiting_hears_that_opening_failed() {
    let shared = Arc::new(Shared::default());
    let rx = waiting(&shared);
    let failed = OpenFailed { reason: OpenFailure::Locked, folder: "/made/up".into() };
    shared.opener().finish(Err(failed.clone()));
    for answer in answers(&rx) {
        assert!(matches!(answer, Err(CommandError::OpenFailed(f)) if f == failed));
    }
}

#[test]
fn a_panic_while_opening_reaches_every_waiting_command() {
    let shared = Arc::new(Shared::default());
    let rx = waiting(&shared);
    let opener = shared.opener();
    let opening = thread::spawn(move || {
        let _opener = opener;
        panic!("a made-up fault while opening");
    });
    assert!(opening.join().is_err());
    for answer in answers(&rx) {
        assert!(matches!(answer, Err(CommandError::OpenFailed(f)) if f.reason == OpenFailure::Unknown));
    }
}

/// Keeps every report the library gives it.
#[derive(Clone, Default)]
struct Reports(Arc<Mutex<Vec<FieldReport>>>);

impl RenderLog for Reports {
    fn field(&self, report: &FieldReport) {
        self.0.lock().unwrap().push(*report);
    }
}

#[test]
fn a_library_opened_without_a_log_folder_still_times_renders() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = state::open_in(Some(dir.path()), None).unwrap();
    let reports = Reports::default();
    lib.log_renders(Box::new(reports.clone()));
    let deck = lib.create_deck("Deck", None).unwrap();
    // Too heavy for the sanitiser's writer: falls back, so it is reported.
    let back = "\u{b0}".repeat(100_000);
    let card = NewCard {
        kind: CardKind::Basic,
        front: "A made-up question".into(),
        back,
        extra: String::new(),
        tags: vec![],
    };
    lib.add_card(deck, card).unwrap();
    let reports = reports.0.lock().unwrap();
    assert!(!reports.is_empty(), "nothing fell back");
    assert!(reports.iter().all(|r| r.took.is_some()), "a render went untimed: {reports:?}");
}

#[test]
fn no_data_folder_is_a_disk_failure() {
    let failed = state::open_in(None, None).err().unwrap();
    assert_eq!(failed.reason, OpenFailure::Disk);
}
