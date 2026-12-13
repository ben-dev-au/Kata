// SPDX-License-Identifier: AGPL-3.0-or-later
//! The contract scenarios in `contract/`, told to the core. The app's tests
//! tell the same stories to its made-up library, so the two count alike.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::{device_at, send};
use kata_core::day::Day;
use kata_core::event::{CardField, DeckField, EntityRef};
use kata_core::ids::{CardId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{Ask, EditOutcome, EditStamp, Library, Scope, StudyQuery};
use serde_json::Value;

/// The fields a step sets, as an edit: any of `kind`, `front` and `back`.
fn fields_of(arg: &Value) -> Vec<CardField> {
    let mut fields = Vec::new();
    if let Some(kind) = arg.get("kind") {
        fields.push(CardField::Kind(serde_json::from_value(kind.clone()).unwrap()));
    }
    if let Some(front) = arg.get("front") {
        fields.push(CardField::Front(front.as_str().unwrap().to_owned()));
    }
    if let Some(back) = arg.get("back") {
        fields.push(CardField::Back(back.as_str().unwrap().to_owned()));
    }
    fields
}

/// A page holds this many prompts, so every story reads several.
const PAGE: u32 = 4;
/// When a story starts unless it says: an hour into a UTC day.
const START: &str = "2025-12-03T01:00:00Z";

/// Every scenario file, by name.
fn scenarios() -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract");
    let mut found: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).unwrap();
            (name, serde_json::from_str(&text).unwrap())
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// A story under way: the library, its clock, and what it has made by name and number.
struct Story {
    lib: Library,
    clock: kata_core::clock::ManualClock,
    decks: HashMap<String, DeckId>,
    cards: Vec<CardId>,
    /// Every answer given, in order, for `undo`.
    answers: Vec<kata_core::ids::EventId>,
    /// A second device, made when a story first answers on one.
    elsewhere: Option<(Library, kata_core::clock::ManualClock)>,
    /// The time zone the story's days are in.
    zone: String,
    /// The editor's reads kept by name, each a stamp to save from.
    reads: HashMap<String, EditStamp>,
}

impl Story {
    /// Today in the story's zone, as the clock says now.
    fn day(&self) -> Day {
        use kata_core::clock::WallClock as _;
        Day::in_zone(&self.zone, self.clock.now_ms()).unwrap()
    }

    fn deck(&self, name: &str) -> DeckId {
        self.decks[name]
    }

    fn card(&self, step: &Value) -> CardId {
        self.cards[usize::try_from(step.as_u64().unwrap()).unwrap()]
    }

    fn step(&mut self, step: &Value, at: &str) {
        let (verb, arg) = step.as_object().unwrap().iter().next().unwrap();
        match verb.as_str() {
            "deck" => {
                let name = arg.as_str().unwrap();
                let id = self.lib.create_deck(name, None).unwrap();
                self.decks.insert(name.to_owned(), id);
            }
            "add" => {
                let deck = self.deck(arg["deck"].as_str().unwrap());
                let kind: CardKind = serde_json::from_value(arg["kind"].clone()).unwrap();
                let first = self.cards.len();
                let count = usize::try_from(arg["count"].as_u64().unwrap()).unwrap();
                let cards = (first..first + count)
                    .map(|n| NewCard {
                        kind,
                        front: format!("Q{n}"),
                        back: arg["back"].as_str().map_or_else(|| format!("a{n}"), str::to_owned),
                        extra: String::new(),
                        tags: vec![],
                    })
                    .collect();
                self.cards.extend(self.lib.add_cards(deck, cards).unwrap());
            }
            "answer" => {
                let key = match arg["key"].as_str().unwrap() {
                    "front" => PromptKey::Front,
                    "back" => PromptKey::Back,
                    other => panic!("{at}: no key {other}"),
                };
                let grade: Grade = serde_json::from_value(arg["grade"].clone()).unwrap();
                let prompt = PromptRef { card: self.card(&arg["card"]), key };
                let ms = arg["durationMs"].as_u64().map_or(10_000, |ms| u32::try_from(ms).unwrap());
                let done = self.lib.review(prompt, grade, StudyMode::Flip, ms).unwrap();
                self.answers.push(done.review);
            }
            "answerElsewhere" => self.answer_elsewhere(arg),
            "today" => self.today(arg, at),
            "undo" => {
                let n = usize::try_from(arg.as_u64().unwrap()).unwrap();
                let review = *self.answers.get(n).unwrap_or_else(|| panic!("{at}: no answer {n}"));
                self.lib.retract(review).unwrap();
            }
            "edit" => {
                let card = self.card(&arg["card"]);
                let seen = self.lib.card_for_edit(card).unwrap().unwrap().seen;
                let saved = self.lib.edit_card_if(card, &seen, fields_of(arg)).unwrap();
                assert!(matches!(saved, EditOutcome::Saved { .. }), "{at}: not saved");
            }
            "read" => {
                let seen = self.lib.card_for_edit(self.card(&arg["card"])).unwrap().unwrap().seen;
                self.reads.insert(arg["as"].as_str().unwrap().to_owned(), seen);
            }
            "editFrom" => self.edit_from(arg, at),
            "suspend" => self.lib.edit_card(self.card(arg), vec![CardField::Suspended(true)]).unwrap(),
            "deckField" => {
                let deck = self.deck(arg["deck"].as_str().unwrap());
                let mut fields = Vec::new();
                if let Some(dates) = arg.get("assessments") {
                    fields.push(DeckField::Assessments(serde_json::from_value(dates.clone()).unwrap()));
                }
                if let Some(nice) = arg.get("nice") {
                    fields.push(DeckField::Nice(nice.as_bool().unwrap()));
                }
                self.lib.set_deck(deck, fields).unwrap();
            }
            "setting" => {
                let setting = arg["name"].as_str().unwrap().parse().unwrap();
                self.lib.set_setting(setting, &arg["value"].to_string()).unwrap();
            }
            "nice" => {
                let value = arg["value"].as_bool().unwrap();
                self.lib.edit_card(self.card(&arg["card"]), vec![CardField::Nice(value)]).unwrap();
            }
            "delete" => self.lib.delete(EntityRef::Card(self.card(arg))).unwrap(),
            "wait" => self.clock.advance(arg.as_i64().unwrap()),
            "zone" => arg.as_str().unwrap().clone_into(&mut self.zone),
            "decks" => {
                let rows = self.lib.decks(&self.day()).unwrap();
                for (name, expected) in arg.as_object().unwrap() {
                    let row = rows
                        .iter()
                        .find(|r| r.name == *name)
                        .unwrap_or_else(|| panic!("{at}: no deck {name}"));
                    let row = serde_json::to_value(row).unwrap();
                    for (field, value) in expected.as_object().unwrap() {
                        assert_eq!(&row[field], value, "{at}: {name}.{field}");
                    }
                }
            }
            "study" => self.study(arg, at),
            other => panic!("{at}: no step {other}"),
        }
    }

