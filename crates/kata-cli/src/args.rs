// SPDX-License-Identifier: AGPL-3.0-or-later
//! The command line, read: a command, its words, and `--name value` flags,
//! each checked against what the command takes. `--json` and `--help` go
//! anywhere.

use std::collections::HashMap;

/// What the command line asked for.
#[derive(Debug, Default)]
pub struct Args {
    pub command: String,
    pub words: Vec<String>,
    flags: HashMap<String, String>,
    switches: Vec<String>,
    pub json: bool,
    pub help: bool,
}

/// What each command takes: its words, the flags that take a value, and
/// the switches that don't.
struct Shape {
    words: usize,
    flags: &'static [&'static str],
    switches: &'static [&'static str],
}

fn shape(command: &str) -> Option<Shape> {
    let (words, flags, switches): (usize, &[&str], &[&str]) = match command {
        "decks" | "mcp" => (0, &[], &[]),
        "find" => (1, &["after", "limit"], &[]),
        "card" | "create-deck" => (1, &[], &[]),
        "add" => (1, &["front", "back", "extra", "tags", "kind", "file", "format"], &[]),
        "edit" => (1, &["front", "back", "extra", "tags", "kind", "deck"], &[]),
        "import" => (1, &[], &SWITCHES),
        _ => return None,
    };
    Some(Shape { words, flags, switches })
}

/// Flags that take no value, whichever command they follow.
const SWITCHES: [&str; 3] = ["add-new-only", "read-again", "replace"];

pub const USAGE: &str = "Usage: kata <command> [--json]

  kata decks                       every deck, with its cards and what's due
  kata create-deck <path>          a new deck (`A::B` puts B inside A)
  kata find <search> [--limit N] [--after A]
                                   cards matching Kata's search (`deck:`, `tag:`, `front:`, ...)
  kata card <id>                   one card (its id, or the first 8 characters or more)
  kata add <deck> --front T --back T [--extra T] [--tags a,b] [--kind basic|reversed|cloze|typed|picture]
  kata add <deck> --file F [--format md|csv|tsv|json]
  kata edit <id> [--front T] [--back T] [--extra T] [--tags a,b] [--kind K] [--deck D]
  kata import <file> [--add-new-only | --read-again | --replace]
  kata mcp                         Kata's MCP server, for an assistant to start

A value of `-` is read from standard input (all but `--kind` and `--format`).
With Kata open, the command goes through Settings › Connections; with Kata closed,
it opens the library itself.";

/// Reads the command line (without the program's name).
///
/// # Errors
/// What's wrong with it, in words.
pub fn parse(command_line: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut args = Args::default();
    let mut rest = command_line.into_iter();
    let mut positional = Vec::new();
    let mut named = Vec::new();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--json" => args.json = true,
            "--help" | "-h" | "help" if positional.is_empty() => args.help = true,
            "--help" | "-h" => args.help = true,
            a if a.starts_with("--") && a.len() > 2 => {
                let name = a[2..].to_owned();
                let value = if SWITCHES.contains(&name.as_str()) { None } else { rest.next() };
                // Help asked for where a value was due is still help.
                if matches!(value.as_deref(), Some("--help" | "-h")) {
                    args.help = true;
                }
                named.push((name, value));
            }
            _ => positional.push(arg),
        }
    }
    if args.help {
        return Ok(args);
    }
    let mut positional = positional.into_iter();
    args.command = positional.next().ok_or("Which command? `kata --help` lists them.")?;
    let shape = shape(&args.command).ok_or_else(|| format!("`kata {}` isn't a command.", args.command))?;
    args.words = positional.collect();
    if args.words.len() != shape.words {
        return Err(format!("`kata {}` takes {} word(s) before its flags.", args.command, shape.words));
    }
    for (name, value) in named {
        if shape.switches.contains(&name.as_str()) {
            args.switches.push(name);
        } else if shape.flags.contains(&name.as_str()) {
            let value = value.ok_or_else(|| format!("`--{name}` needs a value."))?;
            if args.flags.insert(name.clone(), value).is_some() {
                return Err(format!("`--{name}` is given twice."));
            }
        } else {
            return Err(format!("`kata {}` has no `--{name}`.", args.command));
        }
    }
    Ok(args)
}

impl Args {
    #[must_use]
    pub fn flag(&self, name: &str) -> Option<&str> {
        self.flags.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_anywhere_is_help_even_where_a_value_was_due() {
        let args = |words: &[&str]| parse(words.iter().map(|&w| w.to_owned())).unwrap();
        assert!(args(&["add", "Biology", "--front", "--help"]).help);
        assert!(args(&["find", "-h"]).help);
        let plain = args(&["add", "Biology", "--front", "Text", "--back", "B"]);
        assert!(!plain.help);
    }
}
