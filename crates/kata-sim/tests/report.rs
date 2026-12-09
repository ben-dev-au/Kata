// SPDX-License-Identifier: AGPL-3.0-or-later
//! The report's command line: a seed count that gives no runs is refused,
//! not reported as a table of nothing.

use std::process::Command;

fn report(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_kata-sim")).args(args).output().expect("the report runs")
}

#[test]
fn a_seed_count_of_none_is_refused() {
    for seeds in ["0", "eight", "-1"] {
        let out = report(&["steady", seeds]);
        assert!(!out.status.success(), "{seeds}: {}", String::from_utf8_lossy(&out.stdout));
        assert!(out.stdout.is_empty(), "{seeds}: no table");
        assert!(String::from_utf8_lossy(&out.stderr).contains("seeds"), "{seeds}: says why");
    }
}
