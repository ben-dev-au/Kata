// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each operation other apps can ask for, told to a made-up library: what it
//! answers, what it changes, and what it says when it can't.

use std::collections::HashSet;

use kata_api::{
    ApiError, Backend, Caller, CardLine, DeckLine, Direct, FieldName, Request, Response, base64, run,
};
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, DraftNote, EntityRef};
use kata_core::ids::{CardId, api_id};
use kata_core::settings::Setting;
use kata_core::store::Library;
use serde_json::{Value, json};

const T0: i64 = 1_764_800_000_000;

fn library() -> Library {
    Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap()
}

fn assistant() -> Caller {
    Caller::Assistant { name: "Claude Desktop".into() }
}

/// A request as it arrives: JSON, read the way every door reads it.
fn request(op: &str, params: Value) -> Request {
    let mut body = json!({ "op": op });
    body["params"] = params;
    serde_json::from_value(body).unwrap()
}

fn call(lib: &mut Library, caller: &Caller, op: &str, params: Value) -> Result<Response, ApiError> {
    run(lib, caller, request(op, params))
}

fn ok(lib: &mut Library, caller: &Caller, op: &str, params: Value) -> Response {
    call(lib, caller, op, params).unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn decks(lib: &mut Library) -> Vec<DeckLine> {
    match run(lib, &Caller::Cli, Request::Decks).unwrap() {
        Response::Decks(lines) => lines,
        other => panic!("{other:?}"),
    }
}

fn paths(lib: &mut Library) -> Vec<String> {
    decks(lib).into_iter().map(|d| d.path).collect()
}

fn ids(response: Response) -> Vec<String> {
    match response {
        Response::Ids(ids) => ids,
        other => panic!("{other:?}"),
    }
}

fn card_id(id: &str) -> CardId {
    id.parse().unwrap()
}

/// Adds cards to `deck` as `caller`; their ids.
fn add(lib: &mut Library, caller: &Caller, deck: &str, fronts: &[&str]) -> Vec<String> {
    let cards: Vec<Value> =
        fronts.iter().map(|f| json!({ "kind": "basic", "front": f, "back": "A" })).collect();
    ids(ok(lib, caller, "addCards", json!({ "deck": deck, "cards": cards })))
}

fn message(error: &ApiError) -> String {
    error.to_string()
}

#[test]
fn decks_lists_paths_with_collections_first() {
    let mut lib = library();
    let uni = lib.create_collection("Uni").unwrap();
    let biology = lib.create_deck("Biology", Some(uni)).unwrap();
    let week = lib.create_deck("Week 3", None).unwrap();
    lib.move_deck(week, Some(biology), None).unwrap();
    lib.create_deck("Spanish", None).unwrap();
    add(&mut lib, &Caller::Cli, "Uni::Biology::Week 3", &["Q1", "Q2"]);
    let lines = decks(&mut lib);
    let found: HashSet<&str> = lines.iter().map(|d| d.path.as_str()).collect();
    assert_eq!(found, HashSet::from(["Uni::Biology", "Uni::Biology::Week 3", "Spanish"]));
    let line = lines.iter().find(|d| d.path == "Uni::Biology::Week 3").unwrap();
    assert_eq!((line.id.as_str(), line.cards, line.due), (week.to_string().as_str(), 2, 0));
    assert_eq!(line.api_id, api_id(&week.as_uuid()));
}

#[test]
fn create_deck_makes_the_missing_parents() {
    let mut lib = library();
    let made = ids(ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Languages::Spanish::Verbs" })));
    assert_eq!(made.len(), 1, "the deck made last");
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Languages :: French" }));
    let mut found = paths(&mut lib);
    found.sort();
    assert_eq!(found, ["Languages", "Languages::French", "Languages::Spanish", "Languages::Spanish::Verbs"]);
    let verbs = decks(&mut lib).into_iter().find(|d| d.path == "Languages::Spanish::Verbs").unwrap();
    assert_eq!(verbs.id, made[0]);
}

#[test]
fn create_deck_in_a_collection_by_name() {
    let mut lib = library();
    let uni = lib.create_collection("Uni").unwrap();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "uni::Biology" }));
    assert_eq!(paths(&mut lib), ["Uni::Biology"], "no deck named Uni");
    let deck = lib.decks(&kata_core::day::Day::utc(T0)).unwrap().pop().unwrap();
    assert_eq!((deck.collection, deck.parent), (Some(uni), None));
}

