// SPDX-License-Identifier: AGPL-3.0-or-later
//! The web demo's commands: every command the app registers is answered
//! or refused in plain words, arguments arrive as the page names them, and
//! answers and edits come to what the app's write queue makes of them.

use kata_app::COMMANDS;
use kata_app::commands::demo::{AFTER_WRITES, Demo, NOT_IN_THE_DEMO, ONLY_IN_THE_APP};
use kata_app::commands::{self, CardInput, CommandError};
use kata_core::clock::ManualClock;
use kata_core::event::Op;
use kata_core::ids::EventId;
use kata_core::model::CardKind;
use kata_core::store::Library;
use kata_core::version_vector::VersionVector;
use serde_json::{Value, json};

const T0: i64 = 1_764_800_000_000;

/// The demo over a library in memory with one deck of `cards` basic cards;
/// the cards' ids.
fn demo_with(cards: usize) -> (Demo, Vec<String>) {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let deck = commands::create_deck(&mut lib, "Capitals", None).unwrap();
    let inputs = (0..cards)
        .map(|i| CardInput {
            kind: CardKind::Basic,
            front: format!("Country {i}"),
            back: format!("City {i}"),
            extra: String::new(),
            choices: vec![],
            tags: vec![],
        })
        .collect();
    let ids = commands::add_cards(&mut lib, &deck, inputs).unwrap();
    (Demo::new(lib), ids)
}

fn call(demo: &mut Demo, name: &str, value: Value) -> Value {
    demo.call(name, value).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn review(demo: &mut Demo, card: &str) -> String {
    let queued = call(
        demo,
        "review",
        json!({ "prompt": { "card": card, "key": "front" }, "grade": "good", "mode": "flip", "durationMs": 4000 }),
    );
    queued["ticket"].as_str().unwrap().to_owned()
}

/// The answers written and not undone, by card.
fn answered(demo: Demo) -> Vec<String> {
    let events = demo.into_library().events_since(&VersionVector::default()).unwrap();
    let retracted: Vec<EventId> = events
        .iter()
        .filter_map(|e| match e.op {
            Op::Retract { review } => Some(review),
            _ => None,
        })
        .collect();
    let mut cards: Vec<String> = events
        .iter()
        .filter_map(|e| match &e.op {
            Op::Review(r) if !retracted.contains(&e.id) => Some(r.prompt.card.to_string()),
            _ => None,
        })
        .collect();
    cards.sort();
    cards
}

/// The card's front as shown: its rendered HTML.
fn front_of(demo: &mut Demo, card: &str) -> String {
    call(demo, "card", json!({ "id": card }))["frontHtml"].as_str().unwrap().to_owned()
}

fn seen(demo: &mut Demo, card: &str) -> String {
    call(demo, "card_for_edit", json!({ "id": card }))["seen"].as_str().unwrap().to_owned()
}

fn edit_later(demo: &mut Demo, card: &str, editor: &str, seen: &str, front: &str) -> u64 {
    call(
        demo,
        "edit_card_later",
        json!({ "id": card, "editor": editor, "seen": seen, "edit": { "front": front } }),
    )
    .as_u64()
    .unwrap()
}

#[test]
fn every_command_the_app_registers_is_answered_or_refused_in_plain_words() {
    let (mut demo, _) = demo_with(1);
    for &name in COMMANDS {
        match demo.call(name, json!({})) {
            Err(CommandError::Failed { message }) if NOT_IN_THE_DEMO.contains(&name) => {
                assert_eq!(message, ONLY_IN_THE_APP, "{name}");
            }
            Err(CommandError::Failed { message }) => {
                assert!(!message.starts_with("no command"), "{name} isn't dispatched");
            }
            _ if NOT_IN_THE_DEMO.contains(&name) => panic!("{name} answered, though only the app offers it"),
            _ => {}
        }
    }
}

#[test]
fn the_demo_lists_only_commands_the_app_registers() {
    for name in NOT_IN_THE_DEMO.iter().chain(AFTER_WRITES) {
        assert!(COMMANDS.contains(name), "{name} isn't a command");
    }
    assert!(AFTER_WRITES.iter().all(|name| !NOT_IN_THE_DEMO.contains(name)));
}

#[test]
fn arguments_arrive_named_as_the_page_names_them() {
    let (mut demo, cards) = demo_with(1);
    review(&mut demo, &cards[0]);
    let snake = demo.call(
        "review",
        json!({ "prompt": { "card": cards[0], "key": "front" }, "grade": "good", "mode": "flip", "duration_ms": 4000 }),
    );
    assert!(matches!(snake, Err(CommandError::BadInput { .. })), "{snake:?}");
}

#[test]
fn a_retraction_undoes_its_answer_by_ticket() {
    let (mut demo, cards) = demo_with(2);
    let first = review(&mut demo, &cards[0]);
    review(&mut demo, &cards[1]);
    call(&mut demo, "retract", json!({ "ticket": first }));
    assert_eq!(answered(demo), [cards[1].clone()]);
}

#[test]
fn an_answer_to_a_deleted_card_is_told_gone_once() {
    let (mut demo, cards) = demo_with(2);
    let deck = deck_of(&mut demo, &cards[0]);
    call(&mut demo, "delete_decks", json!({ "ids": [deck] }));
    let gone = review(&mut demo, &cards[0]);
    let state = call(&mut demo, "settle_writes", json!({}));
    assert_eq!(state, json!({ "saving": false, "failed": null, "gone": [gone] }));
    assert_eq!(call(&mut demo, "settle_writes", json!({}))["gone"], json!([]));
}

fn deck_of(demo: &mut Demo, card: &str) -> String {
    call(demo, "card", json!({ "id": card }))["deck"].as_str().unwrap().to_owned()
}

#[test]
fn a_bad_prompt_is_refused_when_sent() {
    let (mut demo, _) = demo_with(1);
    let refused = demo.call(
        "review",
        json!({ "prompt": { "card": "nope", "key": "front" }, "grade": "good", "mode": "flip", "durationMs": 1 }),
    );
    assert!(
        matches!(refused, Err(CommandError::BadId { .. } | CommandError::BadInput { .. })),
        "{refused:?}"
    );
}

#[test]
fn an_edit_waits_for_a_command_the_app_runs_after_its_queue() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "Changed");
    // `card` runs at once in the app too, so it doesn't write the edit.
    assert!(front_of(&mut demo, &cards[0]).contains("Country 0"));
    assert!(demo.has_waiting());
    call(&mut demo, "decks", json!({ "day": { "zone": "UTC", "now": T0 } }));
    assert!(!demo.has_waiting());
    assert!(front_of(&mut demo, &cards[0]).contains("Changed"));
}

