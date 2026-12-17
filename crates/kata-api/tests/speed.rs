// SPDX-License-Identifier: AGPL-3.0-or-later
//! The phase's budgets, timed through the local server on a real socket over
//! a 35,000-card made-up library kept in a file: a request about one card
//! within 20 ms, and 1,000 cards in one request within 2 s. Run with
//! `cargo test --release -p kata-api --test speed -- --ignored --nocapture`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use kata_api::anki::Door;
use kata_api::config::Config;
use kata_api::server::{Limits, serve};
use kata_api::{Backend, Caller, Direct, Request};
use kata_core::clock::ManualClock;
use kata_core::store::Library;
use serde_json::{Value, json};

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const DECKS: usize = 35;
const PER_DECK: usize = 1_000;
const ONE_CARD_MS: f64 = 20.0;
const THOUSAND_MS: f64 = 2_000.0;
/// Each one-card request is timed this many times; the median is held to the budget.
const TRIES: usize = 21;

/// Sends `body` to `path` with the key; the reply's body as JSON.
fn post(port: u16, path: &str, body: &str) -> Value {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {KEY}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut got = String::new();
    stream.read_to_string(&mut got).unwrap();
    let (head, rest) = got.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}\n{rest}");
    serde_json::from_str(rest).unwrap()
}

fn kata(port: u16, op: &str, params: &Value) -> Value {
    post(port, &format!("/v1/{op}"), &params.to_string())
}

fn anki(port: u16, action: &str, params: &Value) -> Value {
    let reply =
        post(port, "/", &json!({ "action": action, "version": 6, "key": KEY, "params": params }).to_string());
    assert!(reply["error"].is_null(), "{action}: {reply}");
    reply["result"].clone()
}

/// Milliseconds `f` took.
fn timed(f: impl FnOnce()) -> f64 {
    let start = Instant::now();
    f();
    start.elapsed().as_secs_f64() * 1_000.0
}

/// The median and slowest of `TRIES` runs of `f`, given the try's number.
fn spread(mut f: impl FnMut(usize)) -> (f64, f64) {
    let mut ms: Vec<f64> = (0..TRIES).map(|i| timed(|| f(i))).collect();
    ms.sort_by(f64::total_cmp);
    (ms[TRIES / 2], ms[TRIES - 1])
}

fn basic(deck: &str, front: &str) -> Value {
    json!({ "deckName": deck, "modelName": "Basic", "fields": { "Front": front, "Back": "an answer" }, "tags": ["speed"] })
}

/// A note as Yomitan sends it: its duplicate check spans the whole library.
fn yomitan(deck: &str, front: &str) -> Value {
    let mut note = basic(deck, front);
    note["options"] = json!({ "allowDuplicate": false, "duplicateScope": "collection" });
    note
}

fn cards(prefix: &str, n: usize) -> Value {
    Value::Array(
        (0..n)
            .map(|i| json!({ "kind": "basic", "front": format!("{prefix} {i} of the made-up set"), "back": format!("answer {i}") }))
            .collect(),
    )
}

/// A library in `folder` holding `DECKS` decks of `PER_DECK` cards each.
fn filled(folder: &std::path::Path) -> Arc<Direct> {
    let library =
        Library::open(&folder.join("library.kata"), Box::new(ManualClock::new(1_764_800_000_000))).unwrap();
    let backend = Arc::new(Direct::new(library));
    for d in 0..DECKS {
        let deck = format!("Subject {d}");
        backend.call(&Caller::Cli, Request::CreateDeck { path: deck.clone() }).unwrap();
        let request = serde_json::from_value::<Request>(
            json!({ "op": "addCards", "params": { "deck": deck, "cards": cards(&format!("Term {d}"), PER_DECK) } }),
        )
        .unwrap();
        backend.call(&Caller::Cli, request).unwrap();
    }
    backend
}