#[test]
fn find_pages_with_a_count_left() {
    let mut lib = library();
    lib.create_deck("Cells", None).unwrap();
    let fronts: Vec<String> = (0..7).map(|n| format!("cell {n}")).collect();
    add(&mut lib, &Caller::Cli, "Cells", &fronts.iter().map(String::as_str).collect::<Vec<_>>());
    add(&mut lib, &Caller::Cli, "Cells", &["unrelated"]);
    let mut after: Option<String> = None;
    let mut seen = Vec::new();
    let mut lefts = Vec::new();
    loop {
        let Response::Page { cards, after: next, left } =
            ok(&mut lib, &Caller::Cli, "find", json!({ "query": "cell", "after": after, "limit": 3 }))
        else {
            panic!("a page")
        };
        seen.extend(cards.into_iter().map(|c: CardLine| (c.front, c.deck_path)));
        lefts.push(left);
        after = next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(lefts, [4, 1, 0]);
    assert_eq!(seen.len(), 7);
    assert!(seen.iter().all(|(front, deck)| front.starts_with("cell") && deck == "Cells"));
}

#[test]
fn add_cards_from_an_assistant_arrive_as_drafts() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let draft = json!({ "source": "Week 3 notes", "passage": "Cells divide." });
    let cards = json!([{ "kind": "basic", "front": "What divides?", "back": "Cells" }]);
    let made = ids(ok(
        &mut lib,
        &assistant(),
        "addCards",
        json!({ "deck": "Biology", "cards": cards, "draft": draft }),
    ));
    let detail = lib.card(card_id(&made[0])).unwrap().unwrap();
    let expected = DraftNote {
        by: "Claude Desktop".into(),
        source: Some("Week 3 notes".into()),
        passage: Some("Cells divide.".into()),
    };
    assert_eq!(detail.draft, Some(expected));
    assert_eq!(decks(&mut lib)[0].cards, 0, "not counted until kept");
}

#[test]
fn add_cards_from_the_cli_go_straight_in() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let made = add(&mut lib, &Caller::Cli, "Biology", &["Q"]);
    assert_eq!(lib.card(card_id(&made[0])).unwrap().unwrap().draft, None);
    assert_eq!(decks(&mut lib)[0].cards, 1);
    let tool = Caller::Tool { origin: Some("app://obsidian.md".into()) };
    let made = add(&mut lib, &tool, "Biology", &["From a tool"]);
    assert_eq!(lib.card(card_id(&made[0])).unwrap().unwrap().draft, None, "tools go straight in by default");
}

#[test]
fn the_setting_turns_assistant_drafts_off() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    lib.set_setting(Setting::AssistantCards, r#""straight""#).unwrap();
    lib.set_setting(Setting::ToolCards, r#""drafts""#).unwrap();
    let made = add(&mut lib, &assistant(), "Biology", &["Q"]);
    assert_eq!(lib.card(card_id(&made[0])).unwrap().unwrap().draft, None);
    let tool = Caller::Tool { origin: Some("app://obsidian.md".into()) };
    let made = add(&mut lib, &tool, "Biology", &["Q2"]);
    let note = lib.card(card_id(&made[0])).unwrap().unwrap().draft.unwrap();
    assert_eq!(note.by, "app://obsidian.md");
}

#[test]
fn an_assistant_edit_is_a_suggestion() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let id = add(&mut lib, &Caller::Cli, "Biology", &["Q"]).remove(0);
    let edit = json!({ "id": id, "edit": { "front": "Q, reworded", "tags": ["week_3"] } });
    ok(&mut lib, &assistant(), "editCard", edit);
    let detail = lib.card(card_id(&id)).unwrap().unwrap();
    assert_eq!(detail.front, "Q", "studied as it is");
    let suggestion = detail.suggestion.unwrap();
    assert_eq!((suggestion.front.as_deref(), suggestion.back.as_deref()), (Some("Q, reworded"), None));
    assert_eq!(suggestion.tags, Some(vec!["week_3".to_owned()]));
    assert_eq!(suggestion.note.by, "Claude Desktop");
    ok(&mut lib, &Caller::Cli, "editCard", json!({ "id": id, "edit": { "back": "Mine" } }));
    assert_eq!(lib.card(card_id(&id)).unwrap().unwrap().back, "Mine", "the CLI edits at once");
    let refused = call(&mut lib, &assistant(), "editCard", json!({ "id": id, "edit": { "nice": true } }));
    assert!(matches!(refused, Err(ApiError::BadInput(_))), "{refused:?}");
}

