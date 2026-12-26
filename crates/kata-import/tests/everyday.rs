// SPDX-License-Identifier: AGPL-3.0-or-later
//! Everyday inputs (Anki-style fields, CSV, TSV and Quizlet files, notes)
//! with what each reads as. A change to any of them shows here as a list of
//! every input whose reading changed, so each can be judged on its own.
//! Set `KATA_UPDATE_EVERYDAY=1` to write the current readings back after
//! judging them.

use std::collections::{BTreeSet, HashMap};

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
            let planned =
                plan::build_text(&source, &roles, CardKind::Basic, &HashMap::new(), plan::Again::Update);
            let cards: Vec<String> = planned
                .cards
                .iter()
                .map(|c| format!("[{}] / [{}]", c.card.new.front, c.card.new.back))
                .collect();
            format!("header={}\n{}", source.header, cards.join("\n"))
        }
        "notes" => {
            let source = notes::read(input, "n.md");
            let cards: Vec<String> =
                source.cards.iter().map(|c| format!("{:?}: [{}] / [{}]", c.kind, c.front, c.back)).collect();
            format!("skipped={}\n{}", source.skipped, cards.join("\n"))
        }
        other => panic!("no reader for the kind {other}"),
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
    if std::env::var("KATA_UPDATE_EVERYDAY").as_deref() == Ok("1") {
        let mut json = escape_invisibles(&serde_json::to_string_pretty(&cases).unwrap());
        json.push('\n');
        std::fs::write(CASES, json).unwrap();
        return;
    }
    assert!(changed.is_empty(), "{} readings changed:\n{}", changed.len(), changed.join("\n"));
}

/// `json` with each invisible character or direction mark (the ones
/// `scripts/no-invisibles.sh` refuses) written as an escape; it sits only
/// inside strings, where the escape reads back the same.
fn escape_invisibles(json: &str) -> String {
    let invisible = |c: char| {
        matches!(
            c,
            '\u{a0}'
                | '\u{ad}'
                | '\u{61c}'
                | '\u{180e}'
                | '\u{200b}'
                | '\u{200c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
    };
    json.chars()
        .map(|c| if invisible(c) { format!("\\u{:04x}", u32::from(c)) } else { c.to_string() })
        .collect()
}
