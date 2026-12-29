// SPDX-License-Identifier: AGPL-3.0-or-later
//! The failure log: a line for each command that failed for a reason the
//! screen doesn't give, without anything the reason quotes.

use std::fs;
use std::path::Path;

use kata_app::commands::CommandError;
use kata_app::logging::{FAILURE_LOG, FailureLog};

fn lines(dir: &Path) -> Vec<String> {
    let log = fs::read_to_string(dir.join(FAILURE_LOG)).unwrap_or_default();
    log.lines().map(|line| line.split_once(' ').unwrap().1.to_owned()).collect()
}

fn failed(message: &str) -> CommandError {
    CommandError::Failed { message: message.into() }
}

#[test]
fn a_failed_command_is_logged_with_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let log = FailureLog::new(dir.path());
    log.note("browse", &failed("database error: Invalid column type Null at index: 3"));
    log.note("card", &failed("over\ntwo lines"));
    assert_eq!(
        lines(dir.path()),
        [
            "command=browse reason=database error: Invalid column type Null at index: 3",
            "command=card reason=over two lines",
        ]
    );
}

#[test]
fn what_a_reason_quotes_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let log = FailureLog::new(dir.path());
    log.note("browse", &failed(r#"invalid type: string "a \"made-up\" answer", expected a map"#));
    log.note("browse", &failed("no such kind: `made-up"));
    log.note("browse", &failed("database error: fts5: syntax error near \"it's\""));
    assert_eq!(
        lines(dir.path()),
        [
            "command=browse reason=invalid type: string …, expected a map",
            "command=browse reason=no such kind: …",
            "command=browse reason=database error: fts5: syntax error near …",
        ]
    );
}

#[test]
fn what_the_screen_says_itself_is_not_logged() {
    let dir = tempfile::tempdir().unwrap();
    let log = FailureLog::new(dir.path());
    log.note("card", &CommandError::Gone);
    log.note("import_plan", &CommandError::Unreadable { message: "not a deck".into() });
    assert_eq!(lines(dir.path()), [""; 0]);
}

#[test]
fn a_log_that_cant_be_written_fails_nothing() {
    let dir = tempfile::tempdir().unwrap();
    FailureLog::new(&dir.path().join("not there")).note("browse", &failed("x"));
    assert_eq!(lines(dir.path()), [""; 0]);
}