/// An app from before drafts were told apart answers an edit with where
/// it went alone: read as no draft, not as an error after the edit is in.
#[test]
fn an_edit_answered_by_an_older_app_reads_as_no_draft() {
    let params = json!({ "id": "c-1", "edit": { "back": "B" } });
    let read = Response::read(&request("editCard", params), json!({ "waits": true }));
    assert_eq!(read.unwrap(), Response::Edited { waits: true, draft: false });
}

#[test]
fn an_edit_answers_where_it_went_and_whether_the_card_is_a_draft() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let card = add(&mut lib, &Caller::Cli, "Biology", &["Q"]).remove(0);
    let draft = add(&mut lib, &assistant(), "Biology", &["D"]).remove(0);
    let mut edit = |caller: &Caller, id: &str| {
        let params = json!({ "id": id, "edit": { "back": "B" } });
        let answer = ok(&mut lib, caller, "editCard", params.clone());
        let wire = serde_json::to_value(&answer).unwrap();
        assert_eq!(Response::read(&request("editCard", params), wire.clone()).unwrap(), answer, "{wire}");
        wire
    };
    assert_eq!(edit(&assistant(), &card), json!({ "waits": true, "draft": false }));
    assert_eq!(edit(&assistant(), &draft), json!({ "waits": true, "draft": true }));
    assert_eq!(edit(&Caller::Cli, &card), json!({ "waits": false, "draft": false }));
    assert_eq!(edit(&Caller::Cli, &draft), json!({ "waits": false, "draft": true }));
    lib.set_setting(Setting::AssistantCards, r#""straight""#).unwrap();
    let params = json!({ "id": card, "edit": { "back": "B2" } });
    assert_eq!(
        ok(&mut lib, &assistant(), "editCard", params),
        Response::Edited { waits: false, draft: false }
    );
}

#[test]
fn keep_and_discard_through_the_api() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let made = add(&mut lib, &assistant(), "Biology", &["D1", "D2", "D3"]);
    let Response::Counts(kept) = ok(&mut lib, &Caller::Cli, "keep", json!({ "ids": [made[0]] })) else {
        panic!()
    };
    assert_eq!(kept.drafts, 1);
    let Response::Counts(gone) = ok(&mut lib, &Caller::Cli, "discard", json!({ "ids": [made[1], made[2]] }))
    else {
        panic!()
    };
    assert_eq!(gone.drafts, 2);
    assert_eq!(decks(&mut lib)[0].cards, 1);
}

#[test]
fn delete_cards_is_one_recently_deleted_entry() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let made = add(&mut lib, &Caller::Cli, "Biology", &["Q1", "Q2", "Q3"]);
    ok(&mut lib, &Caller::Cli, "deleteCards", json!({ "ids": [made[0], made[1]] }));
    assert_eq!(lib.recently_deleted(T0).unwrap().len(), 1);
    assert_eq!(decks(&mut lib)[0].cards, 1);
}

#[test]
fn greek_tags_are_one_whichever_sigma_ends_them() {
    let mut lib = library();
    lib.create_deck("Nouns", None).unwrap();
    let cards = json!([{ "kind": "basic", "front": "Q", "back": "A", "tags": ["ΟΣ", "keep"] }]);
    let id =
        ids(ok(&mut lib, &Caller::Cli, "addCards", json!({ "deck": "Nouns", "cards": cards }))).remove(0);
    ok(&mut lib, &Caller::Cli, "setTags", json!({ "ids": [id], "add": ["οσ"] }));
    assert_eq!(lib.card(card_id(&id)).unwrap().unwrap().tags, ["ΟΣ", "keep"]);
    ok(&mut lib, &Caller::Cli, "setTags", json!({ "ids": [id], "remove": ["οσ"] }));
    assert_eq!(lib.card(card_id(&id)).unwrap().unwrap().tags, ["keep"]);
}

#[test]
fn set_tags_adds_and_removes() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let cards = json!([{ "kind": "basic", "front": "Q", "back": "A", "tags": ["old", "keep"] }]);
    let id =
        ids(ok(&mut lib, &Caller::Cli, "addCards", json!({ "deck": "Biology", "cards": cards }))).remove(0);
    ok(&mut lib, &Caller::Cli, "setTags", json!({ "ids": [id], "add": ["new", "keep"], "remove": ["old"] }));
    assert_eq!(lib.card(card_id(&id)).unwrap().unwrap().tags, ["keep", "new"]);
    let Response::Tags(tags) = ok(&mut lib, &Caller::Cli, "tags", Value::Null) else { panic!() };
    assert_eq!(tags, ["keep", "new"]);
    let refused = call(&mut lib, &Caller::Cli, "setTags", json!({ "ids": [id], "add": ["two words"] }));
    assert!(matches!(refused, Err(ApiError::BadInput(_))), "{refused:?}");
}