#[test]
#[ignore = "builds a 35,000-card library; run in release at the phase gate"]
fn budgets_hold_over_35_000_cards() {
    let dir = tempfile::tempdir().unwrap();
    let backend = filled(dir.path());
    let config = Config { on: true, port: 0, key: KEY.into(), allowed: Vec::new() };
    let server = serve(
        Arc::new(RwLock::new(config)),
        Arc::clone(&backend) as Arc<dyn Backend>,
        Some(Arc::new(Door::default())),
        Limits::DEFAULT,
    )
    .unwrap();
    let port = server.port();
    let found = kata(port, "find", &json!({ "query": "deck:\"Subject 7\" Term", "limit": 1 }));
    let one = found["cards"][0]["id"].as_str().unwrap().to_owned();

    let mut rows: Vec<(&str, f64, f64)> = Vec::new();
    let (m, s) = spread(|i| {
        kata(port, "addCards", &json!({ "deck": "Subject 3", "cards": cards(&format!("Added {i}"), 1) }));
    });
    rows.push(("kata: add one card", m, s));
    let (m, s) = spread(|_| {
        kata(port, "card", &json!({ "id": one }));
    });
    rows.push(("kata: read one card", m, s));
    let (m, s) = spread(|i| {
        kata(port, "editCard", &json!({ "id": one, "edit": { "back": format!("answer, take {i}") } }));
    });
    rows.push(("kata: edit one card", m, s));
    let (m, s) = spread(|i| {
        kata(port, "find", &json!({ "query": format!("\"Term 9 {i}0 \""), "limit": 50 }));
    });
    rows.push(("kata: find a card by its words", m, s));
    let (m, s) = spread(|_| {
        kata(port, "find", &json!({ "query": "deck:\"Subject 12\"", "limit": 50 }));
    });
    rows.push(("kata: first 50 of a 1,000-card deck", m, s));
    let (m, s) = spread(|i| {
        anki(port, "addNote", &json!({ "note": basic("Subject 4", &format!("Note {i}")) }));
    });
    rows.push(("anki: addNote", m, s));
    let (m, s) = spread(|i| {
        anki(
            port,
            "canAddNotesWithErrorDetail",
            &json!({ "notes": [yomitan("Subject 5", &format!("Word {i}"))] }),
        );
    });
    rows.push(("anki: Yomitan's duplicate check, one note", m, s));
    let (m, s) = spread(|i| {
        anki(port, "findNotes", &json!({ "query": format!("\"Term 2 {i}0 \"") }));
    });
    rows.push(("anki: findNotes by words", m, s));

    let mut big: Vec<(&str, f64)> = Vec::new();
    big.push((
        "kata: add 1,000 cards",
        timed(|| {
            kata(port, "addCards", &json!({ "deck": "Subject 30", "cards": cards("Bulk", 1_000) }));
        }),
    ));
    let notes: Vec<Value> = (0..1_000).map(|i| basic("Subject 31", &format!("Bulk note {i}"))).collect();
    big.push((
        "anki: addNotes, 1,000",
        timed(|| {
            anki(port, "addNotes", &json!({ "notes": notes }));
        }),
    ));
    let checks: Vec<Value> = (0..1_000).map(|i| yomitan("Subject 32", &format!("Check {i}"))).collect();
    big.push((
        "anki: canAddNotes, 1,000 across the library",
        timed(|| {
            anki(port, "canAddNotesWithErrorDetail", &json!({ "notes": checks }));
        }),
    ));
    big.push((
        "anki: findNotes, every card",
        timed(|| {
            let all = anki(port, "findNotes", &json!({ "query": "" }));
            assert!(all.as_array().unwrap().len() > DECKS * PER_DECK);
        }),
    ));
    server.stop();

    println!("Over {} cards, through the local server:", DECKS * PER_DECK);
    for (what, median, slowest) in &rows {
        println!("  {what}: median {median:.1} ms, slowest {slowest:.1} ms");
    }
    for (what, ms) in &big {
        println!("  {what}: {ms:.0} ms");
    }
    for (what, median, _) in &rows {
        assert!(*median <= ONE_CARD_MS, "{what}: median {median:.1} ms");
    }
    for (what, ms) in &big {
        assert!(*ms <= THOUSAND_MS, "{what}: {ms:.0} ms");
    }
}
