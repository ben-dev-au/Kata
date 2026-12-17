// SPDX-License-Identifier: AGPL-3.0-or-later
//! `kata mcp`, driven as an assistant's client drives it: JSON-RPC messages
//! a line each over standard input and output, against a made-up folder.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use kata_api::LIBRARY_FILE;
use kata_api::config::Config;
use kata_api::lock::LOCK_FILE;
use kata_core::clock::SystemClock;
use kata_core::ids::CardId;
use kata_core::model::{CardKind, NewCard};
use kata_core::settings::Setting;
use kata_core::store::Library;
use serde_json::{Value, json};

const CONNECTIONS_OFF: &str =
    "Kata is open with Connections off. Turn them on in You › Connections, or quit Kata.";
const MODERN: &str = "2026-07-28";

fn library(folder: &Path) -> Library {
    Library::open(&folder.join(LIBRARY_FILE), Box::new(SystemClock)).unwrap()
}

/// A folder with a deck holding one card, and that card's id.
fn seeded() -> (tempfile::TempDir, CardId) {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = library(dir.path());
    let deck = lib.create_deck("Biology", None).unwrap();
    let card = NewCard {
        kind: CardKind::Basic,
        front: "Mitochondria".into(),
        back: "Powerhouse".into(),
        extra: String::new(),
        tags: vec![],
    };
    let id = lib.add_cards(deck, vec![card]).unwrap()[0];
    (dir, id)
}

struct Session {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Session {
    fn start(folder: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kata"))
            .arg("mcp")
            .env("KATA_FOLDER", folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, input, output, next: 1 }
    }

    /// An old-style session, opened with `initialize` by `name`.
    fn opened(folder: &Path, name: &str) -> Self {
        let mut session = Self::start(folder);
        let answer = session.ask(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": name, "version": "1.0"}
            }),
        );
        assert_eq!(answer["result"]["protocolVersion"], "2025-11-25");
        session.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        session
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.input, "{message}").unwrap();
        self.input.flush().unwrap();
    }

    fn line(&mut self) -> String {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        line
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
        message["params"] = params;
        self.send(&message);
        let answer: Value = serde_json::from_str(&self.line()).unwrap();
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }

    /// A tool's result: its text read as JSON when it is JSON, and whether
    /// it was refused.
    fn call(&mut self, tool: &str, arguments: Value) -> (Value, bool) {
        let mut params = json!({"name": tool});
        params["arguments"] = arguments;
        let answer = self.ask("tools/call", params);
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{answer}"));
        let value = serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()));
        (value, result["isError"] == true)
    }

    /// Ends the session as a client does, by closing its input.
    fn end(mut self) -> String {
        drop(self.input);
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut self.output, &mut rest).unwrap();
        assert!(self.child.wait().unwrap().success());
        rest
    }
}

fn modern_meta(version: &str) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": version,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "New Client", "version": "2.0"}
    })
}

#[test]
fn an_old_style_client_initialises_and_lists_six_tools() {
    let (dir, _) = seeded();
    let mut session = Session::start(dir.path());
    let answer = session.ask(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Old"}}),
    );
    assert_eq!(answer["result"]["protocolVersion"], "2025-06-18", "an earlier version it knows is kept");
    assert_eq!(answer["result"]["serverInfo"]["name"], "kata");
    assert!(answer["result"]["capabilities"]["tools"].is_object());
    session.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    assert!(session.ask("ping", json!({}))["result"].is_object());
    let tools = session.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().clone();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["list_decks", "find_cards", "read_card", "add_cards", "edit_card", "create_deck"]);
    for (n, tool) in tools.iter().enumerate() {
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        assert!(tool["description"].as_str().is_some_and(|d| !d.is_empty()));
        assert_eq!(tool["annotations"]["readOnlyHint"], n < 3, "{tool}");
    }
    let later = Session::start(dir.path())
        .ask("initialize", json!({"protocolVersion": "2099-01-01", "capabilities": {}}));
    assert_eq!(later["result"]["protocolVersion"], "2025-11-25", "a version it doesn't know gets its latest");
    assert_eq!(session.end(), "", "a notification gets no answer");
}