#[test]
fn move_cards_moves_them() {
    let mut lib = library();
    lib.create_deck("From", None).unwrap();
    let to = lib.create_deck("To", None).unwrap();
    let made = add(&mut lib, &Caller::Cli, "From", &["Q1", "Q2"]);
    ok(&mut lib, &Caller::Cli, "moveCards", json!({ "ids": made, "deck": "To" }));
    assert!(made.iter().all(|id| lib.card(card_id(id)).unwrap().unwrap().deck == to));
}

#[test]
fn duplicates_are_flagged_in_the_deck_and_inside_it() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Top::Inner" }));
    add(&mut lib, &Caller::Cli, "Top", &["top"]);
    add(&mut lib, &Caller::Cli, "Top::Inner", &["inner"]);
    let flags = |lib: &mut Library, params: Value| match ok(lib, &Caller::Cli, "duplicates", params) {
        Response::Flags(flags) => flags,
        other => panic!("{other:?}"),
    };
    let fronts = json!(["top", "inner", "neither"]);
    assert_eq!(flags(&mut lib, json!({ "fronts": fronts, "deck": "Top" })), [true, false, false]);
    assert_eq!(
        flags(&mut lib, json!({ "fronts": fronts, "deck": "Top", "children": true })),
        [true, true, false]
    );
    assert_eq!(flags(&mut lib, json!({ "fronts": fronts })), [true, true, false]);
}

#[test]
fn add_media_keeps_an_image_and_refuses_other_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    let png = [&b"\x89PNG\r\n\x1a\n"[..], &[0; 32]].concat();
    let Response::Media { link } =
        ok(&mut lib, &Caller::Cli, "addMedia", json!({ "name": "cell.png", "bytes": base64::encode(&png) }))
    else {
        panic!()
    };
    assert!(link.starts_with("media/"), "{link}");
    let refused =
        call(&mut lib, &Caller::Cli, "addMedia", json!({ "name": "x.mp3", "bytes": base64::encode(b"ID3") }));
    assert!(message(&refused.unwrap_err()).contains("PNG, JPEG, GIF, WebP and SVG"));
}

#[test]
fn a_picture_card_that_could_not_be_studied_is_refused_with_the_reason() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Cells" }));
    let shape = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1}}";
    let good = format!("Which?\n\n![](media/a.png)\n\n{shape}");
    let broken = format!("{good}\n{{{{c2::image-occlusion:star:left=.1}}}}");
    let bad = [
        (shape.to_owned(), "its picture alone on a line"),
        ("![](media/a.png)".to_owned(), "a box for each part"),
        (
            "![](media/a.png)\n\n{{c0::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1}}".to_owned(),
            "a box for each part",
        ),
        (broken, "can't read this box: `{{c2::image-occlusion:star"),
    ];
    let one = |front: &str| json!({ "deck": "Cells", "cards": [{ "kind": "picture", "front": front, "back": "" }] });
    let id = ids(ok(&mut lib, &Caller::Cli, "addCards", one(&good))).remove(0);
    for caller in [Caller::Cli, assistant()] {
        for (front, says) in &bad {
            let refused = message(&call(&mut lib, &caller, "addCards", one(front)).unwrap_err());
            assert!(refused.contains(says), "{front}: {refused}");
            let refused = message(
                &call(&mut lib, &caller, "editCard", json!({ "id": id, "edit": { "front": front } }))
                    .unwrap_err(),
            );
            assert!(refused.contains(says), "{front}: {refused}");
        }
    }
    // A plain card can't become one without a picture; one already here takes other changes.
    let plain = add(&mut lib, &Caller::Cli, "Cells", &["Q"]).remove(0);
    call(&mut lib, &Caller::Cli, "editCard", json!({ "id": plain, "edit": { "kind": "picture" } }))
        .unwrap_err();
    ok(&mut lib, &Caller::Cli, "editCard", json!({ "id": id, "edit": { "extra": "More" } }));
}

