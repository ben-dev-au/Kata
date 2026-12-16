// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `kata` command: Kata's cards from a terminal. With Kata open it goes
//! through Kata's local server; with Kata closed, it opens the library.

mod args;
mod cards;
mod commands;
mod mcp;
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
    if args.command == "mcp" {
        return match reach::folder() {
            Ok(folder) => match mcp::serve(&folder) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("The assistant's connection closed: {e}.");
                    ExitCode::FAILURE
                }
            },
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let mut input = Input::default();
    let outcome = commands::requests(&args, &mut input).and_then(|requests| {
        let folder = reach::folder()?;
        let (text, outcome) = commands::run(reach::backend(&folder)?, requests, args.json);
        if !text.is_empty() {
            println!("{text}");
        }
        outcome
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