#[test]
fn a_new_style_client_discovers() {
    let (dir, _) = seeded();
    let mut session = Session::start(dir.path());
    let found = session.ask("server/discover", json!({"_meta": modern_meta(MODERN)}));
    let result = &found["result"];
    assert_eq!(result["resultType"], "complete");
    assert!(result["supportedVersions"].as_array().unwrap().contains(&json!(MODERN)));
    assert!(result["capabilities"]["tools"].is_object());
    assert_eq!(result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "kata");
    let tools = session.ask("tools/list", json!({"_meta": modern_meta(MODERN)}));
    assert_eq!(tools["result"]["resultType"], "complete");
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 6);
    let call = session
        .ask("tools/call", json!({"_meta": modern_meta(MODERN), "name": "list_decks", "arguments": {}}));
    assert_eq!(call["result"]["resultType"], "complete");
    assert!(call["result"]["content"][0]["text"].as_str().unwrap().contains("Biology"));
    let old = session.ask("tools/list", json!({"_meta": modern_meta("1900-01-01")}));
    assert_eq!(old["error"]["code"], -32022);
    assert!(old["error"]["data"]["supported"].as_array().unwrap().contains(&json!(MODERN)));
    assert_eq!(old["error"]["data"]["requested"], "1900-01-01");
}

