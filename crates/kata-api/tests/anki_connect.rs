// SPDX-License-Identifier: AGPL-3.0-or-later
//! The AnkiConnect door, in the shapes its two best-known clients send.
//! Yomitan (a browser extension) sends version 2 with a key and reads bare
//! results; `Obsidian_to_Anki` sends version 6 as `text/plain`, nests `multi`
//! one entry per file, and wants exactly `result` and `error` back. Decks
//! and cards are made up.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock, mpsc};
use std::time::Duration;

use kata_api::anki::Door;
use kata_api::config::Config;
use kata_api::server::{Limits, serve};
use kata_api::{ApiError, Backend, Caller, Direct, Request, Response};
use kata_core::clock::ManualClock;
use kata_core::settings::Setting;
use kata_core::store::Library;
use serde_json::{Value, json};

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const T0: i64 = 1_764_800_000_000;
const YOMITAN: &str = "chrome-extension://likgccmbimhjbgkjambclfkhldnlhbnn";
const OBSIDIAN: &str = "app://obsidian.md";

/// The smallest valid PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x60, 0x00, 0x02, 0x00, 0x00, 0x05, 0x00,
    0x01, 0xE9, 0xFA, 0xDC, 0xD8, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// A version 6 reply always has `result` and `error`, one of them null, and
/// nothing else: a missing key isn't the same as a null one to every client.
fn both_keys(reply: &Value) {
    let keys: Vec<&str> = reply.as_object().map_or_else(Vec::new, |o| o.keys().map(String::as_str).collect());
    assert_eq!(keys.len(), 2, "{reply}");
    assert!(keys.contains(&"result") && keys.contains(&"error"), "{reply}");
}

/// A backend that opens Browse as Kata's window would, keeping the query.
struct Windowed {
    direct: Direct,
    browsed: Mutex<Vec<(String, Option<String>)>>,
}

impl Backend for Windowed {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        if let Request::Browse { query, card } = request {
            self.browsed.lock().unwrap().push((query, card));
            return Ok(Response::Done);
        }
        self.direct.call(caller, request)
    }
}

struct Kata {
    door: Door,
    backend: Arc<Windowed>,
    dir: tempfile::TempDir,
    file: std::path::PathBuf,
}

fn kata() -> Kata {
    kata_set(|_| {})
}

/// A Kata whose library `set` had first.
fn kata_set(set: impl FnOnce(&mut Library)) -> Kata {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("library.kata");
    let mut library = Library::open(&file, Box::new(ManualClock::new(T0))).unwrap();
    set(&mut library);
    let backend = Arc::new(Windowed { direct: Direct::new(library), browsed: Mutex::new(Vec::new()) });
    Kata { door: Door::default(), backend, dir, file }
}

impl Kata {
    /// The reply to `body` from `origin`, listed or not.
    fn raw(&self, body: &str, origin: Option<&str>, listed: bool) -> Value {
        let reply = self.door.answer(body.as_bytes(), origin, listed, KEY, self.backend.as_ref());
        serde_json::from_slice(&reply).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&reply)))
    }

    /// `Obsidian_to_Anki`'s envelope: version 6, no key, its address listed.
    fn obsidian(&self, action: &str, params: Value) -> Value {
        let mut body = json!({ "action": action, "version": 6 });
        body["params"] = params;
        self.raw(&body.to_string(), Some(OBSIDIAN), true)
    }

    /// Yomitan's envelope: version 2 with the key, from an extension.
    fn yomitan(&self, action: &str, params: Value) -> Value {
        let mut body = json!({ "action": action, "version": 2, "key": KEY });
        body["params"] = params;
        self.raw(&body.to_string(), Some(YOMITAN), false)
    }

    /// The result of a version 6 action that must succeed.
    fn ok(&self, action: &str, params: Value) -> Value {
        let reply = self.obsidian(action, params);
        both_keys(&reply);
        assert_eq!(reply["error"], Value::Null, "{action}: {reply}");
        reply["result"].clone()
    }

    fn error(&self, action: &str, params: Value) -> String {
        let reply = self.obsidian(action, params);
        both_keys(&reply);
        assert_eq!(reply["result"], Value::Null, "{action}: {reply}");
        reply["error"].as_str().unwrap_or_else(|| panic!("{action} should fail: {reply}")).to_owned()
    }

    fn card(&self, id: &Value) -> kata_api::CardView {
        let found =
            self.backend.call(&Caller::Cli, Request::CardsByApiId { ids: vec![id.as_i64().unwrap()] });
        match found.unwrap() {
            Response::Cards(mut cards) => cards.remove(0),
            other => panic!("{other:?}"),
        }
    }
}

fn basic(deck: &str, front: &str, back: &str) -> Value {
    json!({ "deckName": deck, "modelName": "Basic", "fields": { "Front": front, "Back": back }, "tags": [] })
}

/// A note as Yomitan sends it, its duplicate check across the library.
fn yomitan_note(deck: &str, front: &str) -> Value {
    json!({
        "deckName": deck,
        "modelName": "Basic",
        "fields": { "Front": front, "Back": "<i>a reading</i>" },
        "tags": ["yomitan"],
        "options": {
            "allowDuplicate": false,
            "duplicateScope": "collection",
            "duplicateScopeOptions": { "deckName": null, "checkChildren": false, "checkAllModels": false }
        }
    })
}

#[test]
fn an_empty_body_says_which_api_this_is() {
    let k = kata();
    assert_eq!(k.raw("", None, false), json!({ "apiVersion": "AnkiConnect v.6" }));
}

#[test]
fn yomitan_version_2_gets_bare_results() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Japanese" }));
    assert_eq!(k.yomitan("version", json!({})), json!(6));
    assert_eq!(k.yomitan("deckNames", json!({})), json!(["Japanese"]));
    assert_eq!(
        k.yomitan("modelNames", json!({})),
        json!(["Basic", "Basic (and reversed card)", "Cloze", "Image Occlusion"])
    );
    assert_eq!(k.yomitan("modelFieldNames", json!({ "modelName": "Cloze" })), json!(["Text", "Back Extra"]));
    // A failure still comes in an envelope, which is how Yomitan tells it apart.
    assert_eq!(
        k.yomitan("modelFieldNames", json!({ "modelName": "Vocab" })),
        json!({ "result": null, "error": "model was not found: Vocab" })
    );
    let without_key = json!({ "action": "deckNames", "version": 2 }).to_string();
    assert_eq!(
        k.raw(&without_key, Some(YOMITAN), false),
        json!({ "result": null, "error": "valid api key must be provided" })
    );
    let asked = json!({ "action": "requestPermission", "version": 2 }).to_string();
    assert_eq!(
        k.raw(&asked, Some(YOMITAN), false),
        json!({ "permission": "granted", "requireApikey": true, "version": 6 })
    );
}