#[test]
fn a_picture_card_with_a_broken_box_takes_a_change_that_breaks_no_more() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Cells" }));
    let shape = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1}}";
    let star = |n: u8| format!("{{{{c{n}::image-occlusion:star:left=.1}}}}");
    let good = format!("Wich?\n\n![](media/a.png)\n\n{shape}");
    let cards = json!({ "deck": "Cells", "cards": [{ "kind": "picture", "front": good, "back": "" }] });
    let id = ids(ok(&mut lib, &Caller::Cli, "addCards", cards)).remove(0);
    // Broken by hand in Kata, which takes what is typed and says so.
    let front = format!("{good}\n{}", star(2));
    lib.edit_card(id.parse().unwrap(), vec![CardField::Front(front.clone())]).unwrap();
    let mut edit = |front: &str| {
        call(&mut lib, &Caller::Cli, "editCard", json!({ "id": id, "edit": { "front": front } }))
    };
    let refused = message(&edit(&format!("{front}\n{}", star(3))).unwrap_err());
    assert!(refused.contains("{{c3::image-occlusion:star"), "{refused}");
    let refused = message(&edit(&front.replace("![](media/a.png)", "")).unwrap_err());
    assert!(refused.contains("its picture alone"), "{refused}");
    edit(&front.replace("Wich", "Which")).unwrap();
    edit(&good).unwrap();
    edit(&front).unwrap_err();
}

#[test]
fn a_drawing_too_large_once_written_anew_is_refused_for_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    let svg = format!("<svg><text>{}</text></svg>", ">".repeat(kata_core::store::MEDIA_BYTES / 2));
    let bytes = base64::encode(svg.as_bytes());
    let refused = call(&mut lib, &Caller::Cli, "addMedia", json!({ "name": "x.svg", "bytes": bytes }));
    assert_eq!(refused.unwrap_err(), ApiError::TooLarge { field: FieldName::Image });
}

#[test]
fn import_plans_and_applies_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("verbs.tsv");
    std::fs::write(&file, "hablar\tto speak\ncomer\tto eat\n").unwrap();
    let mut lib = library();
    let Response::Imported(done) = ok(&mut lib, &Caller::Cli, "import", json!({ "path": file })) else {
        panic!()
    };
    assert_eq!((done.added, done.updated), (2, 0));
    let Response::Page { cards, .. } = ok(&mut lib, &Caller::Cli, "find", json!({ "query": "hablar" }))
    else {
        panic!()
    };
    assert_eq!(cards.len(), 1);
    let Response::Imported(again) =
        ok(&mut lib, &Caller::Cli, "import", json!({ "path": file, "how": "addNewOnly" }))
    else {
        panic!()
    };
    assert_eq!(again.added, 0, "the same rows come in once");
    let refused = call(&mut lib, &Caller::Cli, "import", json!({ "path": dir.path().join("notes.pdf") }));
    assert!(message(&refused.unwrap_err()).contains("can't read this kind of file"));
}

#[test]
fn an_import_says_how_many_cards_it_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("verbs.tsv");
    std::fs::write(&file, "hablar\tto speak\ncomer\t\nvivir\t\n").unwrap();
    let mut lib = library();
    for (added, how) in [(1, "update"), (0, "addNewOnly")] {
        let Response::Imported(done) =
            ok(&mut lib, &Caller::Cli, "import", json!({ "path": file, "how": how }))
        else {
            panic!()
        };
        // One that came in before isn't left out.
        assert_eq!((done.added, done.skipped), (added, 2), "{how}");
    }
}

#[test]
fn browse_needs_the_window() {
    let mut lib = library();
    let refused = call(&mut lib, &Caller::Cli, "browse", json!({ "query": "cell" }));
    assert!(matches!(refused, Err(ApiError::Unsupported(_))), "{refused:?}");
}

#[test]
fn writes_says_which_requests_change_the_library() {
    assert!(!Request::Decks.writes());
    assert!(!request("find", json!({ "query": "" })).writes());
    assert!(request("createDeck", json!({ "path": "A" })).writes());
    assert!(request("deleteCards", json!({ "ids": [] })).writes());
}

#[test]
fn an_unknown_op_or_field_is_refused() {
    for body in [json!({ "op": "dropLibrary" }), json!({ "op": "card", "params": { "id": "x", "extra": 1 } })]
    {
        assert!(serde_json::from_value::<Request>(body.clone()).is_err(), "{body}");
    }
}

#[test]
fn the_direct_backend_answers_through_the_trait() {
    let backend: Box<dyn Backend> = Box::new(Direct::new(library()));
    backend.call(&Caller::Cli, request("createDeck", json!({ "path": "A" }))).unwrap();
    let Response::Decks(lines) = backend.call(&Caller::Cli, Request::Decks).unwrap() else { panic!() };
    assert_eq!(lines[0].path, "A");
}