#[test]
fn add_cards_arrive_as_drafts_named_for_the_client() {
    let (dir, _) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (added, refused) = session.call("add_cards", json!({
        "deck": "Biology",
        "cards": [{"front": "Ribosome", "back": "Makes protein"}, {"front": "Golgi", "back": "Packs", "tags": ["cell"]}],
        "source": "Cell notes",
        "passage": "Ribosomes make protein; the Golgi packs it."
    }));
    assert!(!refused, "{added}");
    let ids = added["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 2);
    session.end();
    let lib = library(dir.path());
    for id in ids {
        let card = lib.card(id.as_str().unwrap().parse().unwrap()).unwrap().unwrap();
        let note = card.draft.expect("a draft");
        assert_eq!(note.by, "Test Assistant");
        assert_eq!(note.source.as_deref(), Some("Cell notes"));
        assert!(note.passage.unwrap().contains("Golgi"));
    }
}

#[test]
fn with_assistants_cards_straight_in_each_result_says_so() {
    let (dir, id) = seeded();
    library(dir.path()).set_setting(Setting::AssistantCards, "\"straight\"").unwrap();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (added, refused) = session.call(
        "add_cards",
        json!({"deck": "Biology", "cards": [{"front": "Ribosome", "back": "Makes protein"}]}),
    );
    assert!(!refused, "{added}");
    let note = added["note"].as_str().unwrap();
    assert!(note.contains("straight in") && !note.contains("added to Kata's Drafts"), "{note}");
    let (edited, refused) = session.call("edit_card", json!({"id": id.to_string(), "back": "Makes ATP"}));
    assert!(!refused, "{edited}");
    let note = edited["note"].as_str().unwrap();
    assert!(note.starts_with("Changed") && !note.contains("unchanged"), "{note}");
    let (read, _) = session.call("read_card", json!({"id": id.to_string()}));
    assert_eq!(read["back"], "Makes ATP");
    session.end();
}

#[test]
fn an_edit_straight_in_says_so_beside_an_older_waiting_suggestion() {
    let (dir, id) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (waits, _) = session.call("edit_card", json!({"id": id.to_string(), "back": "Makes ATP"}));
    assert!(waits["note"].as_str().unwrap().contains("unchanged"), "{waits}");
    session.end();
    // The person lets assistants' changes go straight in; the older one still waits.
    library(dir.path()).set_setting(Setting::AssistantCards, "\"straight\"").unwrap();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (edited, refused) =
        session.call("edit_card", json!({"id": id.to_string(), "front": "Mitochondrion"}));
    assert!(!refused, "{edited}");
    let note = edited["note"].as_str().unwrap();
    assert!(note.starts_with("Changed") && !note.contains("unchanged"), "{note}");
    // The same field and text the older one waits with: still straight in.
    let (edited, refused) = session.call("edit_card", json!({"id": id.to_string(), "back": "Makes ATP"}));
    assert!(!refused, "{edited}");
    let note = edited["note"].as_str().unwrap();
    assert!(note.starts_with("Changed") && !note.contains("unchanged"), "{note}");
    session.end();
}

/// An edit to what the card already says still waits in Drafts when the
/// person has changes wait, and the answer says so.
#[test]
fn an_edit_the_card_already_holds_says_it_waits() {
    let (dir, id) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (edited, refused) = session.call("edit_card", json!({"id": id.to_string(), "back": "Powerhouse"}));
    assert!(!refused, "{edited}");
    let note = edited["note"].as_str().unwrap();
    assert!(note.starts_with("Suggested") && note.contains("unchanged"), "{note}");
    session.end();
    assert!(library(dir.path()).card(id).unwrap().unwrap().suggestion.is_some(), "it waits in Drafts");
}

/// An edit to a card that is itself a draft changes it at once, and the
/// answer says it still waits to be kept.
#[test]
fn an_edit_to_a_draft_says_the_draft_changed() {
    let (dir, _) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (added, refused) = session.call(
        "add_cards",
        json!({"deck": "Biology", "cards": [{"front": "Ribosome", "back": "Makes protein"}]}),
    );
    assert!(!refused, "{added}");
    let id = added["ids"][0].as_str().unwrap().to_owned();
    let (edited, refused) = session.call("edit_card", json!({"id": id, "back": "Makes proteins"}));
    assert!(!refused, "{edited}");
    let note = edited["note"].as_str().unwrap();
    assert!(note.starts_with("Changed the draft"), "{note}");
    session.end();
    let card = library(dir.path()).card(id.parse().unwrap()).unwrap().unwrap();
    assert_eq!((card.back.as_str(), card.draft.is_some()), ("Makes proteins", true));
}

#[test]
fn edit_card_is_a_suggestion() {
    let (dir, id) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (answer, refused) = session.call("edit_card", json!({"id": id.to_string(), "back": "Makes ATP"}));
    assert!(!refused, "{answer}");
    let (read, _) = session.call("read_card", json!({"id": id.to_string()}));
    assert_eq!(read["back"], "Powerhouse", "the card itself is unchanged");
    session.end();
    let card = library(dir.path()).card(id).unwrap().unwrap();
    assert_eq!(card.back, "Powerhouse");
    let suggestion = card.suggestion.expect("a suggested change");
    assert_eq!(suggestion.back.as_deref(), Some("Makes ATP"));
    assert_eq!(suggestion.note.by, "Test Assistant");
}

#[test]
fn two_thousand_cards_is_an_error_the_model_can_read() {
    let (dir, _) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let cards: Vec<Value> = (0..2_000).map(|n| json!({"front": format!("Q{n}"), "back": "A"})).collect();
    let (answer, refused) = session.call("add_cards", json!({"deck": "Biology", "cards": cards}));
    assert!(refused);
    assert!(answer.as_str().unwrap().contains("500"), "{answer}");
    session.end();
    let lib = library(dir.path());
    let day = kata_core::day::Day::utc(lib.now_ms());
    let biology = lib.decks(&day).unwrap().into_iter().find(|d| d.name == "Biology").unwrap();
    assert_eq!(biology.total, 1, "nothing was added");
}

#[test]
fn an_unknown_tool_is_32602() {
    let (dir, id) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let delete =
        session.ask("tools/call", json!({"name": "delete_cards", "arguments": {"ids": [id.to_string()]}}));
    assert_eq!(delete["error"]["code"], -32602);
    let bad = session.ask("tools/call", json!({"name": "add_cards", "arguments": {"cards": []}}));
    assert_eq!(bad["error"]["code"], -32602, "no deck");
    assert_eq!(session.ask("resources/list", json!({}))["error"]["code"], -32601);
    assert!(library(dir.path()).card(id).unwrap().is_some());
}

#[test]
fn nothing_but_messages_reaches_standard_output() {
    let (dir, _) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    session.call("list_decks", json!({}));
    session.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 9}}));
    writeln!(session.input, "this isn't JSON").unwrap();
    let error: Value = serde_json::from_str(&session.line()).unwrap();
    assert_eq!(error["error"]["code"], -32700);
    assert_eq!(error["id"], Value::Null);
    session.call("find_cards", json!({"query": ""}));
    assert_eq!(session.end(), "", "each request had one answer, the notifications none");
}