#[test]
fn yomitan_checks_32_entries_with_error_detail() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Japanese" }));
    k.yomitan("addNote", json!({ "note": yomitan_note("Japanese", "犬") }));
    let notes: Vec<Value> =
        (0..32).map(|n| yomitan_note("Japanese", if n == 5 { "犬" } else { "猫" })).collect();
    let checked = k.yomitan("canAddNotesWithErrorDetail", json!({ "notes": notes }));
    let checked = checked.as_array().unwrap();
    assert_eq!(checked.len(), 32);
    assert_eq!(
        checked[5],
        json!({ "canAdd": false, "error": "cannot create note because it is a duplicate" })
    );
    // A word Yomitan lists more than once (homographs, several
    // dictionaries) is addable each time it is asked about.
    for (i, one) in checked.iter().enumerate().filter(|&(i, _)| i != 5) {
        assert_eq!(one, &json!({ "canAdd": true }), "entry {i}");
    }
    let plain = k.yomitan(
        "canAddNotes",
        json!({ "notes": [yomitan_note("Japanese", "犬"), yomitan_note("Nowhere", "鳥")] }),
    );
    assert_eq!(plain, json!([false, false]), "a deck that isn't there can't take it either");
}

#[test]
fn yomitan_adds_a_note_with_a_stored_image() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Japanese" }));
    let stored = k.yomitan(
        "storeMediaFile",
        json!({ "filename": "yomitan_dictionary_media_1.png", "data": kata_api::base64::encode(PNG) }),
    );
    assert_eq!(stored, json!("yomitan_dictionary_media_1.png"));
    let mut note = yomitan_note("Japanese", "犬");
    note["fields"]["Back"] = json!(r#"dog <img src="yomitan_dictionary_media_1.png">"#);
    let id = k.yomitan("addNote", json!({ "note": note }));
    assert!(id.is_i64(), "{id}");
    let card = k.card(&id);
    assert!(card.back.contains("](media/"), "{}", card.back);
    assert!(!card.back.contains("yomitan_dictionary_media_1"), "{}", card.back);
    assert_eq!(card.tags, ["yomitan"]);
    assert_eq!(card.draft, None, "tools' cards go straight in");
}

