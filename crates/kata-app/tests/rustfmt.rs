// SPDX-License-Identifier: AGPL-3.0-or-later
//! rustfmt from the computer: run straight, never through a shell, with the
//! code on stdin and a time limit.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kata_app::rustfmt::{self, Rustfmt};

/// Short, for a program that never ends.
const LIMIT: Duration = Duration::from_millis(300);
/// More than a program that ends needs, however busy the computer is.
const AMPLE: Duration = Duration::from_secs(30);

/// A stand-in program: a script with `body`, which ignores its arguments.
/// It is run once before use: macOS checks a new program the first time it
/// runs, which can take longer than the time limit under test.
fn program(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n[ \"$1\" = --warm ] && exit 0\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let warm = std::process::Command::new(&path).arg("--warm").status().unwrap();
    assert!(warm.success(), "{name} runs");
    path
}

#[test]
fn rustfmt_has_a_time_limit_and_no_shell() {
    let dir = tempfile::tempdir().unwrap();
    let slow = program(dir.path(), "slow", "exec sleep 10");
    let began = Instant::now();
    assert_eq!(rustfmt::run(&slow, "fn main() {}", 60, LIMIT), Rustfmt::TimedOut);
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());

    // The code goes in as text: nothing in it is ever run.
    let mark = dir.path().join("ran");
    let code = format!("fn main() {{ let _ = \"$(touch {0})\"; }} `touch {0}`", mark.display());
    let echo = program(dir.path(), "echo", "cat");
    assert_eq!(rustfmt::run(&echo, &code, 60, AMPLE), Rustfmt::Formatted { code: code.clone() });
    assert!(!mark.exists());
}

#[test]
fn a_program_that_isnt_there_is_missing() {
    assert_eq!(rustfmt::run(Path::new("/nonexistent/rustfmt"), "fn main() {}", 60, LIMIT), Rustfmt::Missing);
}

#[test]
fn a_rustfmt_that_cant_run_is_missing_not_a_fault_in_the_code() {
    let dir = tempfile::tempdir().unwrap();
    // As rustup's stand-in answers when the rustfmt component isn't installed.
    let proxy = program(
        dir.path(),
        "rustfmt",
        "cat >/dev/null; echo \"error: 'rustfmt' is not installed for the toolchain 'stable'.\" >&2; exit 1",
    );
    assert_eq!(rustfmt::run(&proxy, "fn main() {}", 60, AMPLE), Rustfmt::Missing);
    // A crash on the code is not rustfmt missing: its message is kept.
    let crash = program(
        dir.path(),
        "crash",
        "cat >/dev/null; echo \"thread 'main' panicked at src/x.rs:1:1\" >&2; exit 101",
    );
    assert_eq!(
        rustfmt::run(&crash, "fn main() {}", 60, AMPLE),
        Rustfmt::Failed { message: "thread 'main' panicked at src/x.rs:1:1\n".into() }
    );
    // Broken rustfmt settings (a bad rustfmt.toml above where it runs) name
    // no place in the code: they are rustfmt's problem, not the code's.
    let settings = program(
        dir.path(),
        "settings",
        "cat >/dev/null; echo 'Error: Decoding config file failed: Could not parse TOML' >&2; exit 1",
    );
    assert!(matches!(rustfmt::run(&settings, "fn main() {}", 60, AMPLE), Rustfmt::Failed { .. }));
    // A fault in the code names where it is.
    let picky = program(
        dir.path(),
        "picky",
        "cat >/dev/null; echo 'error: expected expression, found `;`' >&2; echo ' --> <stdin>:2:13' >&2; exit 1",
    );
    assert_eq!(
        rustfmt::run(&picky, "fn main() {}", 60, AMPLE),
        Rustfmt::Unreadable {
            line: Some(2),
            message: "error: expected expression, found `;`\n --> <stdin>:2:13\n".into()
        }
    );
}

#[test]
fn formats_a_messy_block_and_names_a_bad_line() {
    let Some(found) = rustfmt::find() else {
        eprintln!("rustfmt isn't installed here; skipped");
        return;
    };
    let limit = Duration::from_secs(5);
    assert_eq!(
        rustfmt::run(&found, "fn main(){let x=1;}", 60, limit),
        Rustfmt::Formatted { code: "fn main() {\n    let x = 1;\n}\n".into() }
    );
    match rustfmt::run(&found, "fn main() {\n    let x = ;\n}\n", 60, limit) {
        Rustfmt::Unreadable { line, .. } => assert_eq!(line, Some(2)),
        other => panic!("{other:?}"),
    }
    // Some faults in the code make rustfmt exit with 101, as a panic does;
    // they still name their line, and are the code's, not rustfmt's.
    for bad in [
        "fn main() {\n    let s = \"abc;\n}\n",
        "fn main() {}\n/* never closed\n",
        "fn main() {\n    let s = r#\"abc;\n}\n",
    ] {
        match rustfmt::run(&found, bad, 60, limit) {
            Rustfmt::Unreadable { line, .. } => assert!(line.is_some(), "{bad}"),
            other => panic!("{bad}: {other:?}"),
        }
    }
    // The width given is the width used.
    let long = "fn f() { call(argument_number_one, argument_number_two, argument_three); }";
    let Rustfmt::Formatted { code } = rustfmt::run(&found, long, 60, limit) else { panic!() };
    assert!(code.lines().all(|l| l.len() <= 60), "{code}");
}
