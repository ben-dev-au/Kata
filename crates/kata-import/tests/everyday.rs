// SPDX-License-Identifier: AGPL-3.0-or-later
//! Everyday inputs (Anki-style fields, CSV, TSV and Quizlet files, notes)
//! with what each reads as. A change to any of them shows here as a list of
//! every input whose reading changed, so each can be judged on its own.
//! Set `KATA_UPDATE_EVERYDAY=1` to write the current readings back after
//! judging them.

use std::collections::{BTreeSet, HashSet};

use kata_core::model::CardKind;
use kata_import::convert::{ConvertOptions, to_markdown};
use kata_import::{notes, plan, text};
use serde_json::Value;

const CASES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/everyday-cases.json");

fn reading(item: &Value) -> String {
    let input = item["input"].as_str().unwrap();
    match item["kind"].as_str().unwrap() {
        "html" => {
            let media = BTreeSet::from(["heart.png".to_string()]);
            to_markdown(input, &ConvertOptions { media: &media, code_field: false, language_hint: None })
                .markdown
        }
        "text" => {
            let source = text::read(input.as_bytes(), item["name"].as_str().unwrap());
            let roles = text::guess_roles(&source.rows, source.header);
            let planned = plan::build_text(&source, &roles, CardKind::Basic, &HashSet::new());
            let cards: Vec<String> = planned
                .cards
                .iter()
                .map(|c| format!("[{}] / [{}]", c.card.new.front, c.card.new.back))
                .collect();
            format!("header={}\n{}", source.header, cards.join("\n"))
        }
        _ => {
            let source = notes::read(input, "n.md");
            let cards: Vec<String> =
                source.cards.iter().map(|c| format!("{:?}: [{}] / [{}]", c.kind, c.front, c.back)).collect();
            format!("skipped={}\n{}", source.skipped, cards.join("\n"))
        }
    }
}

#[test]
fn everyday_inputs_read_as_they_did() {
    let mut cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(CASES).unwrap()).unwrap();
    let mut changed = Vec::new();
    for case in &mut cases {
        let now = reading(case);
        if case["expected"].as_str() != Some(now.as_str()) {
            changed.push(format!(
                "{} {:?}\n  was: {:?}\n  now: {:?}",
                case["kind"], case["input"], case["expected"], now
            ));
            case["expected"] = Value::String(now);
        }
    }
    if std::env::var_os("KATA_UPDATE_EVERYDAY").is_some() {
        let mut json = serde_json::to_string_pretty(&cases).unwrap();
        json.push('\n');
        std::fs::write(CASES, json).unwrap();
        return;
    }
    assert!(changed.is_empty(), "{} readings changed:\n{}", changed.len(), changed.join("\n"));
}