#[test]
fn yomitan_finds_by_field_and_views_by_nid() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Japanese" }));
    k.ok("createDeck", json!({ "deck": "Other" }));
    let id = k.yomitan("addNote", json!({ "note": yomitan_note("Japanese", "犬") }));
    k.yomitan("addNote", json!({ "note": yomitan_note("Other", "犬") }));
    // As Yomitan writes it: each term quoted, the field's name inside.
    let found = k.yomitan("findNotes", json!({ "query": r#""deck:Japanese" "Front:犬""# }));
    assert_eq!(found, json!([id]));
    let shown = k.yomitan("guiBrowse", json!({ "query": format!("nid:{id}") }));
    assert_eq!(shown, json!([id]));
    // The one card found is shown; Kata's own search can't read `nid:`.
    let card = k.card(&id).id;
    // Several found: Browse, searching the plain words.
    k.yomitan("addNote", json!({ "note": yomitan_note("Japanese", "猫") }));
    let shown = k.yomitan("guiBrowse", json!({ "query": r#"deck:Japanese "reading""# }));
    let several = k.yomitan("findNotes", json!({ "query": "deck:Japanese" }));
    assert_eq!(several.as_array().unwrap().len(), 2);
    assert_eq!(shown.as_array().unwrap().len(), 2, "{shown}");
    k.yomitan("guiBrowse", json!({ "query": "deck:Japanese" }));
    // Nothing found: the search as asked, which finds nothing in Browse
    // too, never an empty one showing every card.
    k.yomitan("guiBrowse", json!({ "query": "nid:999" }));
    // A quoted field term is one term: nothing found, so the search as
    // asked, never a word left over from inside the quotes.
    k.yomitan("guiBrowse", json!({ "query": r#""deck:Japanese" "Front:look up""# }));
    assert_eq!(
        *k.backend.browsed.lock().unwrap(),
        [
            (String::new(), Some(card)),
            ("reading".to_owned(), None),
            (String::new(), None),
            ("nid:999".to_owned(), None),
            (r#""deck:Japanese" "Front:look up""#.to_owned(), None),
        ]
    );
}

#[test]
fn an_unknown_action_is_unsupported_so_yomitan_falls_back() {
    let k = kata();
    for action in ["guiBrowseNote", "apiReflect", "deleteDecks", ""] {
        assert_eq!(
            k.yomitan(action, json!({})),
            json!({ "result": null, "error": "unsupported action" }),
            "{action}"
        );
    }
}

#[test]
fn obsidian_gets_exactly_result_and_error() {
    let k = kata();
    let reply = k.obsidian("deckNamesAndIds", json!({}));
    assert_eq!(reply, json!({ "result": {}, "error": null }));
    let reply = k.obsidian("changeDeck", json!({ "cards": [1], "deck": "Nowhere" }));
    assert_eq!(reply.as_object().unwrap().len(), 2);
    assert_eq!(reply["result"], Value::Null);
    assert_eq!(
        k.obsidian("requestPermission", json!({})),
        json!({ "result": { "permission": "granted", "requireApikey": false, "version": 6 }, "error": null })
    );
}

#[test]
fn obsidian_nested_multi_keeps_each_envelope() {
    let k = kata();
    let file = |deck: &str, front: &str| {
        json!({ "action": "multi", "version": 6, "params": { "actions": [
            { "action": "createDeck", "version": 6, "params": { "deck": deck } },
            { "action": "addNote", "version": 6, "params": { "note": basic(deck, front, "b") } },
            { "action": "addNote", "version": 6, "params": { "note": basic("Nowhere", front, "b") } },
        ] } })
    };
    let reply = k.ok("multi", json!({ "actions": [file("Notes::Week 1", "a"), file("Notes::Week 2", "b")] }));
    let files = reply.as_array().unwrap();
    assert_eq!(files.len(), 2);
    for file in files {
        both_keys(file);
        assert_eq!(file["error"], Value::Null);
        let each = file["result"].as_array().unwrap();
        for one in each {
            both_keys(one);
        }
        assert!(each[0]["result"].is_i64() && each[0]["error"].is_null(), "{file}");
        assert!(each[1]["result"].is_i64() && each[1]["error"].is_null(), "{file}");
        assert_eq!(each[2], json!({ "result": null, "error": "deck was not found: Nowhere" }));
    }
    assert_eq!(k.ok("deckNames", json!({})), json!(["Notes", "Notes::Week 1", "Notes::Week 2"]));
}

#[test]
fn obsidian_text_plain_body_reads() {
    let k = kata();
    let config = Config { on: true, port: 0, key: KEY.into(), allowed: vec![OBSIDIAN.into()] };
    let server = serve(
        Arc::new(RwLock::new(config)),
        Arc::clone(&k.backend) as Arc<dyn Backend>,
        Some(Arc::new(Door::default())),
        Limits::DEFAULT,
    )
    .unwrap();
    let port = server.port();
    let body = json!({ "action": "createDeck", "version": 6, "params": { "deck": "Notes" } }).to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {OBSIDIAN}\r\nContent-Type: text/plain;charset=UTF-8\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut got = String::new();
    stream.read_to_string(&mut got).unwrap();
    server.stop();
    let reply: Value = serde_json::from_str(got.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert!(reply["result"].is_i64() && reply["error"].is_null(), "{reply}");
    assert_eq!(k.ok("deckNames", json!({})), json!(["Notes"]));
}

#[test]
fn obsidian_find_notes_empty_finds_every_card() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "A" }));
    k.ok("createDeck", json!({ "deck": "B" }));
    let a = k.ok("addNote", json!({ "note": basic("A", "one", "x") }));
    let b = k.ok("addNote", json!({ "note": basic("B", "two", "y") }));
    assert_eq!(k.ok("findNotes", json!({ "query": "" })), json!([a, b]));
    assert_eq!(k.ok("findNotes", json!({ "query": "deck:A" })), json!([a]));
    assert_eq!(k.ok("findNotes", json!({ "query": "-deck:A" })), json!([b]));
}

#[test]
fn obsidian_stores_media_by_path_images_only() {
    let k = kata();
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("diagram.png");
    std::fs::write(&image, PNG).unwrap();
    let text = dir.path().join("notes.md");
    std::fs::write(&text, "not an image").unwrap();
    let path = |p: &Path| p.to_str().unwrap().to_owned();
    assert_eq!(
        k.ok("storeMediaFile", json!({ "filename": "diagram.png", "path": path(&image) })),
        json!("diagram.png")
    );
    // Accepted, as Obsidian expects, and not kept.
    assert_eq!(
        k.ok("storeMediaFile", json!({ "filename": "notes.md", "path": path(&text) })),
        json!("notes.md")
    );
    assert!(
        k.error("storeMediaFile", json!({ "filename": "x.png", "path": "relative/x.png" }))
            .contains("full path")
    );
    k.ok("createDeck", json!({ "deck": "Notes" }));
    let id = k.ok("addNote", json!({ "note": basic("Notes", "Q", r#"<img src="diagram.png">"#) }));
    assert!(k.card(&id).back.contains("](media/"), "{}", k.card(&id).back);
}

#[test]
fn a_drawing_is_stored_by_path_however_late_it_starts() {
    let k = kata();
    let dir = tempfile::tempdir().unwrap();
    k.ok("createDeck", json!({ "deck": "Notes" }));
    let starts = [" ".repeat(5_000), format!("<!-- {} -->", "a".repeat(5_000)), String::new()];
    for (i, start) in starts.iter().enumerate() {
        let name = format!("late{i}.svg");
        let file = dir.path().join(&name);
        std::fs::write(&file, format!("{start}<svg><rect/></svg>")).unwrap();
        k.ok("storeMediaFile", json!({ "filename": name, "path": file.to_str().unwrap() }));
        let back = format!("<img src=\"{name}\">");
        let id = k.ok("addNote", json!({ "note": basic("Notes", &name, &back) }));
        assert!(k.card(&id).back.contains("](media/"), "{i}: {}", k.card(&id).back);
    }
}

#[test]
fn a_picture_that_isnt_kept_never_shows_an_earlier_one_of_its_name() {
    let k = kata();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cell.svg");
    std::fs::write(&file, "not a picture").unwrap();
    k.ok("createDeck", json!({ "deck": "Notes" }));
    let sent = [
        json!({ "filename": "cell.svg", "data": kata_api::base64::encode(b"<svg><g></svg>") }),
        json!({ "filename": "cell.svg", "path": file.to_str().unwrap() }),
    ];
    for (i, later) in sent.into_iter().enumerate() {
        let first = kata_api::base64::encode(b"<svg><rect/></svg>");
        k.ok("storeMediaFile", json!({ "filename": "cell.svg", "data": first }));
        assert_eq!(k.ok("storeMediaFile", later), json!("cell.svg"));
        let front = format!("Q{i}");
        let id = k.ok("addNote", json!({ "note": basic("Notes", &front, r#"a <img src="cell.svg">"#) }));
        assert!(!k.card(&id).back.contains("](media/"), "{i}: {}", k.card(&id).back);
    }
}

#[test]
fn a_picture_refused_with_an_error_never_shows_an_earlier_one_of_its_name() {
    let k = kata();
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.svg");
    let large = dir.path().join("large.png");
    let mut bytes = PNG.to_vec();
    bytes.resize(kata_core::store::MEDIA_BYTES + 1, 0);
    std::fs::write(&large, bytes).unwrap();
    k.ok("createDeck", json!({ "deck": "Notes" }));
    let sent = [
        json!({ "filename": "cell.svg", "path": missing.to_str().unwrap() }),
        json!({ "filename": "cell.svg", "path": large.to_str().unwrap() }),
        json!({ "filename": "cell.svg", "data": "not base64!" }),
        json!({ "filename": "cell.svg", "url": "https://example.com/cell.svg" }),
        json!({ "filename": "cell.svg" }),
    ];
    for (i, later) in sent.into_iter().enumerate() {
        let first = kata_api::base64::encode(b"<svg><rect/></svg>");
        k.ok("storeMediaFile", json!({ "filename": "cell.svg", "data": first }));
        assert_ne!(k.error("storeMediaFile", later), "");
        let front = format!("Q{i}");
        let id = k.ok("addNote", json!({ "note": basic("Notes", &front, r#"a <img src="cell.svg">"#) }));
        assert!(!k.card(&id).back.contains("](media/"), "{i}: {}", k.card(&id).back);
    }
}

#[test]
fn obsidian_delete_notes_go_to_recently_deleted() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Notes" }));
    let id = k.ok("addNote", json!({ "note": basic("Notes", "Gone soon", "b") }));
    assert_eq!(k.ok("deleteNotes", json!({ "notes": [id] })), Value::Null);
    assert_eq!(k.ok("findNotes", json!({ "query": "" })), json!([]));
    let lib = Library::open(&k.file, Box::new(ManualClock::new(T0))).unwrap();
    let deleted = lib.recently_deleted(T0).unwrap();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].name, "Gone soon");
}

#[test]
fn ids_are_json_numbers_everywhere() {
    let k = kata();
    let deck = k.ok("createDeck", json!({ "deck": "Notes" }));
    assert!(deck.is_i64());
    assert_eq!(k.ok("deckNamesAndIds", json!({})), json!({ "Notes": deck }));
    let id = k.ok("addNote", json!({ "note": basic("Notes", "Q", "A") }));
    let info = k.ok("notesInfo", json!({ "notes": [id, 7] }));
    assert_eq!(info[0]["noteId"], id);
    assert_eq!(info[0]["cards"], json!([id]));
    assert_eq!(info[0]["modelName"], "Basic");
    assert_eq!(info[0]["fields"]["Front"], json!({ "value": "<p>Q</p>", "order": 0 }));
    assert_eq!(info[1], json!({}), "a note not there");
    assert_eq!(k.ok("findNotes", json!({ "query": "Q" })), json!([id]));
    let by_query = k.ok("notesInfo", json!({ "query": "front:Q" }));
    assert_eq!(by_query[0]["noteId"], id);
    assert_eq!(k.ok("addTags", json!({ "notes": [id], "tags": "biology cells" })), Value::Null);
    assert_eq!(k.ok("getTags", json!({})), json!(["biology", "cells"]));
    // Capitals aside, as Anki reads tags: one already there isn't added again.
    k.ok("addTags", json!({ "notes": [id], "tags": "Biology" }));
    assert_eq!(k.ok("getTags", json!({})), json!(["biology", "cells"]));
    k.ok("removeTags", json!({ "notes": [id], "tags": "Cells" }));
    assert_eq!(k.ok("getTags", json!({})), json!(["biology"]));
    k.ok("createDeck", json!({ "deck": "Other" }));
    assert_eq!(k.ok("changeDeck", json!({ "cards": [id], "deck": "Other" })), Value::Null);
    assert_eq!(k.card(&id).deck_path, "Other");
    k.ok("updateNoteFields", json!({ "note": { "id": id, "fields": { "Back": "<b>new</b>" } } }));
    assert_eq!(k.card(&id).back, "**new**");
}

#[test]
fn duplicates_in_the_deck_and_with_children() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Lang::Verbs" }));
    k.ok("addNote", json!({ "note": basic("Lang::Verbs", "to run", "x") }));
    let into_lang = |scope: &str, children: bool| {
        let mut note = basic("Lang", "to run", "y");
        note["options"] =
            json!({ "duplicateScope": scope, "duplicateScopeOptions": { "checkChildren": children } });
        note
    };
    assert_eq!(k.ok("canAddNotes", json!({ "notes": [into_lang("deck", false)] })), json!([true]));
    assert_eq!(k.ok("canAddNotes", json!({ "notes": [into_lang("deck", true)] })), json!([false]));
    assert_eq!(k.ok("canAddNotes", json!({ "notes": [into_lang("collection", false)] })), json!([false]));
    assert_eq!(
        k.error("addNote", json!({ "note": basic("Lang::Verbs", "<span>to run</span>", "z") })),
        "cannot create note because it is a duplicate",
        "compared after conversion"
    );
    let notes = json!({ "notes": [basic("Lang", "to walk", "a"), basic("Lang::Verbs", "to run", "b")] });
    assert!(k.error("addNotes", notes).contains("cannot create note because it is a duplicate"));
    assert_eq!(k.ok("findNotes", json!({ "query": "front:\"to walk\"" })), json!([]), "all or none");
    assert_eq!(
        k.error("addNote", json!({ "note": basic("Lang", "", "b") })),
        "cannot create note because it is empty"
    );
}

#[test]
fn allow_duplicate_skips_the_check() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "D" }));
    k.ok("addNote", json!({ "note": basic("D", "same", "x") }));
    let mut again = basic("D", "same", "y");
    again["options"] = json!({ "allowDuplicate": true });
    assert!(k.ok("addNote", json!({ "note": again })).is_i64());
    assert_eq!(k.ok("findNotes", json!({ "query": "front:same" })).as_array().unwrap().len(), 2);
}

#[test]
fn a_note_type_kata_lacks_is_refused_by_name() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "D" }));
    let mut note = basic("D", "a", "b");
    note["modelName"] = json!("Japanese (recognition)");
    assert_eq!(k.error("addNote", json!({ "note": note })), "model was not found: Japanese (recognition)");
    let mut cloze = basic("D", "", "");
    cloze["modelName"] = json!("Cloze");
    cloze["fields"] = json!({ "Text": "The {{c1::heart}} pumps", "Back Extra": "<i>organ</i>" });
    let id = k.ok("addNote", json!({ "note": cloze }));
    let card = k.card(&id);
    assert_eq!((card.front.as_str(), card.extra.as_str()), ("The {{c1::heart}} pumps", "*organ*"));
    assert_eq!(
        k.error("addNote", json!({ "note": basic("Nowhere", "a", "b") })),
        "deck was not found: Nowhere"
    );
}

const SHAPES: &str = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:oi=1}}<br>\
    {{c2::image-occlusion:ellipse:left=.6:top=.2:rx=.1:ry=.05:oi=1}}";

/// An image occlusion note, its picture sent first.
fn occlusion(k: &Kata, shapes: &str, image: &str) -> Value {
    k.ok("createDeck", json!({ "deck": "Cells" }));
    k.ok("storeMediaFile", json!({ "filename": "cell.png", "data": kata_api::base64::encode(PNG) }));
    json!({
        "deckName": "Cells", "modelName": "Image Occlusion", "tags": [],
        "fields": { "Occlusion": shapes, "Image": image, "Header": "What is <b>this</b>?", "Back Extra": "<i>A cell</i>", "Comments": "c" }
    })
}

#[test]
fn an_image_occlusion_note_is_a_picture_card_both_ways() {
    let k = kata();
    assert_eq!(
        k.ok("modelFieldNames", json!({ "modelName": "Image Occlusion" })),
        json!(["Occlusion", "Image", "Header", "Back Extra", "Comments"])
    );
    let note = occlusion(&k, SHAPES, r#"<img src="cell.png" alt="A &quot;leaf&quot; &amp; stem">"#);
    let id = k.ok("addNote", json!({ "note": note }));
    let made = k.card(&id);
    assert_eq!(made.kind, kata_core::model::CardKind::Picture);
    let picture = kata_render::Picture::read(&made.front);
    assert_eq!(
        (picture.question.as_str(), picture.boxes.len(), picture.broken.len()),
        ("What is **this**?", 2, 0)
    );
    assert!(picture.image.unwrap().src.starts_with("media/"), "{}", made.front);
    assert_eq!(made.extra, "*A cell*");

    let info = k.ok("notesInfo", json!({ "notes": [id] }));
    assert_eq!(info[0]["modelName"], "Image Occlusion");
    let value = |field: &str| info[0]["fields"][field]["value"].as_str().unwrap().to_owned();
    assert_eq!(value("Header"), "<p>What is <strong>this</strong>?</p>");
    assert_eq!(value("Occlusion"), SHAPES);
    assert!(value("Image").ends_with(r#" alt="A &quot;leaf&quot; &amp; stem">"#), "{}", value("Image"));
    // Sent back as they were read, they change nothing.
    let same = json!({ "Occlusion": value("Occlusion"), "Image": value("Image"), "Header": value("Header") });
    k.ok("updateNoteFields", json!({ "note": { "id": id, "fields": same } }));
    assert_eq!(k.card(&id).front, made.front);
    // One field changed leaves the rest.
    k.ok("updateNoteFields", json!({ "note": { "id": id, "fields": { "Header": "Name it" } } }));
    assert_eq!(k.card(&id).front, made.front.replace("What is **this**?", "Name it"));
}

#[test]
fn fields_sent_back_as_they_were_read_change_nothing() {
    let k = kata();
    let mut picture = occlusion(&k, SHAPES, r#"<img src="cell.png" alt="2*3 [x]">"#);
    picture["fields"]["Header"] = json!(r"Name \(a_1\)");
    let notes = [picture, basic("Cells", r"What is \(a_1\)?", r"\(b_2\) <b>or</b>")];
    for note in notes {
        let id = k.ok("addNote", json!({ "note": note }));
        let made = k.card(&id);
        assert!(made.front.contains("$a_1$"), "{}", made.front);
        let info = k.ok("notesInfo", json!({ "notes": [id] }));
        let fields: serde_json::Map<String, Value> = info[0]["fields"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, field)| (name.clone(), field["value"].clone()))
            .collect();
        k.ok("updateNoteFields", json!({ "note": { "id": id, "fields": fields } }));
        let now = k.card(&id);
        assert_eq!((now.front, now.back, now.extra), (made.front, made.back, made.extra));
    }
}

#[test]
fn fields_sent_back_unchanged_are_no_change_waiting_in_drafts() {
    let made = kata_set(|lib| lib.set_setting(Setting::ToolCards, r#""drafts""#).unwrap());
    made.ok("createDeck", json!({ "deck": "Cells" }));
    let id = made.ok("addNote", json!({ "note": basic("Cells", "A <b>cell</b>", "Small") }));
    let sent =
        |front: &str| json!({ "note": { "id": id, "fields": { "Front": front, "Back": "<p>Small</p>" } } });
    made.ok("updateNoteFields", sent("<p>A <strong>cell</strong></p>"));
}

/// Kata, letting another tool go ahead as soon as a card is first read, and
/// waiting for it a moment.
struct Between<'k> {
    kata: &'k Kata,
    go: Mutex<Option<mpsc::Sender<()>>>,
    done: Mutex<mpsc::Receiver<()>>,
}

impl Backend for Between<'_> {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        let reads = matches!(request, Request::CardsByApiId { .. });
        let answer = self.kata.backend.call(caller, request);
        if let Some(go) = self.go.lock().unwrap().take_if(|_| reads) {
            go.send(()).unwrap();
            // Unanswered when the other waits its turn.
            let _ = self.done.lock().unwrap().recv_timeout(Duration::from_millis(300));
        }
        answer
    }
}

#[test]
fn two_tools_changing_a_note_at_once_both_get_their_change() {
    let k = kata();
    let id = k.ok("addNote", json!({ "note": occlusion(&k, SHAPES, r#"<img src="cell.png">"#) }));
    let change = |fields: Value| {
        json!({ "action": "updateNoteFields", "version": 6, "params": { "note": { "id": id, "fields": fields } } })
            .to_string()
    };
    let one_box = SHAPES.split("<br>").next().unwrap();
    let (first, second) = (change(json!({ "Header": "Name it" })), change(json!({ "Occlusion": one_box })));
    let ((go, gone), (finish, done)) = (mpsc::channel(), mpsc::channel());
    let between = Between { kata: &k, go: Mutex::new(Some(go)), done: Mutex::new(done) };
    std::thread::scope(|threads| {
        let k = &k;
        threads.spawn(move || {
            gone.recv().unwrap();
            assert_eq!(k.raw(&second, Some(OBSIDIAN), true)["error"], Value::Null);
            let _ = finish.send(());
        });
        let reply = k.door.answer(first.as_bytes(), Some(OBSIDIAN), true, KEY, &between);
        assert!(String::from_utf8_lossy(&reply).contains("\"error\":null"));
    });
    let front = k.card(&id).front;
    let picture = kata_render::Picture::read(&front);
    assert_eq!((picture.question.as_str(), picture.boxes.len()), ("Name it", 1), "{front}");
}

#[test]
fn an_image_occlusion_note_kata_cannot_read_is_refused() {
    let k = kata();
    let image = r#"<img src="cell.png">"#;
    let star = "{{c1::image-occlusion:star:left=.1}}";
    for (shapes, image, says) in [
        ("", image, "cannot create note because it is empty"),
        (star, image, "the Occlusion field"),
        (SHAPES, "", "the Image field"),
        (SHAPES, "words", "the Image field"),
        // Never sent, and its name can't be written in a card.
        (SHAPES, r#"<img src="other (1).png">"#, "its picture alone on a line"),
    ] {
        let note = occlusion(&k, shapes, image);
        assert_eq!(k.ok("canAddNotes", json!({ "notes": [note] })), json!([false]), "{shapes} {image}");
        let error = k.error("addNote", json!({ "note": note }));
        assert!(error.contains(says), "{shapes} {image}: {error}");
    }
    let id = k.ok("addNote", json!({ "note": occlusion(&k, SHAPES, image) }));
    let before = k.card(&id).front;
    for fields in [json!({ "Occlusion": star }), json!({ "Image": "" })] {
        k.error("updateNoteFields", json!({ "note": { "id": id, "fields": fields } }));
    }
    assert_eq!(k.card(&id).front, before);
}

#[test]
fn html_fields_arrive_as_markdown() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "D" }));
    k.ok("storeMediaFile", json!({ "filename": "name.png", "data": kata_api::base64::encode(PNG) }));
    let note = basic("D", "<b>bold</b><br>next line", r#"<img src="name.png"> [sound:x.mp3]"#);
    let card = k.card(&k.ok("addNote", json!({ "note": note })));
    assert!(
        card.front.contains("**bold**") && card.front.contains("next line") && !card.front.contains('<'),
        "{}",
        card.front
    );
    assert!(card.back.contains("](media/") && !card.back.contains("sound"), "{}", card.back);
}

#[test]
fn a_url_media_source_is_refused() {
    let k = kata();
    let error = k.error("storeMediaFile", json!({ "filename": "a.png", "url": "https://example.com/a.png" }));
    assert!(error.contains("send the image's bytes as data"), "{error}");
    // Sounds are accepted and not kept, as Yomitan expects.
    assert_eq!(k.ok("storeMediaFile", json!({ "filename": "a.mp3", "data": "SUQz" })), json!("a.mp3"));
}

#[test]
fn multi_children_check_their_own_key() {
    let k = kata();
    let body = json!({ "action": "multi", "version": 6, "key": KEY, "params": { "actions": [
        { "action": "deckNames", "version": 6, "key": KEY },
        { "action": "deckNames", "version": 6 },
        { "action": "deckNames" },
    ] } });
    let reply = k.raw(&body.to_string(), Some(YOMITAN), false);
    assert_eq!(
        reply["result"],
        json!([
            { "result": [], "error": null },
            { "result": null, "error": "valid api key must be provided" },
            { "result": null, "error": "valid api key must be provided" },
        ])
    );
}

#[test]
fn ten_thousand_and_one_actions_are_refused() {
    let k = kata();
    let actions: Vec<Value> = (0..10_001).map(|_| json!({ "action": "version", "version": 6 })).collect();
    let error = k.error("multi", json!({ "actions": actions }));
    assert!(error.contains("10,000"), "{error}");
    let actions: Vec<Value> = (0..10_000).map(|_| json!({ "action": "version", "version": 6 })).collect();
    assert_eq!(k.ok("multi", json!({ "actions": actions })).as_array().unwrap().len(), 10_000);
}

#[test]
fn multi_nested_five_deep_is_refused() {
    let k = kata();
    let nest = |depth: usize| {
        let mut action = json!({ "action": "version", "version": 6 });
        for _ in 0..depth {
            action = json!({ "action": "multi", "version": 6, "params": { "actions": [action] } });
        }
        action
    };
    assert!(k.raw(&nest(4).to_string(), Some(OBSIDIAN), true)["error"].is_null());
    let reply = k.raw(&nest(5).to_string(), Some(OBSIDIAN), true);
    assert!(reply["error"].as_str().unwrap().contains("4 deep"), "{reply}");
}

#[test]
fn a_search_kata_lacks_is_refused_by_name() {
    let k = kata();
    assert_eq!(
        k.error("findNotes", json!({ "query": "prop:ivl>10" })),
        "Kata's search doesn't understand `prop:ivl>10`."
    );
    assert_eq!(
        k.error("findNotes", json!({ "query": "(a or b)" })),
        "Kata's search doesn't understand `(a`."
    );
    assert_eq!(
        k.error("findNotes", json!({ "query": "is:buried" })),
        "Kata's search doesn't understand `is:buried`."
    );
    assert_eq!(k.ok("findNotes", json!({ "query": "tag:none is:new -is:suspended" })), json!([]));
}

#[cfg(unix)]
#[test]
fn a_media_path_that_isnt_a_file_is_refused_without_waiting() {
    let k = kata();
    let fifo = k.dir.path().join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let path = fifo.to_str().unwrap().to_owned();
    let (done, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(done.send(k.error("storeMediaFile", json!({ "filename": "x.png", "path": path }))));
    });
    let refused = answered.recv_timeout(std::time::Duration::from_secs(5)).expect("answered without waiting");
    assert!(refused.contains("isn't a file"), "{refused}");
}

#[test]
fn add_notes_across_decks_adds_none_when_one_is_too_large() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "A" }));
    k.ok("createDeck", json!({ "deck": "B" }));
    let huge = "x".repeat(300 * 1024);
    let refused =
        k.error("addNotes", json!({ "notes": [basic("A", "fine", "y"), basic("B", "big", &huge)] }));
    assert!(refused.contains("256 KB") || refused.contains("too"), "{refused}");
    assert_eq!(k.ok("findNotes", json!({ "query": "" })), json!([]), "all or none");
    assert_eq!(k.ok("canAddNotes", json!({ "notes": [basic("B", "big", &huge)] })), json!([false]));
}

#[test]
fn a_listed_web_page_cant_have_kata_read_a_file_by_path() {
    let k = kata();
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("private.png");
    std::fs::write(&image, PNG).unwrap();
    let image = image.to_str().unwrap().to_owned();
    let missing = dir.path().join("missing.png").to_str().unwrap().to_owned();
    let store = |path: &str, key: Option<&str>| {
        let mut body = json!({ "action": "storeMediaFile", "version": 6,
            "params": { "filename": "x.png", "path": path } });
        if let Some(key) = key {
            body["key"] = json!(key);
        }
        body.to_string()
    };
    let page = Some("http://localhost:3000");
    // From a listed page with no key: refused, the same words whether the
    // file is there or not, so the page learns nothing about the disk.
    let there = k.raw(&store(&image, None), page, true);
    let gone = k.raw(&store(&missing, None), page, true);
    assert!(there["error"].as_str().unwrap().contains("a web page"), "{there}");
    assert_eq!(there, gone);
    // A web page's address in capitals is still a web page's.
    let shouted = k.raw(&store(&image, None), Some("HTTP://LOCALHOST:3000"), true);
    assert_eq!(shouted, gone);
    // A picture in addNote is the same.
    k.ok("createDeck", json!({ "deck": "Notes" }));
    let mut note = basic("Notes", "Q", "A");
    note["picture"] = json!([{ "filename": "x.png", "path": image, "fields": ["Back"] }]);
    let added = k.raw(
        &json!({ "action": "addNote", "version": 6, "params": { "note": note } }).to_string(),
        page,
        true,
    );
    assert!(added["error"].as_str().unwrap().contains("a web page"), "{added}");
    // The same page with the key, and Obsidian (an app, listed), may.
    assert_eq!(k.raw(&store(&image, Some(KEY)), page, true)["result"], "x.png");
    assert_eq!(k.raw(&store(&image, None), Some(OBSIDIAN), true)["result"], "x.png");
}

/// Holds the first add until a second duplicate check has been made (or a
/// second passes), so two adds at once meet as badly as they can.
struct Gated {
    direct: Direct,
    checks: Mutex<u32>,
    checked: std::sync::Condvar,
}

impl Backend for Gated {
    fn call(&self, caller: &Caller, request: Request) -> Result<Response, ApiError> {
        match request {
            Request::Duplicates { .. } => {
                let answer = self.direct.call(caller, request);
                *self.checks.lock().unwrap() += 1;
                self.checked.notify_all();
                answer
            }
            Request::AddCards { .. } => {
                let checks = self.checks.lock().unwrap();
                drop(
                    self.checked
                        .wait_timeout_while(checks, std::time::Duration::from_secs(1), |n| *n < 2)
                        .unwrap(),
                );
                self.direct.call(caller, request)
            }
            other => self.direct.call(caller, other),
        }
    }
}

#[test]
fn two_add_notes_at_once_add_the_front_once() {
    let mut library = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    library.create_deck("Words", None).unwrap();
    let backend =
        Gated { direct: Direct::new(library), checks: Mutex::new(0), checked: std::sync::Condvar::new() };
    let door = Door::default();
    let body = json!({ "action": "addNote", "version": 6, "params": { "note": basic("Words", "hablar", "to speak") } })
        .to_string();
    let replies: Vec<Value> = std::thread::scope(|s| {
        let adds: Vec<_> = (0..2)
            .map(|_| {
                s.spawn(|| {
                    serde_json::from_slice::<Value>(&door.answer(
                        body.as_bytes(),
                        Some(OBSIDIAN),
                        true,
                        KEY,
                        &backend,
                    ))
                    .unwrap()
                })
            })
            .collect();
        adds.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let added = replies.iter().filter(|r| r["error"].is_null()).count();
    assert_eq!(added, 1, "{replies:?}");
    let refused = replies.iter().find(|r| !r["error"].is_null()).unwrap();
    assert!(refused["error"].as_str().unwrap().contains("duplicate"), "{refused}");
}

#[test]
fn notes_differing_only_in_check_children_are_duplicates_across_the_library() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    let note = |children: bool| {
        let mut n = basic("Words", "hablar", "to speak");
        n["options"] =
            json!({ "duplicateScope": "collection", "duplicateScopeOptions": { "checkChildren": children } });
        n
    };
    let refused = k.error("addNotes", json!({ "notes": [note(false), note(true)] }));
    assert!(refused.contains("duplicate"), "{refused}");
    assert_eq!(k.ok("findNotes", json!({ "query": "" })), json!([]));
}

#[test]
fn a_path_two_decks_share_names_the_deck_cards_go_to() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("library.kata");
    let mut library = Library::open(&file, Box::new(ManualClock::new(T0))).unwrap();
    // Two decks can share a name, as after merging two libraries.
    library.create_deck("Words", None).unwrap();
    library.create_deck("Words", None).unwrap();
    let direct = Direct::new(library);
    let Response::Decks(lines) = direct.call(&Caller::Cli, Request::Decks).unwrap() else { panic!() };
    let backend = Arc::new(Windowed { direct, browsed: Mutex::new(Vec::new()) });
    let k = Kata { door: Door::default(), backend, dir, file };
    k.ok("addNote", json!({ "note": basic("Words", "hablar", "to speak") }));
    let find = Request::Find { query: "hablar".into(), after: None, limit: None };
    let Response::Page { cards, .. } = k.backend.call(&Caller::Cli, find).unwrap() else { panic!() };
    let Response::Card(card) =
        k.backend.call(&Caller::Cli, Request::Card { id: cards[0].id.clone() }).unwrap()
    else {
        panic!()
    };
    let landed = lines.iter().find(|d| d.id == card.deck).unwrap().api_id;
    assert_eq!(k.ok("createDeck", json!({ "deck": "Words" })), json!(landed));
    assert_eq!(k.ok("deckNamesAndIds", json!({}))["Words"], json!(landed));
}

#[test]
fn a_picture_sent_with_an_update_isnt_dropped_in_silence() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    let id = k.ok("addNote", json!({ "note": basic("Words", "hablar", "to speak") }));
    let picture = json!([{ "filename": "x.png", "data": kata_api::base64::encode(PNG), "fields": ["Back"] }]);
    let refused = k.error(
        "updateNoteFields",
        json!({ "note": { "id": id, "fields": { "Front": "hablar" }, "picture": picture } }),
    );
    assert!(refused.contains("storeMediaFile"), "{refused}");
}

#[test]
fn an_empty_picture_list_with_an_update_is_nothing_to_refuse() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    let id = k.ok("addNote", json!({ "note": basic("Words", "hablar", "to speak") }));
    let fields = json!({ "Front": "hablar", "Back": "to talk" });
    k.ok(
        "updateNoteFields",
        json!({ "note": { "id": id, "fields": fields, "picture": [], "audio": [], "video": [] } }),
    );
}

#[test]
fn decks_named_alike_but_for_capitals_name_the_deck_cards_go_to() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("library.kata");
    let mut library = Library::open(&file, Box::new(ManualClock::new(T0))).unwrap();
    library.create_deck("Words", None).unwrap();
    library.create_deck("words", None).unwrap();
    library.create_deck("Words", None).unwrap();
    let direct = Direct::new(library);
    let Response::Decks(lines) = direct.call(&Caller::Cli, Request::Decks).unwrap() else { panic!() };
    let backend = Arc::new(Windowed { direct, browsed: Mutex::new(Vec::new()) });
    let k = Kata { door: Door::default(), backend, dir, file };
    k.ok("addNote", json!({ "note": basic("Words", "hablar", "to speak") }));
    let find = Request::Find { query: "hablar".into(), after: None, limit: None };
    let Response::Page { cards, .. } = k.backend.call(&Caller::Cli, find).unwrap() else { panic!() };
    let Response::Card(card) =
        k.backend.call(&Caller::Cli, Request::Card { id: cards[0].id.clone() }).unwrap()
    else {
        panic!()
    };
    let landed = lines.iter().find(|d| d.id == card.deck).unwrap().api_id;
    let names = k.ok("deckNamesAndIds", json!({}));
    assert_eq!(names.as_object().unwrap().len(), 1, "{names}");
    assert_eq!(names.as_object().unwrap().values().next(), Some(&json!(landed)), "{names}");
}