// Review focus 4: assistants making mistakes. Each refusal says what to do.

#[test]
fn two_thousand_cards_are_refused_with_what_to_do() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let cards: Vec<Value> =
        (0..2_000).map(|n| json!({ "kind": "basic", "front": format!("Q{n}"), "back": "A" })).collect();
    let refused = call(&mut lib, &assistant(), "addCards", json!({ "deck": "Biology", "cards": cards }));
    let text = message(&refused.unwrap_err());
    assert!(text.contains("At most 1,000 cards in one request; send the rest in another."), "{text}");
    assert_eq!(
        lib.browse(&kata_core::store::BrowseQuery { drafts: true, ..Default::default() }, None, 10)
            .unwrap()
            .total,
        Some(0)
    );
}

#[test]
fn markdown_that_isnt_is_kept_as_written() {
    let mut lib = library();
    lib.create_deck("Code", None).unwrap();
    let front = "```rust\nfn main() {\n  let x = {{c1::";
    let back = "an *unclosed emphasis and a [link(";
    let cards = json!([{ "kind": "basic", "front": front, "back": back }]);
    let id = ids(ok(&mut lib, &Caller::Cli, "addCards", json!({ "deck": "Code", "cards": cards }))).remove(0);
    let Response::Card(card) = ok(&mut lib, &Caller::Cli, "card", json!({ "id": id })) else { panic!() };
    assert_eq!((card.front.as_str(), card.back.as_str()), (front, back));
    assert_ne!(card.front_html, "");
}

#[test]
fn a_taken_deck_name_says_so() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Spanish" }));
    let refused = call(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "spanish" }));
    let text = message(&refused.unwrap_err());
    assert_eq!(text, "A deck named `Spanish` is already there; use it, or choose another name.");
    assert_eq!(paths(&mut lib), ["Spanish"]);
}

#[test]
fn an_edit_to_a_deleted_card_says_it_is_gone() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let id = add(&mut lib, &Caller::Cli, "Biology", &["Q"]).remove(0);
    lib.delete(EntityRef::Card(card_id(&id))).unwrap();
    for caller in [Caller::Cli, assistant()] {
        let refused = call(&mut lib, &caller, "editCard", json!({ "id": id, "edit": { "front": "new" } }));
        let error = refused.unwrap_err();
        assert!(matches!(error, ApiError::NotFound(_)), "{error:?}");
        assert!(message(&error).contains("deleted"));
    }
}

#[test]
fn an_id_that_isnt_one_says_where_to_find_ids() {
    let mut lib = library();
    let cli = message(&call(&mut lib, &Caller::Cli, "card", json!({ "id": "3f2a" })).unwrap_err());
    assert_eq!(cli, "`3f2a` isn't a card id. `kata find` lists ids.");
    let mcp = message(&call(&mut lib, &assistant(), "card", json!({ "id": "3f2a" })).unwrap_err());
    assert_eq!(mcp, "`3f2a` isn't a card id. find_cards lists ids.");
    let missing = CardId::new().to_string();
    let gone = message(&call(&mut lib, &Caller::Cli, "card", json!({ "id": missing })).unwrap_err());
    assert!(gone.contains("`kata find` lists ids"), "{gone}");
}

#[test]
fn a_field_over_256_kb_is_named() {
    let mut lib = library();
    lib.create_deck("Biology", None).unwrap();
    let over = "x".repeat(256 * 1024 + 1);
    let cards = json!([{ "kind": "basic", "front": "Q", "back": over }]);
    let refused = call(&mut lib, &Caller::Cli, "addCards", json!({ "deck": "Biology", "cards": cards }));
    assert_eq!(refused.unwrap_err(), ApiError::TooLarge { field: FieldName::Back });
}

#[test]
fn a_name_over_120_characters_is_refused() {
    let mut lib = library();
    let long = "x".repeat(121);
    let refused = call(&mut lib, &Caller::Cli, "createDeck", json!({ "path": format!("Fine::{long}") }));
    assert!(matches!(refused, Err(ApiError::BadInput(_))), "{refused:?}");
    assert_eq!(paths(&mut lib), Vec::<String>::new(), "nothing made");
}

#[test]
fn a_deck_that_isnt_there_says_how_to_make_it() {
    let mut lib = library();
    let refused = call(&mut lib, &assistant(), "addCards", json!({ "deck": "Nowhere", "cards": [] }));
    let text = message(&refused.unwrap_err());
    assert!(text.contains("No deck is named `Nowhere`") && text.contains("create_deck"), "{text}");
}

