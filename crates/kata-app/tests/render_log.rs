// SPDX-License-Identifier: AGPL-3.0-or-later
//! The render log: a line for each slow or fallen-back field, by card and
//! field, with no card text, held to a size.

use std::fs;
use std::path::Path;

use kata_app::logging::{self, LOG_FILE, RenderFileLog};
use kata_core::clock::ManualClock;
use kata_core::ids::CardId;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{FieldReport, Library, RenderLog, RenderedField};
use kata_render::Fallback;

const T0: i64 = 1_764_800_000_000;

fn library(dir: &Path) -> Library {
    let mut lib = Library::open(&dir.join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    logging::attach(&mut lib, Some(&dir.join("logs")));
    lib
}

fn add(lib: &mut Library, front: &str, back: &str) -> CardId {
    let deck = lib.create_deck("Deck", None).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: front.into(),
        back: back.into(),
        extra: String::new(),
        tags: vec![],
    };
    lib.add_card(deck, card).unwrap()
}

fn lines(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("logs").join(LOG_FILE))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

fn report(n: u128) -> FieldReport {
    FieldReport {
        card: CardId::from_uuid(uuid::Uuid::from_u128(n)),
        field: RenderedField::Choice(2),
        took: None,
        fallback: Fallback::RawHtmlAsText,
        timed_out: false,
    }
}

#[test]
fn a_fallen_back_field_is_logged_without_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = library(dir.path());
    // Too heavy for the sanitiser's writer: shown as plain text.
    let id = add(&mut lib, "A made-up question", &"\u{b0}".repeat(100_000));
    let lines = lines(dir.path());
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert!(line.contains(&format!("card={id}")), "{line}");
    assert!(line.contains(" field=back "), "{line}");
    assert!(line.contains(" fallback=plain_text "), "{line}");
    // Timed by the steady clock the app gives the library.
    let took = line.split(" took_ms=").nth(1).and_then(|rest| rest.split(' ').next());
    assert!(took.is_some_and(|ms| ms.parse::<u64>().is_ok()), "{line}");
    assert!(!line.contains("made-up") && !line.contains('\u{b0}'), "{line}");
}

#[test]
fn quick_fields_are_not_logged() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = library(dir.path());
    add(&mut lib, "A made-up question", "An answer");
    assert_eq!(lines(dir.path()), Vec::<String>::new());
}

/// A planted folder can make every card fall back; the log stops at its
/// cap with one closing line rather than filling the disk.
#[test]
fn the_log_stops_at_its_cap() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LOG_FILE);
    let log = RenderFileLog::open(&path, 400);
    for n in 0..50 {
        log.field(&report(n));
    }
    let text = fs::read_to_string(&path).unwrap();
    let last = text.lines().last().unwrap();
    assert!(text.lines().count() > 1, "{text}");
    assert!(text.len() < 400 + 200, "{} bytes", text.len());
    assert!(last.contains("stopped"), "{last}");
    let first = text.lines().next().unwrap();
    assert!(first.contains(" field=choice_2 ") && first.contains(" fallback=raw_html_as_text "), "{first}");
    log.field(&report(99));
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

/// A log already at its cap is set aside at launch, replacing the one set
/// aside before, so two at most are kept.
#[test]
fn a_full_log_is_set_aside_at_launch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LOG_FILE);
    let aside = dir.path().join(format!("{LOG_FILE}.1"));
    fs::write(&aside, "oldest").unwrap();
    fs::write(&path, "x".repeat(500)).unwrap();
    let log = RenderFileLog::open(&path, 400);
    log.field(&report(1));
    assert_eq!(fs::read_to_string(&aside).unwrap(), "x".repeat(500));
    assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 1);
}

/// A log under its cap is kept and added to.
#[test]
fn a_log_under_its_cap_is_added_to() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LOG_FILE);
    fs::write(&path, "earlier\n").unwrap();
    RenderFileLog::open(&path, 400).field(&report(1));
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("earlier\n") && text.lines().count() == 2, "{text}");
}