    /// An edit from the read kept as `arg["read"]`, coming out as
    /// `arg["outcome"]`; a saved one's stamp kept as `arg["as"]`, if given.
    fn edit_from(&mut self, arg: &Value, at: &str) {
        let read = arg["read"].as_str().unwrap();
        let seen = self.reads.get(read).unwrap_or_else(|| panic!("{at}: no read {read}")).clone();
        let outcome = self.lib.edit_card_if(self.card(&arg["card"]), &seen, fields_of(arg)).unwrap();
        let kind = match &outcome {
            EditOutcome::Saved { .. } => "saved",
            EditOutcome::ChangedElsewhere(_) => "changedElsewhere",
            EditOutcome::Gone => "gone",
        };
        assert_eq!(kind, arg["outcome"].as_str().unwrap(), "{at}");
        if let (EditOutcome::Saved { seen }, Some(name)) = (outcome, arg.get("as")) {
            self.reads.insert(name.as_str().unwrap().to_owned(), seen);
        }
    }

    /// An answer from a second device, `at` ms from now, synced each way.
    fn answer_elsewhere(&mut self, arg: &Value) {
        use kata_core::clock::WallClock as _;
        let grade: Grade = serde_json::from_value(arg["grade"].clone()).unwrap();
        let key = arg["key"].as_str().unwrap_or("front").parse().unwrap();
        let prompt = PromptRef { card: self.card(&arg["card"]), key };
        let ms = arg["durationMs"].as_u64().map_or(10_000, |ms| u32::try_from(ms).unwrap());
        let when = self.clock.now_ms() + arg["at"].as_i64().unwrap_or(0);
        let (other, clock) = self.elsewhere.get_or_insert_with(|| device_at(when));
        clock.set(when);
        send(&self.lib, other);
        other.review(prompt, grade, StudyMode::Flip, ms).unwrap();
        send(other, &mut self.lib);
    }