#[test]
fn notes_in_one_batch_see_each_other_whatever_their_scopes_are_called() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    let scoped = |options: Value| {
        let mut n = basic("Words", "hablar", "to speak");
        n["options"] = options;
        n
    };
    let pairs = [
        (
            json!({ "duplicateScope": "deck", "duplicateScopeOptions": { "deckName": "words" } }),
            json!({ "duplicateScope": "deck" }),
        ),
        (json!({ "duplicateScope": "deck" }), json!({})),
        (json!({}), json!({ "duplicateScope": "deck" })),
    ];
    for (first, second) in pairs {
        let refused =
            k.error("addNotes", json!({ "notes": [scoped(first.clone()), scoped(second.clone())] }));
        assert!(refused.contains("duplicate"), "{first} then {second}: {refused}");
    }
    assert_eq!(k.ok("findNotes", json!({ "query": "" })), json!([]));
}

#[test]
fn a_scope_naming_no_deck_finds_no_duplicate_as_ankiconnect_does() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    k.ok("addNote", json!({ "note": basic("Words", "hablar", "to speak") }));
    let mut ghost = basic("Words", "hablar", "to speak");
    ghost["options"] = json!({ "duplicateScope": "deck", "duplicateScopeOptions": { "deckName": "Ghost" } });
    assert_eq!(k.ok("canAddNotes", json!({ "notes": [ghost.clone()] })), json!([true]));
    let checked = basic("Words", "comer", "to eat");
    let mut after = basic("Words", "comer", "to eat");
    after["options"] = ghost["options"].clone();
    k.ok("addNotes", json!({ "notes": [ghost, checked, after] }));
}

