// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `kata` command: Kata's cards from a terminal. With Kata open it goes
//! through Kata's local server; with Kata closed, it opens the library.

mod args;
mod cards;
mod commands;
mod reach;

use std::process::ExitCode;

use commands::{Failure, Input};

fn main() -> ExitCode {
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => return usage(&e),
    };
    if args.help {
        println!("{}", args::USAGE);
        return ExitCode::SUCCESS;
    }
    let mut input = Input::default();
    let outcome = commands::requests(&args, &mut input).and_then(|requests| {
        let folder = reach::folder()?;
        let backend = reach::backend(&folder)?;
        commands::run(backend.as_ref(), requests, args.json)
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(e)) => usage(&e),
        Err(Failure::Refused(e)) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn usage(problem: &str) -> ExitCode {
    eprintln!("{problem}\n`kata --help` lists the commands.");
    ExitCode::from(2)
}
