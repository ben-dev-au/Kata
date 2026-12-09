// SPDX-License-Identifier: AGPL-3.0-or-later
//! The simulator's report: each built-in scenario (or the one named) in each
//! order older prompts can take, over several seeds, one thread each. Run with
//! `cargo run --release -p kata-sim [scenario] [seeds]`.

use std::process::ExitCode;

use kata_core::store::Order;
use kata_sim::scenario::{self, NAMES};
use kata_sim::{Outcome, run_with};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let names: Vec<&str> = if let Some(name) = args.next() {
        let Some(found) = NAMES.iter().find(|n| **n == name) else {
            eprintln!("no scenario {name}; there are {}", NAMES.join(", "));
            return ExitCode::FAILURE;
        };
        vec![found]
    } else {
        NAMES.to_vec()
    };
    // Eight seeds unless given; a count that gives no runs has no report.
    let seeds: u64 = match args.next().map(|s| s.parse::<u64>()) {
        None => 8,
        Some(Ok(n)) if n > 0 => n,
        Some(_) => {
            eprintln!("seeds must be a whole number of 1 or more");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "| Scenario | Order | Minutes a day (mean / most) | Days over the time | Answers a day | Assessments (mean / worst) |"
    );
    println!("|---|---|---|---|---|---|");
    for name in names {
        let scenario = scenario::named(name).expect("a built-in scenario");
        for order in [Order::MostOverdue, Order::MostAtRisk, Order::LeastAtRisk] {
            let outcomes: Vec<Outcome> = std::thread::scope(|s| {
                let runs: Vec<_> = (1..=seeds)
                    .map(|seed| {
                        s.spawn({
                            let scenario = &scenario;
                            move || run_with(scenario, seed, order)
                        })
                    })
                    .collect();
                runs.into_iter().map(|r| r.join().expect("a run")).collect()
            });
            println!("| {name} | {order:?} | {} |", summary(&outcomes, scenario.daily_minutes));
        }
    }
    ExitCode::SUCCESS
}

#[allow(clippy::cast_precision_loss, reason = "means of small counts")]
fn summary(outcomes: &[Outcome], daily_minutes: Option<u32>) -> String {
    let days: Vec<_> = outcomes.iter().flat_map(|o| &o.per_day).filter(|d| d.answered > 0).collect();
    let mean =
        |f: &dyn Fn(&kata_sim::Day) -> f64| days.iter().map(|d| f(d)).sum::<f64>() / days.len().max(1) as f64;
    let most = days.iter().map(|d| d.minutes).fold(0.0, f64::max);
    let over = daily_minutes.map_or_else(
        || "no limit".to_owned(),
        |m| {
            let n = days.iter().filter(|d| d.minutes > f64::from(m) + 1.0).count();
            format!("{:.1}", n as f64 / outcomes.len() as f64)
        },
    );
    let assessed: Vec<f64> =
        outcomes.iter().flat_map(|o| o.assessments.iter().map(|a| a.must_recall)).collect();
    let assessments = if assessed.is_empty() {
        "none".to_owned()
    } else {
        let worst = assessed.iter().copied().fold(1.0, f64::min);
        format!(
            "{:.0}% / {:.0}%",
            100.0 * assessed.iter().sum::<f64>() / assessed.len() as f64,
            100.0 * worst
        )
    };
    format!(
        "{:.1} / {most:.0} | {over} | {:.0} | {assessments}",
        mean(&|d| d.minutes),
        mean(&|d| f64::from(d.answered)),
    )
}
