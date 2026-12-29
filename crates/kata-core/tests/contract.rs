// SPDX-License-Identifier: AGPL-3.0-or-later
//! The contract scenarios in `contract/`, told to the core. The app's tests
//! tell the same stories to its made-up library, so the two count alike.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::{device_at, send};
use kata_core::CoreError;
use kata_core::clock::WallClock as _;
use kata_core::day::Day;
use kata_core::event::{CardField, CollectionField, DeckField, DraftNote, EntityRef, SourceMark, Suggestion};
use kata_core::ids::{CardId, CollectionId, DeckId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{
    Ask, DeleteCounts, EditOutcome, EditStamp, ImportBatch, ImportCard, ImportCollection, ImportReview,
    Library, STUDIED_DAYS, Scope, StudyQuery,
};
use serde_json::{Value, json};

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
    collections: HashMap<String, CollectionId>,
    cards: Vec<CardId>,
    /// Every answer given, in order, for `undo`.
    answers: Vec<kata_core::ids::EventId>,
    /// A second device, made when a story first answers on one.
    elsewhere: Option<(Library, kata_core::clock::ManualClock)>,
    /// The time zone the story's days are in.
    zone: String,
    /// The editor's reads kept by name, each a stamp to save from.
    reads: HashMap<String, EditStamp>,
    /// Rewind points kept by name: the latest change when marked.
    marks: HashMap<String, String>,
}

impl Story {
    /// Today in the story's zone, as the clock says now.
    fn day(&self) -> Day {
        Day::in_zone(&self.zone, self.clock.now_ms()).unwrap()
    }

    fn deck(&self, name: &str) -> DeckId {
        self.decks[name]
    }