#[test]
fn leaving_without_saving_saves_nothing() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "Changed");
    call(&mut demo, "discard_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    assert_eq!(call(&mut demo, "settle_edit", json!({ "id": cards[0], "editor": "editor-a" })), Value::Null);
    assert!(front_of(&mut demo, &cards[0]).contains("Country 0"));
}

/// Saving one editor writes its edits and those queued before them, as
/// the app's queue does, never another editor's later edit, which can
/// still be left unsaved.
#[test]
fn a_flush_leaves_another_editors_later_edit_to_be_discarded() {
    let (mut demo, cards) = demo_with(2);
    let seen_a = seen(&mut demo, &cards[0]);
    let seen_b = seen(&mut demo, &cards[1]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen_a, "Kept");
    edit_later(&mut demo, &cards[1], "editor-b", &seen_b, "Left");
    call(&mut demo, "flush_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    call(&mut demo, "discard_edit", json!({ "id": cards[1], "editor": "editor-b" }));
    assert!(front_of(&mut demo, &cards[0]).contains("Kept"));
    assert!(front_of(&mut demo, &cards[1]).contains("Country 1"));
}

/// Settling one editor, like saving it, never writes another editor's
/// later edit.
#[test]
fn a_settle_leaves_another_editors_later_edit_to_be_discarded() {
    let (mut demo, cards) = demo_with(2);
    let seen_a = seen(&mut demo, &cards[0]);
    let seen_b = seen(&mut demo, &cards[1]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen_a, "Kept");
    edit_later(&mut demo, &cards[1], "editor-b", &seen_b, "Left");
    call(&mut demo, "settle_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    call(&mut demo, "discard_edit", json!({ "id": cards[1], "editor": "editor-b" }));
    assert!(front_of(&mut demo, &cards[0]).contains("Kept"));
    assert!(front_of(&mut demo, &cards[1]).contains("Country 1"));
}

#[test]
fn settling_names_the_last_edit_and_what_came_of_it() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "One");
    let last = edit_later(&mut demo, &cards[0], "editor-a", &seen, "Two");
    let settled = call(&mut demo, "flush_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    assert_eq!(settled["edit"], json!(last));
    assert_eq!(settled["outcome"]["kind"], json!("saved"));
    assert!(front_of(&mut demo, &cards[0]).contains("Two"));
}

/// An editor's next edit, sent before its page heard of its last write,
/// goes on from that write, not as a change made elsewhere (decision 101).
#[test]
fn an_editors_next_edit_goes_on_from_its_own_last_write() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "One");
    call(&mut demo, "browse", json!({ "query": { "text": "" }, "limit": 10 }));
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "Two");
    let settled = call(&mut demo, "settle_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    assert_eq!(settled["outcome"]["kind"], json!("saved"), "{settled}");
    assert!(front_of(&mut demo, &cards[0]).contains("Two"));
}