#[test]
fn a_batch_refuses_only_what_adding_in_turn_would() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    k.ok("createDeck", json!({ "deck": "Verbs" }));
    let note = |deck: &str, options: Value| {
        let mut n = basic(deck, "hablar", "to speak");
        n["options"] = options;
        n
    };
    let deck_scope = json!({ "duplicateScope": "deck" });
    // Two decks, each looking only in its own: both go in.
    k.ok(
        "addNotes",
        json!({ "notes": [note("Words", deck_scope.clone()), note("Verbs", deck_scope.clone())] }),
    );
    // A second allowed to duplicate goes in.
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    k.ok(
        "addNotes",
        json!({ "notes": [note("Words", json!({})), note("Words", json!({ "allowDuplicate": true }))] }),
    );
    // One allowed in first still counts for a later one that checks.
    let k = kata();
    k.ok("createDeck", json!({ "deck": "Words" }));
    let refused = k.error(
        "addNotes",
        json!({ "notes": [note("Words", json!({ "allowDuplicate": true })), note("Words", json!({}))] }),
    );
    assert!(refused.contains("duplicate"), "{refused}");
}

#[test]
fn a_child_deck_whose_parent_ends_in_a_final_sigma_is_checked() {
    let k = kata();
    k.ok("createDeck", json!({ "deck": "ΟΔΟΣ::Α" }));
    let mut child = basic("ΟΔΟΣ::Α", "hablar", "to speak");
    child["options"] = json!({});
    let mut parent = basic("ΟΔΟΣ", "hablar", "to speak");
    parent["options"] =
        json!({ "duplicateScope": "deck", "duplicateScopeOptions": { "checkChildren": true } });
    let refused = k.error("addNotes", json!({ "notes": [child, parent] }));
    assert!(refused.contains("duplicate"), "{refused}");
}