    /// Today's view says what `arg` says.
    fn today(&self, arg: &Value, at: &str) {
        let today = self.lib.today(&self.day()).unwrap();
        let numbers = |prompts: &[PromptRef]| -> Vec<usize> {
            prompts.iter().map(|p| self.cards.iter().position(|c| *c == p.card).unwrap()).collect()
        };
        let expected: Vec<usize> = serde_json::from_value(arg["offered"].clone()).unwrap();
        assert_eq!(numbers(&today.offered), expected, "{at}: offered");
        if let Some(early) = arg.get("early") {
            let expected: Vec<usize> = serde_json::from_value(early.clone()).unwrap();
            assert_eq!(numbers(&today.early), expected, "{at}: early");
        }
        let today = serde_json::to_value(&today).unwrap();
        for (field, value) in arg.as_object().unwrap() {
            assert!(
                ["offered", "early", "budgetMs", "catchingUpDays", "niceWaiting", "holidayUntil", "plans"]
                    .contains(&field.as_str()),
                "{at}: no today key {field}"
            );
            if field == "plans" {
                // Each plan's deck by name.
                let mut expected = value.clone();
                for plan in expected.as_array_mut().unwrap() {
                    let name = plan["deck"].as_str().unwrap().to_owned();
                    plan["deck"] = serde_json::to_value(self.deck(&name)).unwrap();
                }
                assert_eq!(today["plans"], expected, "{at}: plans");
            } else if field == "catchingUpDays" {
                // Read on its own after the counts (decision 107); the
                // counts say whether it has days to say.
                let days = self.lib.catching_up(&self.day()).unwrap();
                assert_eq!(&serde_json::to_value(days).unwrap(), value, "{at}: {field}");
                assert_eq!(today["dueLeftOut"], days.is_some(), "{at}: dueLeftOut");
            } else if field != "offered" && field != "early" {
                assert_eq!(&today[field], value, "{at}: {field}");
            }
        }
    }

    fn study(&self, arg: &Value, at: &str) {
        for key in arg.as_object().unwrap().keys() {
            assert!(
                ["deck", "mode", "cards", "ask", "asks", "cardsAsked", "holding"].contains(&key.as_str()),
                "{at}: no study key {key}"
            );
        }
        let scope = arg["deck"].as_str().map_or(Scope::All, |name| Scope::Deck(self.deck(name)));
        let mode: StudyMode = serde_json::from_value(arg["mode"].clone()).unwrap();
        let cards = arg["cards"].as_u64().map(|n| u32::try_from(n).unwrap());
        let ask: Ask = arg.get("ask").map_or(Ask::Today, |a| serde_json::from_value(a.clone()).unwrap());
        let query = StudyQuery { scope, mode, day: self.day(), cards, ask };
        let asks = u32::try_from(arg["asks"].as_u64().unwrap()).unwrap();
        // Prompts the session already holds (front sides, by card number): no page asks them.
        let mut held: Vec<PromptRef> = arg.get("holding").map_or_else(Vec::new, |numbers| {
            numbers
                .as_array()
                .unwrap()
                .iter()
                .map(|n| PromptRef { card: self.card(n), key: "front".parse().unwrap() })
                .collect()
        });
        let mut page = self.lib.study_holding(&query, None, PAGE, &held).unwrap();
        assert_eq!(page.total, Some(asks), "{at}: the first page's count");
        let mut seen = u32::try_from(page.prompts.len()).unwrap();
        // Nothing is answered, so the session holds every prompt read.
        held.extend(page.prompts.iter().map(|p| p.view.prompt));
        let mut asked: Vec<CardId> = page.prompts.iter().map(|p| p.view.prompt.card).collect();
        let counted = matches!(mode, StudyMode::Flip | StudyMode::Cram) || cards.is_some();
        for _ in 0..1_000 {
            let Some(next) = page.next.clone() else { break };
            page = self.lib.study_holding(&query, Some(&next), PAGE, &held).unwrap();
            held.extend(page.prompts.iter().map(|p| p.view.prompt));
            let left = counted.then_some(asks - seen);
            assert_eq!(page.total, left, "{at}: a later page's count, {seen} in");
            seen += u32::try_from(page.prompts.len()).unwrap();
            asked.extend(page.prompts.iter().map(|p| p.view.prompt.card));
        }
        assert_eq!(page.next, None, "{at}: the pages end");
        assert_eq!(seen, asks, "{at}: prompts asked");
        if let Some(expected) = arg.get("cardsAsked") {
            let mut numbers: Vec<u64> = asked
                .iter()
                .map(|card| {
                    let n = self.cards.iter().position(|c| c == card);
                    u64::try_from(n.unwrap_or_else(|| panic!("{at}: a card the story never made"))).unwrap()
                })
                .collect();
            numbers.sort_unstable();
            numbers.dedup();
            assert_eq!(serde_json::to_value(numbers).unwrap(), *expected, "{at}: cards asked");
        }
    }
}

#[test]
fn the_core_keeps_every_contract_scenario() {
    let all = scenarios();
    assert!(all.len() >= 5, "the scenarios are found");
    for (name, scenario) in all {
        let start: jiff::Timestamp = scenario["start"].as_str().unwrap_or(START).parse().unwrap();
        let (lib, clock) = device_at(start.as_millisecond());
        let mut story = Story {
            lib,
            clock,
            decks: HashMap::new(),
            cards: Vec::new(),
            answers: Vec::new(),
            elsewhere: None,
            zone: scenario["zone"].as_str().unwrap_or("UTC").to_owned(),
            reads: HashMap::new(),
        };
        for (i, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            story.step(step, &format!("{name} step {i}"));
        }
    }
}