/// Another editor's change since is still met as one made elsewhere.
#[test]
fn another_editors_change_is_met_as_one_made_elsewhere() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "From A");
    call(&mut demo, "flush_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    edit_later(&mut demo, &cards[0], "editor-b", &seen, "From B");
    let settled = call(&mut demo, "flush_edit", json!({ "id": cards[0], "editor": "editor-b" }));
    assert_eq!(settled["outcome"]["kind"], json!("changedElsewhere"), "{settled}");
}

#[test]
fn a_deleted_cards_waiting_edit_settles_as_gone() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    edit_later(&mut demo, &cards[0], "editor-a", &seen, "Changed");
    // Deleting runs at once in the app too: the edit still waits.
    let deck = deck_of(&mut demo, &cards[0]);
    call(&mut demo, "delete_decks", json!({ "ids": [deck] }));
    let settled = call(&mut demo, "settle_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    assert_eq!(settled["outcome"]["kind"], json!("gone"), "{settled}");
}

/// Edits from the same read, with nothing between, are written once.
#[test]
fn typing_writes_once() {
    let (mut demo, cards) = demo_with(1);
    let seen = seen(&mut demo, &cards[0]);
    for text in ["T", "Ty", "Typ", "Typed"] {
        edit_later(&mut demo, &cards[0], "editor-a", &seen, text);
    }
    call(&mut demo, "flush_edit", json!({ "id": cards[0], "editor": "editor-a" }));
    assert_eq!(card_writes(demo) - card_writes(demo_with(1).0), 1);
}

/// How many changes to a card the library holds.
fn card_writes(demo: Demo) -> usize {
    let events = demo.into_library().events_since(&VersionVector::default()).unwrap();
    events.into_iter().filter(|e| matches!(e.op, Op::SetCard { .. })).count()
}

/// An answer given while an edit of its card waits is written after the
/// edit, as in the app: one to a cloze the edit removed is told gone.
#[test]
fn an_answer_is_written_after_the_edit_before_it() {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let deck = commands::create_deck(&mut lib, "Rivers", None).unwrap();
    let card = CardInput {
        kind: CardKind::Cloze,
        front: "{{c1::Nile}} and {{c2::Amazon}}".into(),
        back: String::new(),
        extra: String::new(),
        choices: vec![],
        tags: vec![],
    };
    let id = commands::add_cards(&mut lib, &deck, vec![card]).unwrap().remove(0);
    let mut demo = Demo::new(lib);
    let seen = seen(&mut demo, &id);
    edit_later(&mut demo, &id, "editor-a", &seen, "{{c1::Nile}} and the Amazon");
    let queued = call(
        &mut demo,
        "review",
        json!({ "prompt": { "card": id, "key": "c2" }, "grade": "good", "mode": "flip", "durationMs": 4000 }),
    );
    let state = call(&mut demo, "settle_writes", json!({}));
    assert_eq!(state["gone"], json!([queued["ticket"]]), "{state}");
}