#[test]
fn refusals_never_echo_characters_that_reorder_text() {
    let mut lib = library();
    let deck =
        call(&mut lib, &Caller::Cli, "addCards", json!({ "deck": "Gone\u{202e}txt.exe", "cards": [] }))
            .unwrap_err()
            .to_string();
    assert!(deck.contains("Gonetxt.exe") && !deck.contains('\u{202e}'), "{deck}");
    let search =
        call(&mut lib, &Caller::Cli, "find", json!({ "query": "odd\u{202e}:x" })).unwrap_err().to_string();
    assert!(search.contains("oddx") || search.contains("odd:x"), "{search}");
    assert!(!search.contains('\u{202e}'), "{search}");
}

#[test]
fn an_unfinished_quote_or_escape_is_refused_not_read_as_everything() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Cells" }));
    add(&mut lib, &Caller::Cli, "Cells", &["Ribosome"]);
    for query in ["\"", "\"Ribo", "Ribo\\"] {
        let refused = call(&mut lib, &Caller::Cli, "find", json!({ "query": query })).unwrap_err();
        assert!(matches!(refused, ApiError::BadInput(_)), "{query}: {refused}");
    }
    assert!(call(&mut lib, &Caller::Cli, "find", json!({ "query": "\"Ribo some\" a\\:b" })).is_ok());
}

#[test]
fn a_path_naming_a_collection_takes_the_live_one_over_an_archived_namesake() {
    let mut lib = library();
    let archived = lib.create_collection("Uni").unwrap();
    lib.set_archived(EntityRef::Collection(archived), true).unwrap();
    let live = lib.create_collection("Uni").unwrap();
    // Whichever id sorts first, the live collection takes the deck.
    for name in ["Biology", "Chemistry"] {
        ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": format!("Uni::{name}") }));
    }
    let day = kata_core::day::Day::utc(lib.now_ms());
    let live_decks = lib.decks(&day).unwrap();
    for name in ["Biology", "Chemistry"] {
        let deck = live_decks.iter().find(|d| d.name == name);
        assert_eq!(deck.map(|d| d.collection), Some(Some(live)), "{name} is live, in the live Uni");
    }
}

#[cfg(unix)]
#[test]
fn importing_a_path_that_isnt_a_file_is_refused_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("cards.csv");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let (done, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lib = library();
        let refused = call(&mut lib, &Caller::Cli, "import", json!({ "path": fifo })).unwrap_err();
        drop(done.send(refused.to_string()));
    });
    let refused = answered.recv_timeout(std::time::Duration::from_secs(5)).expect("answered without waiting");
    assert!(refused.contains("isn't a file"), "{refused}");
}

/// The library taken a step at a time, counting the steps.
struct Stepped {
    lib: std::cell::RefCell<Library>,
    steps: std::cell::Cell<usize>,
}

impl kata_import::apply::LibraryAccess for Stepped {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        self.steps.set(self.steps.get() + 1);
        f(&mut self.lib.borrow_mut())
    }
}

#[test]
fn an_import_takes_the_library_a_batch_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.csv");
    let rows: String = (0..1_200).flat_map(|n| [format!("word {n},meaning {n}"), "\n".to_owned()]).collect();
    std::fs::write(&file, rows).unwrap();
    let stepped = Stepped { lib: std::cell::RefCell::new(library()), steps: std::cell::Cell::new(0) };
    let done = kata_api::import_with(&stepped, &file, kata_api::ImportHow::Update).unwrap();
    let Response::Imported(done) = done else { panic!("{done:?}") };
    assert_eq!(done.added, 1_200);
    // Kata's window waits only for each step, never the whole import.
    assert!(stepped.steps.get() >= 3, "{} steps", stepped.steps.get());
}

/// The library as Kata's window holds it, busy from the `from`th step.
struct BusyFrom {
    lib: std::cell::RefCell<Library>,
    steps: std::cell::Cell<usize>,
    from: usize,
}

impl kata_import::apply::LibraryAccess for BusyFrom {
    fn with<T>(&self, f: impl FnOnce(&mut Library) -> kata_core::Result<T>) -> kata_core::Result<T> {
        self.steps.set(self.steps.get() + 1);
        if self.steps.get() >= self.from {
            let busy = std::io::Error::new(std::io::ErrorKind::ResourceBusy, "an earlier change is waiting");
            return Err(kata_core::CoreError::Io(busy));
        }
        f(&mut self.lib.borrow_mut())
    }
}

