// SPDX-License-Identifier: AGPL-3.0-or-later
//! rustfmt from the computer, for Rust code blocks (desktop only). It runs
//! as a program, never through a shell, with the code on stdin, and is
//! stopped once its time is up. rustup's `rustfmt` hands over to the real
//! one in the same process, so stopping it stops the formatter.

use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

/// How long rustfmt may take before it is stopped.
pub const LIMIT: Duration = Duration::from_secs(5);

const PROGRAM: &str = if cfg!(windows) { "rustfmt.exe" } else { "rustfmt" };

/// What running rustfmt gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Rustfmt {
    Formatted {
        code: String,
    },
    /// The code couldn't be read, at `line` if rustfmt said where.
    Unreadable {
        line: Option<u32>,
        message: String,
    },
    Missing,
    TimedOut,
    /// rustfmt itself went wrong (a crash, not a fault in the code).
    Failed {
        message: String,
    },
}

/// Where rustfmt is: on `PATH`, else where rustup puts it (an app opened
/// from the Finder has a short `PATH`).
#[must_use]
pub fn find() -> Option<PathBuf> {
    let on_path: Vec<PathBuf> =
        std::env::var_os("PATH").map_or_else(Vec::new, |p| std::env::split_paths(&p).collect());
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")));
    on_path
        .into_iter()
        .chain(cargo_home.map(|c| c.join("bin")))
        .map(|dir| dir.join(PROGRAM))
        .find(|p| p.is_file())
}

/// Run `program` as rustfmt on `code` at `width` columns, stopping it after `limit`.
#[must_use]
pub fn run(program: &Path, code: &str, width: u16, limit: Duration) -> Rustfmt {
    let mut command = Command::new(program);
    command
        .args(["--emit", "stdout", "--edition", "2024", "--config"])
        .arg(format!("max_width={width}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied) => {
            return Rustfmt::Missing;
        }
        Err(e) => return Rustfmt::Unreadable { line: None, message: e.to_string() },
    };
    // Each pipe in its own thread, so a full one never stalls the others.
    let stdin = child.stdin.take();
    let input = code.to_owned();
    let writer = thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(input.as_bytes());
        }
    });
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let began = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if began.elapsed() < limit => thread::sleep(Duration::from_millis(5)),
            // Out of time: its threads are left to end as the pipes close.
            _ => {
                stop(&mut child);
                return Rustfmt::TimedOut;
            }
        }
    };
    let _ = writer.join();
    let out = stdout.join().unwrap_or_default();
    let err = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();
    match String::from_utf8(out) {
        Ok(code) if status.success() => Rustfmt::Formatted { code },
        // rustup's stand-in, when the rustfmt component isn't installed.
        Ok(code) if code.is_empty() && err.contains("is not installed") => Rustfmt::Missing,
        _ => {
            // A fault in the code names its place in it, whatever the exit
            // code (an unclosed string exits with 101, as a panic does).
            // Without one, a signal or a panic is rustfmt going wrong.
            let line = line_in(&err);
            if line.is_none() && (status.code().is_none() || err.contains("panicked at")) {
                Rustfmt::Failed { message: err }
            } else {
                Rustfmt::Unreadable { line, message: err }
            }
        }
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut out);
        }
        out
    })
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// The line of the first `<stdin>:LINE:COLUMN` in rustfmt's message.
fn line_in(message: &str) -> Option<u32> {
    let rest = &message[message.find("<stdin>:")? + "<stdin>:".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}