/// The samples go into a new library only: one whose decks are all
/// archived or deleted (however long ago), or that holds only a
/// collection, is not new.
#[test]
fn a_library_is_new_until_it_has_a_deck_of_any_kind() {
    let lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let mut demo = Demo::new(lib);
    assert!(demo.is_new().unwrap());
    let archived = call(&mut demo, "create_deck", json!({ "name": "Rivers", "collection": null }));
    call(&mut demo, "set_archived", json!({ "kind": "deck", "id": archived, "archived": true }));
    assert!(!demo.is_new().unwrap(), "an archived deck");

    let clock = ManualClock::new(T0);
    let mut demo = Demo::new(Library::open_in_memory(Box::new(clock.clone())).unwrap());
    let deleted = call(&mut demo, "create_deck", json!({ "name": "Rivers", "collection": null }));
    call(&mut demo, "delete_decks", json!({ "ids": [deleted] }));
    assert!(!demo.is_new().unwrap(), "a deck in Recently deleted");
    clock.advance(31 * 24 * 60 * 60 * 1000);
    assert!(!demo.is_new().unwrap(), "a deck Recently deleted has forgotten");

    let mut demo = Demo::new(Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap());
    call(&mut demo, "create_collection", json!({ "name": "Languages" }));
    assert!(!demo.is_new().unwrap(), "a collection with no deck");
}

/// Starting the demo again clears the storage it found, has nothing to
/// clear in a browser with none, and fails, rather than saying it started
/// again, when the storage is there but can't be reached.
#[test]
fn starting_again_fails_when_the_storage_cant_be_reached() {
    use kata_commands::demo::to_clear;
    let none_here = |e: &&str| *e == "no storage";
    assert_eq!(to_clear::<u8, &str>(Ok(7), none_here), Ok(Some(7)));
    assert_eq!(to_clear::<u8, &str>(Err("no storage"), none_here), Ok(None));
    assert_eq!(to_clear::<u8, &str>(Err("held by another worker"), none_here), Err("held by another worker"));
}

/// An edit that can't be written for now (another program holds the
/// library) doesn't stop a read, as the app's reads go on past a failed
/// write, and the queue says why it is stuck until a retry writes it.
#[test]
fn a_read_goes_on_past_an_edit_that_cant_be_written_yet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = Library::open(&path, Box::new(ManualClock::new(T0))).unwrap();
    let deck = commands::create_deck(&mut lib, "Capitals", None).unwrap();
    let card = commands::add_cards(
        &mut lib,
        &deck,
        vec![CardInput {
            kind: CardKind::Basic,
            front: "Country 0".into(),
            back: "City 0".into(),
            extra: String::new(),
            choices: vec![],
            tags: vec![],
        }],
    )
    .unwrap()
    .remove(0);
    let mut demo = Demo::new(lib);
    let seen = seen(&mut demo, &card);
    edit_later(&mut demo, &card, "editor-a", &seen, "Changed");
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let day = json!({ "day": { "zone": "UTC", "now": T0 } });
    assert!(demo.call("decks", day.clone()).is_ok(), "a read stopped on a waiting edit");
    let state = call(&mut demo, "settle_writes", json!({}));
    assert!(state["failed"].is_string(), "{state}");
    // A retry that fails again answers, as the app's does, and the queue
    // still says why; so it does once the stuck edit is typed into again.
    assert!(demo.call("retry_writes", json!({})).is_ok(), "a retry failed the page");
    assert!(call(&mut demo, "settle_writes", json!({}))["failed"].is_string());
    edit_later(&mut demo, &card, "editor-a", &seen, "Changed again");
    assert!(
        call(&mut demo, "settle_writes", json!({}))["failed"].is_string(),
        "typing again hid the failure"
    );
    other.execute_batch("COMMIT").unwrap();
    call(&mut demo, "retry_writes", json!({}));
    assert_eq!(call(&mut demo, "settle_writes", json!({}))["failed"], Value::Null);
    assert!(front_of(&mut demo, &card).contains("Changed again"));
}