#[test]
fn an_import_that_meets_a_busy_library_says_try_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.csv");
    let rows: String = (0..1_200).flat_map(|n| [format!("word {n},meaning {n}"), "\n".to_owned()]).collect();
    std::fs::write(&file, rows).unwrap();
    for busy_from in [1, 4] {
        let busy = BusyFrom {
            lib: std::cell::RefCell::new(library()),
            steps: std::cell::Cell::new(0),
            from: busy_from,
        };
        let refused = kata_api::import_with(&busy, &file, kata_api::ImportHow::Update).unwrap_err();
        assert!(matches!(refused, ApiError::Busy(_)), "from step {busy_from}: {refused:?}");
        assert!(refused.to_string().contains("try again"), "{refused}");
    }
}

#[test]
fn an_assistant_cant_import_or_keep_or_discard_what_waits_for_the_person() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Spanish" }));
    let made = add(&mut lib, &assistant(), "Spanish", &["hablar", "comer"]);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("words.tsv");
    std::fs::write(&file, "beber\tto drink\n").unwrap();
    for (op, params) in [
        ("import", json!({ "path": file })),
        ("keep", json!({ "ids": [made[0]] })),
        ("discard", json!({ "ids": [made[1]] })),
    ] {
        let refused = call(&mut lib, &assistant(), op, params).unwrap_err();
        assert!(matches!(refused, ApiError::BadInput(_)), "{op}: {refused:?}");
        assert!(message(&refused).contains("the person"), "{op}: {}", message(&refused));
    }
    // Both still waiting, and nothing imported.
    assert_eq!(lib.drafts().unwrap().drafts, 2);
    let Response::Page { cards, .. } = ok(&mut lib, &Caller::Cli, "find", json!({ "query": "beber" })) else {
        panic!()
    };
    assert_eq!(cards.len(), 0, "{cards:?}");
}

#[test]
fn leaving_out_every_card_finds_none() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Words" }));
    add(&mut lib, &Caller::Cli, "Words", &["hablar"]);
    match call(&mut lib, &Caller::Cli, "find", json!({ "query": "-*" })) {
        Ok(Response::Page { cards, .. }) => assert!(cards.is_empty(), "{cards:?}"),
        Ok(other) => panic!("{other:?}"),
        Err(refused) => assert!(message(&refused).contains("-*"), "{}", message(&refused)),
    }
}

#[test]
fn a_lone_dash_between_words_is_still_ignored() {
    let mut lib = library();
    ok(&mut lib, &Caller::Cli, "createDeck", json!({ "path": "Words" }));
    add(&mut lib, &Caller::Cli, "Words", &["hablar comer"]);
    for query in ["hablar - comer", "hablar -", "-\"\""] {
        let found = call(&mut lib, &Caller::Cli, "find", json!({ "query": query }));
        assert!(found.is_ok(), "{query}: {found:?}");
    }
}

/// A library that can't be read says so, rather than that the id start is
/// wrong: the caller would otherwise go looking for a better id.
#[test]
fn an_id_start_the_library_cant_look_up_is_a_failure_not_a_bad_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    let mut lib = Library::open(&path, Box::new(ManualClock::new(T0))).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("DROP TABLE cards").unwrap();
    let answer = call(&mut lib, &Caller::Cli, "card", json!({ "id": "0123abcd" }));
    assert!(matches!(answer, Err(ApiError::Failed(_))), "{answer:?}");
}

/// Two `kata import`s with Kata closed take turns across processes: the
/// second plans after the first has written, so a row isn't added twice.
#[test]
fn a_direct_import_waits_its_turn_behind_another_process() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("verbs.tsv");
    std::fs::write(&file, "hablar\tto speak\n").unwrap();
    let lib = Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(T0))).unwrap();
    let direct = Direct::in_folder(lib, dir.path());
    // Another process importing: it holds the turn.
    let held = std::fs::File::create(dir.path().join(kata_api::lock::IMPORT_LOCK_FILE)).unwrap();
    held.lock().unwrap();
    let (done, finished) = std::sync::mpsc::channel();
    let importing = std::thread::spawn(move || {
        let answer = direct.call(&Caller::Cli, request("import", json!({ "path": file })));
        done.send(answer.is_ok()).unwrap();
    });
    assert!(
        finished.recv_timeout(std::time::Duration::from_millis(300)).is_err(),
        "waits while the turn is held"
    );
    held.unlock().unwrap();
    assert!(finished.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), "then imports");
    importing.join().unwrap();
}
