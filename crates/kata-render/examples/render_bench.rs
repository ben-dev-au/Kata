// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rendering gate: render 35,000 made-up cards and every golden card,
//! and report the total and the slowest card. Exit 1 if the total misses the
//! 1 s budget.
//!
//! Run with `cargo run --release -p kata-render --example render_bench`.

use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kata_render::Renderer;

const CARDS: usize = 35_000;
const BUDGET: Duration = Duration::from_secs(1);

/// Make up one card's front, as the core bench does: every seventh a cloze,
/// every fifth a single word, every eleventh with a code block. Return the
/// text and whether clozes are on.
fn made_up(n: usize) -> (String, bool) {
    if n.is_multiple_of(7) {
        (format!("Term {n} means {{{{c1::meaning {n}}}}} and {{{{c2::use {n}}}}}"), true)
    } else if n.is_multiple_of(5) {
        (format!("Word {n}"), false)
    } else if n.is_multiple_of(11) {
        (format!("What does this print?\n\n```rust\nprintln!(\"{{}}\", {n} * 2);\n```"), false)
    } else {
        (format!("Question number {n}?"), false)
    }
}

/// Read every golden card, with clozes on for the `cloze` ones.
fn golden() -> Vec<(String, String, bool)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut cards: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            (path.extension()? == "md").then(|| {
                let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                let clozes = name.starts_with("cloze");
                (name, std::fs::read_to_string(&path).unwrap(), clozes)
            })
        })
        .collect();
    cards.sort();
    cards
}

fn main() -> ExitCode {
    let renderer = Renderer::new();
    let mut cards: Vec<(String, String, bool)> = (0..CARDS)
        .map(|n| {
            let (text, clozes) = made_up(n);
            (format!("made-up {n}"), text, clozes)
        })
        .collect();
    cards.extend(golden());
    // Load the grammars first; that happens once per app run, not per card.
    // Each language's patterns still compile the first time a card uses it,
    // as they do once per app run, so that cost is left in the timings.
    let _ = renderer.render("```rust\nx\n```", false);

    let mut slowest = (Duration::ZERO, String::new());
    let start = Instant::now();
    for (name, text, clozes) in &cards {
        let card_start = Instant::now();
        let html = renderer.render(text, *clozes);
        let took = card_start.elapsed();
        assert!(!html.is_empty() || text.is_empty());
        if took > slowest.0 {
            slowest = (took, name.clone());
        }
    }
    let total = start.elapsed();
    println!(
        "{:<34} {:>10.0} ms   budget {:>7.0} ms",
        format!("rendering {} cards", cards.len()),
        total.as_secs_f64() * 1e3,
        BUDGET.as_secs_f64() * 1e3
    );
    println!("{:<34} {:>10.3} ms   ({})", "slowest card", slowest.0.as_secs_f64() * 1e3, slowest.1);
    if total <= BUDGET {
        println!("Budget met.");
        ExitCode::SUCCESS
    } else {
        println!("Budget MISSED.");
        ExitCode::FAILURE
    }
}