    /// An assistant's drafts and suggested changes, and keeping or discarding them.
    fn drafts(&mut self, verb: &str, arg: &Value) {
        let note = DraftNote { by: "an assistant".into(), source: None, passage: None };
        match verb {
            "addDraft" => {
                let deck = self.deck(arg["deck"].as_str().unwrap());
                let kind: CardKind = serde_json::from_value(arg["kind"].clone()).unwrap();
                let first = self.cards.len();
                let count = usize::try_from(arg["count"].as_u64().unwrap()).unwrap();
                let cards = (first..first + count)
                    .map(|n| {
                        let card = NewCard {
                            kind,
                            front: format!("Q{n}"),
                            back: format!("a{n}"),
                            extra: String::new(),
                            tags: vec![],
                        };
                        (card, vec![])
                    })
                    .collect();
                self.cards.extend(self.lib.add_cards_as(deck, cards, Some(&note)).unwrap());
            }
            "suggest" => {
                let text = |key: &str| arg[key].as_str().map(str::to_owned);
                let suggestion = Suggestion {
                    front: text("front"),
                    back: text("back"),
                    extra: None,
                    tags: None,
                    note: note.clone(),
                };
                self.lib.suggest(self.card(&arg["card"]), suggestion).unwrap();
            }
            "keep" | "discard" => {
                let ids: Vec<CardId> = arg.as_array().unwrap().iter().map(|n| self.card(n)).collect();
                if verb == "keep" {
                    self.lib.keep_drafts(&ids).unwrap();
                } else {
                    self.lib.discard_drafts(&ids).unwrap();
                }
            }
            _ => unreachable!("{verb}"),
        }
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
            "import" => self.import(arg, at),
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
            "addDraft" | "suggest" | "keep" | "discard" => self.drafts(verb, arg),
            "deckField" => self.deck_field(arg),
            "setting" => {
                let setting = arg["name"].as_str().unwrap().parse().unwrap();
                self.lib.set_setting(setting, &arg["value"].to_string()).unwrap();
            }
            "nice" => {
                let value = arg["value"].as_bool().unwrap();
                self.lib.edit_card(self.card(&arg["card"]), vec![CardField::Nice(value)]).unwrap();
            }
            "delete" => self.lib.delete(EntityRef::Card(self.card(arg))).unwrap(),
            "restoreCard" => self.lib.restore_deleted(EntityRef::Card(self.card(arg))).unwrap(),
            "move" | "archive" | "deleteTree" | "deleted" | "restore" => self.organise(verb, arg, at),
            "wait" => self.clock.advance(arg.as_i64().unwrap()),
            "zone" => arg.as_str().unwrap().clone_into(&mut self.zone),
            "mark" => {
                let point = self.lib.rewind_points().unwrap().remove(0).key;
                self.marks.insert(arg.as_str().unwrap().to_owned(), point);
            }
            "rewindTo" => {
                let point = &self.marks[arg.as_str().unwrap()];
                self.lib.rewind(point, &|_, _| {}).unwrap();
            }
            "preview" => {
                let p = self.lib.rewind_preview(&self.marks[arg["at"].as_str().unwrap()]).unwrap();
                let got = json!({
                    "answers": p.answers, "restoredAnswers": p.restored_answers, "added": p.added,
                    "deleted": p.deleted, "edits": p.edits, "settings": p.settings,
                });
                for (field, expected) in arg.as_object().unwrap().iter().filter(|(f, _)| *f != "at") {
                    assert_eq!(got[field], *expected, "{at}: preview {field}");
                }
            }
            "deckOrder" => {
                let names: Vec<String> =
                    self.lib.decks(&self.day()).unwrap().into_iter().map(|d| d.name).collect();
                let expected: Vec<String> = serde_json::from_value(arg.clone()).unwrap();
                assert_eq!(names, expected, "{at}: the deck list's order");
            }
            "decks" => self.decks(arg, at, false),
            "hiddenDecks" => self.decks(arg, at, true),
            "stats" => self.stats(arg, at),
            "study" => self.study(arg, at),
            _ => self.sort(verb, arg, at),
        }
    }

    /// Basic cards from a file into the deck named, each with its answers
    /// (`at` from now, so some can be dated after the import began).
    fn import(&mut self, arg: &Value, at: &str) {
        let deck = arg["deck"].as_str().unwrap().to_owned();
        let now = self.clock.now_ms();
        let first = self.cards.len();
        let cards = arg["cards"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let n = first + i;
                let reviews = c["answers"]
                    .as_array()
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .map(|a| ImportReview {
                        key: match a["key"].as_str().unwrap_or("front") {
                            "front" => PromptKey::Front,
                            "back" => PromptKey::Back,
                            other => panic!("{at}: no key {other}"),
                        },
                        grade: serde_json::from_value(a["grade"].clone()).unwrap(),
                        at_ms: now + a["at"].as_i64().unwrap(),
                        duration_ms: 10_000,
                    })
                    .collect();
                ImportCard {
                    matched: None,
                    take_fields: true,
                    keep_edits: false,
                    deck: vec![deck.clone()],
                    here: Vec::new(),
                    new: NewCard {
                        kind: CardKind::Basic,
                        front: format!("Q{n}"),
                        back: format!("a{n}"),
                        extra: String::new(),
                        tags: vec![],
                    },
                    source: Some(SourceMark { id: format!("anki:{n}"), version: 1 }),
                    added: None,
                    suspended: false,
                    reviews,
                }
            })
            .collect();
        let batch = ImportBatch { collection: ImportCollection::New("File".into()), cards, started_ms: now };
        self.lib.import_batch(&batch).unwrap();
        let made = self.lib.sources("anki:").unwrap();
        for n in first..first + batch.cards.len() {
            self.cards.push(made[&format!("anki:{n}")].card);
        }
        let id = self.lib.decks(&self.day()).unwrap().into_iter().find(|d| d.name == deck).unwrap().id;
        self.decks.insert(deck, id);
    }

    /// Moving, archiving, deleting a tree and Recently deleted, by deck name.
    fn organise(&mut self, verb: &str, arg: &Value, at: &str) {
        let named = |this: &Self, key: &str| this.deck(arg[key].as_str().unwrap());
        match verb {
            "move" => {
                let parent = arg["parent"].as_str().map(|name| self.deck(name));
                let moved = self.lib.move_deck(named(self, "deck"), parent, None);
                let refused = arg["refused"].as_bool().unwrap_or(false);
                assert_eq!(matches!(moved, Err(CoreError::InvalidInput(_))), refused, "{at}: {moved:?}");
                if !refused {
                    moved.unwrap();
                }
            }
            "archive" => {
                let deck = EntityRef::Deck(named(self, "deck"));
                self.lib.set_archived(deck, arg["archived"].as_bool().unwrap()).unwrap();
            }
            "deleteTree" => {
                let counts = self.lib.delete_tree(named(self, "deck")).unwrap();
                assert_eq!(
                    serde_json::json!({ "decks": counts.decks, "cards": counts.cards }),
                    serde_json::json!({ "decks": arg["decks"], "cards": arg["cards"] }),
                    "{at}: what it took"
                );
            }
            "deleted" => {
                let listed: Vec<Value> = self
                    .lib
                    .recently_deleted(self.clock.now_ms())
                    .unwrap()
                    .into_iter()
                    .map(|d| serde_json::json!({ "name": d.name, "decks": d.decks, "cards": d.cards }))
                    .collect();
                assert_eq!(&Value::Array(listed), arg, "{at}: Recently deleted");
            }
            _ => {
                let deck = self.deck(arg.as_str().unwrap());
                self.lib.restore_deleted(EntityRef::Deck(deck)).unwrap();
            }
        }
    }

    /// Collections, and changes to several decks at once, each by name.
    fn sort(&mut self, verb: &str, arg: &Value, at: &str) {
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let named = |this: &Self, names: &Value| -> Vec<DeckId> {
            names.as_array().unwrap().iter().map(|n| this.deck(n.as_str().unwrap())).collect()
        };
        let took = |counts: DeleteCounts| {
            let got = json!({ "decks": counts.decks, "cards": counts.cards });
            assert_eq!(got, json!({ "decks": arg["decks"], "cards": arg["cards"] }), "{at}: what it took");
        };
        match verb {
            "collection" => {
                let made = self.lib.create_collection(&text(arg)).unwrap();
                self.collections.insert(text(arg), made);
            }
            "moveDecks" => {
                let decks = named(self, &arg["decks"]);
                if let Some(name) = arg["newCollection"].as_str() {
                    let made = self.lib.move_decks_to_new(&decks, name).unwrap();
                    self.collections.insert(name.to_owned(), made);
                    return;
                }
                let parent = arg["parent"].as_str().map(|name| self.deck(name));
                let into = arg["collection"].as_str().map(|name| self.collections[name]);
                let moved = self.lib.move_decks(&decks, parent, into);
                let refused = arg["refused"].as_bool().unwrap_or(false);
                if refused {
                    assert!(matches!(moved, Err(CoreError::InvalidInput(_))), "{at}: {moved:?}");
                } else {
                    moved.unwrap();
                }
            }
            "renameCollection" => {
                let id = self.collections.remove(arg["collection"].as_str().unwrap()).unwrap();
                self.lib.set_collection(id, vec![CollectionField::Name(text(&arg["to"]))]).unwrap();
                self.collections.insert(text(&arg["to"]), id);
            }
            "archiveDecks" => self.lib.archive_decks(&named(self, arg)).unwrap(),
            "deleteDecks" => took(self.lib.delete_decks(&named(self, &arg["names"])).unwrap()),
            "deleteCollection" => {
                let id = self.collections[arg["collection"].as_str().unwrap()];
                if arg["keepDecks"].as_bool().unwrap() {
                    self.lib.delete(EntityRef::Collection(id)).unwrap();
                    took(DeleteCounts::default());
                } else {
                    took(self.lib.delete_collection(id).unwrap());
                }
            }
            "restoreCollection" => {
                let id = self.collections[arg.as_str().unwrap()];
                self.lib.restore_deleted(EntityRef::Collection(id)).unwrap();
            }
            other => panic!("{at}: no step {other}"),
        }
    }

    /// Sets the deck fields `arg` names: course dates, nice, parent (by
    /// deck name, or `null` for the top) and archived.
    fn deck_field(&mut self, arg: &Value) {
        let deck = self.deck(arg["deck"].as_str().unwrap());
        let mut fields = Vec::new();
        if let Some(dates) = arg.get("assessments") {
            fields.push(DeckField::Assessments(serde_json::from_value(dates.clone()).unwrap()));
        }
        if let Some(nice) = arg.get("nice") {
            fields.push(DeckField::Nice(nice.as_bool().unwrap()));
        }
        if let Some(parent) = arg.get("parent") {
            fields.push(DeckField::Parent(parent.as_str().map(|name| self.deck(name))));
        }
        if let Some(archived) = arg.get("archived") {
            fields.push(DeckField::Archived(archived.as_bool().unwrap()));
        }
        self.lib.set_deck(deck, fields).unwrap();
    }

    /// The stats asked now: cards studied today and yesterday, right first
    /// time, and the prompts due on each of the next 7 days.
    fn stats(&self, arg: &Value, at: &str) {
        let stats = self.lib.stats(&self.day()).unwrap();
        for (field, expected) in arg.as_object().unwrap() {
            match field.as_str() {
                "studiedToday" => {
                    assert_eq!(json!(stats.studied[STUDIED_DAYS - 1]), *expected, "{at}: {field}");
                }
                "studiedYesterday" => {
                    assert_eq!(json!(stats.studied[STUDIED_DAYS - 2]), *expected, "{at}: {field}");
                }
                "rightFirstTime" => {
                    // The core keeps the share as an f32: compare at that precision.
                    #[allow(clippy::cast_possible_truncation)]
                    let expected = expected.as_f64().map(|share| share as f32);
                    assert_eq!(stats.right_first_time, expected, "{at}: {field}");
                }
                "nextWeekPrompts" => {
                    let prompts: Vec<u32> = stats.next_week.iter().map(|d| d.prompts).collect();
                    assert_eq!(json!(prompts), *expected, "{at}: {field}");
                }
                other => panic!("{at}: no stats field {other}"),
            }
        }
    }

    /// The deck list (or with `hidden` the archived decks' list) says what
    /// `arg` says, deck by deck.
    fn decks(&self, arg: &Value, at: &str, hidden: bool) {
        let rows =
            if hidden { self.lib.hidden_decks(&self.day()) } else { self.lib.decks(&self.day()) }.unwrap();
        for (name, expected) in arg.as_object().unwrap() {
            let row = rows.iter().find(|r| r.name == *name);
            // `null`: the deck is left off the list (hidden).
            if expected.is_null() {
                assert!(row.is_none(), "{at}: {name} is listed");
                continue;
            }
            let row = row.unwrap_or_else(|| panic!("{at}: no deck {name}"));
            let parent = row.parent.map(|p| rows.iter().find(|r| r.id == p).map_or("?", |r| r.name.as_str()));
            let mut row = serde_json::to_value(row).unwrap();
            // A parent and a collection are given by name.
            let into = (!row["collection"].is_null()).then(|| {
                let known = self.collections.iter().find(|(_, id)| json!(id) == row["collection"]);
                known.map_or("?", |(name, _)| name.as_str())
            });
            row["parent"] = json!(parent);
            row["collection"] = json!(into);
            for (field, value) in expected.as_object().unwrap() {
                assert_eq!(&row[field], value, "{at}: {name}.{field}");
            }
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
        if let Some(offered) = arg.get("offered") {
            let expected: Vec<usize> = serde_json::from_value(offered.clone()).unwrap();
            assert_eq!(numbers(&today.offered), expected, "{at}: offered");
        }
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
            collections: HashMap::new(),
            cards: Vec::new(),
            answers: Vec::new(),
            elsewhere: None,
            zone: scenario["zone"].as_str().unwrap_or("UTC").to_owned(),
            reads: HashMap::new(),
            marks: HashMap::new(),
        };
        for (i, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            story.step(step, &format!("{name} step {i}"));
        }
    }
}