#[test]
fn a_long_page_shrinks_to_fit_and_says_how_to_get_the_rest() {
    let (dir, _) = seeded();
    let mut lib = library(dir.path());
    let deck = lib.create_deck("Long", None).unwrap();
    let long = "word ".repeat(39);
    let cards = (0..150)
        .map(|n| NewCard {
            kind: CardKind::Basic,
            front: format!("{n} {long}"),
            back: "b".into(),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, cards).unwrap();
    drop(lib);
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let answer =
        session.ask("tools/call", json!({"name": "find_cards", "arguments": {"query": "deck:Long"}}));
    let text = answer["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.chars().count() <= 20_000, "{}", text.chars().count());
    let page: Value = serde_json::from_str(text).unwrap();
    let shown = page["cards"].as_array().unwrap().len();
    assert!(shown < 150);
    assert_eq!(page["left"], 150 - shown);
    let (next, _) = session.call("find_cards", json!({"query": "deck:Long", "after": page["after"]}));
    assert!(
        next["cards"][0]["front"].as_str().unwrap().starts_with(&format!("{shown} ")),
        "{}",
        next["cards"][0]
    );
}

#[test]
fn the_session_lets_go_of_the_library_once_kata_opens() {
    let (dir, _) = seeded();
    let folder = dir.path();
    let mut session = Session::opened(folder, "Test Assistant");
    let (decks, refused) = session.call("list_decks", json!({}));
    assert!(!refused, "{decks}");
    // Kata opens, Connections off.
    Config { on: false, port: 8765, key: "k".repeat(64), allowed: vec![] }.save(folder).unwrap();
    let lock = File::create(folder.join(LOCK_FILE)).unwrap();
    lock.lock().unwrap();
    let (answer, refused) = session.call("create_deck", json!({"path": "Chemistry"}));
    assert!(refused);
    assert_eq!(answer, CONNECTIONS_OFF);
    // Let go outright: a child another test starts just now shares the
    // open file until it runs its own program, and dropping ours alone
    // would leave the lock held through that copy.
    lock.unlock().unwrap();
    drop(lock);
    let (_, refused) = session.call("create_deck", json!({"path": "Chemistry"}));
    assert!(!refused, "Kata quit: the library again");
}

#[test]
fn editing_its_own_draft_says_the_draft_changed_and_still_waits() {
    let (dir, _) = seeded();
    let mut session = Session::opened(dir.path(), "Test Assistant");
    let (added, _) = session.call(
        "add_cards",
        json!({"deck": "Biology", "cards": [{"front": "Ribosom", "back": "Makes protein"}]}),
    );
    let id = added["ids"][0].as_str().unwrap().to_owned();
    let (edited, refused) = session.call("edit_card", json!({"id": id, "front": "Ribosome"}));
    assert!(!refused, "{edited}");
    let note = edited["note"].as_str().unwrap();
    assert!(note.contains("draft") && note.contains("waits"), "{note}");
    assert!(!note.contains("straight in"), "{note}");
    session.end();
    let card = library(dir.path()).card(id.parse().unwrap()).unwrap().unwrap();
    assert_eq!(card.front, "Ribosome");
    assert!(card.draft.is_some());
}
