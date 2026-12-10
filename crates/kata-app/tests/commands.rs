// SPDX-License-Identifier: AGPL-3.0-or-later
//! The commands and the library opening, without Tauri: pure functions
//! over a `Library`, and the open step's verdict on a file.

use kata_app::commands::{
    self, BrowseInput, CommandError, DayInput, NameProblem, PromptInput, ScopeInput, StudyInput,
};
use kata_app::state::{OpenFailure, open_library};
use kata_core::answer::Accents;
use kata_core::clock::ManualClock;
use kata_core::clock::WallClock;
use kata_core::event::EntityRef;
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{Ask, BrowseQuery, CardState, Library};

const T0: i64 = 1_764_800_000_000;
const HOUR_MS: i64 = 3_600_000;

fn library() -> Library {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let collection = lib.create_collection("Languages").unwrap();
    let deck = lib.create_deck("Spanish", Some(collection)).unwrap();
    lib.create_deck("Rust", None).unwrap();
    let cards = (0..3)
        .map(|i| NewCard {
            kind: CardKind::Basic,
            front: format!("Q {i}"),
            back: "A".into(),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    lib.add_cards(deck, cards).unwrap();
    lib
}

#[test]
fn decks_match_the_library() {
    let lib = library();
    assert_eq!(commands::decks(&lib, T0 - HOUR_MS).unwrap(), lib.decks(T0 - HOUR_MS).unwrap());
    assert_eq!(commands::collections(&lib).unwrap(), lib.collections().unwrap());
    let json = serde_json::to_value(commands::decks(&lib, T0).unwrap()).unwrap();
    assert!(json[0]["id"].is_string(), "ids cross as strings: {json}");
    assert!(json[0]["reviewedToday"].is_number(), "names cross in camelCase: {json}");
}

#[test]
fn a_bad_id_is_an_error() {
    for text in ["", "x", "not-a-uuid", "../../etc/passwd", "00000000-0000-0000-0000-00000000000g"] {
        assert!(matches!(commands::deck_id(text), Err(CommandError::BadId { .. })), "{text}");
    }
    let id = library().decks(0).unwrap()[0].id;
    assert_eq!(commands::deck_id(&id.to_string()).unwrap(), id);
    // One id has one spelling.
    for other in [id.to_string().to_uppercase(), format!("{{{id}}}"), id.to_string().replace('-', "")] {
        assert!(matches!(commands::deck_id(&other), Err(CommandError::BadId { .. })), "{other}");
    }
}

#[test]
fn app_info_names_the_versions() {
    let info = commands::app_info();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(info.render_version, kata_render::RENDER_VERSION);
    assert_eq!(info.schema_version, kata_core::store::SCHEMA_VERSION);
}

#[test]
fn a_newer_library_shows_the_error_and_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(ManualClock::new(T0))).unwrap());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", kata_core::store::SCHEMA_VERSION + 1).unwrap();
    conn.pragma_update(None, "journal_mode", "DELETE").unwrap();
    drop(conn);
    let before = std::fs::read(&path).unwrap();
    let failed = open_library(&path).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Newer);
    assert_eq!(failed.folder, dir.path().display().to_string());
    assert_eq!(std::fs::read(&path).unwrap(), before, "not rewritten");
}

#[test]
fn a_locked_library_shows_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    drop(Library::open(&path, Box::new(ManualClock::new(T0))).unwrap());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "locking_mode", "EXCLUSIVE").unwrap();
    conn.execute_batch("BEGIN EXCLUSIVE; CREATE TABLE held (x); ").unwrap();
    let failed = open_library(&path).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Locked);
    conn.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn a_damaged_library_shows_the_error_and_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.kata");
    std::fs::write(&path, b"this is not a database, just some bytes that go on for a while").unwrap();
    let failed = open_library(&path).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Damaged);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"this is not a database, just some bytes that go on for a while"
    );
}

#[test]
fn a_missing_folder_is_a_disk_error() {
    let dir = tempfile::tempdir().unwrap();
    let failed = open_library(&dir.path().join("gone/library.kata")).err().expect("refused");
    assert_eq!(failed.reason, OpenFailure::Disk);
}

fn deck_named(lib: &Library, name: &str) -> kata_core::store::DeckSummary {
    lib.decks(0).unwrap().into_iter().find(|d| d.name == name).unwrap()
}

fn all_cards() -> BrowseInput {
    BrowseInput { text: String::new(), state: None, deck: None }
}

#[test]
fn each_new_command_matches_the_library() {
    let mut lib = library();
    let query = BrowseInput { text: "q".into(), state: Some(CardState::New), deck: None };
    let page = commands::browse(&lib, query.clone(), None, 2).unwrap();
    let core = BrowseQuery { text: "q".into(), state: Some(CardState::New), deck: None };
    assert_eq!(page, lib.browse(&core, None, 2).unwrap());
    let rest = commands::browse(&lib, query.clone(), page.next.as_deref(), 2).unwrap();
    assert_eq!((rest.rows.len(), rest.next), (1, None));
    // The same page read by row number, with the count.
    let at = commands::browse_at(&lib, query, 2, 2).unwrap();
    assert_eq!(at, lib.browse_at(&core, 2, 2).unwrap());
    assert_eq!((at.rows, at.total), (rest.rows, page.total));
    let rust_deck = deck_named(&lib, "Rust").id;
    let other = NewCard {
        kind: CardKind::Basic,
        front: "Other".into(),
        back: "B".into(),
        extra: String::new(),
        tags: vec![],
    };
    lib.add_cards(rust_deck, vec![other]).unwrap();
    let spanish = deck_named(&lib, "Spanish").id;
    let in_deck = BrowseInput { deck: Some(spanish.to_string()), ..all_cards() };
    assert_eq!(commands::browse(&lib, in_deck, None, 10).unwrap().total, Some(3));

    let row = &page.rows[0];
    let view = commands::card(&lib, &row.id.to_string()).unwrap().unwrap();
    let detail = lib.card(row.id).unwrap().unwrap();
    assert_eq!(
        (&view.front_html, &view.back_html, &view.extra_html, view.kind, view.deck, view.state),
        (&detail.front_html, &detail.back_html, &detail.extra_html, detail.kind, detail.deck, CardState::New)
    );
    let json = serde_json::to_value(&view).unwrap();
    assert!(json["frontHtml"].is_string() && json["state"] == "new", "{json}");
    lib.delete(EntityRef::Card(row.id)).unwrap();
    assert_eq!(commands::card(&lib, &row.id.to_string()).unwrap(), None);

    let deck = commands::create_deck(&mut lib, "  Kanji  ", None).unwrap();
    assert_eq!(deck_named(&lib, "Kanji").id.to_string(), deck);
    let collection = commands::create_collection(&mut lib, "Japanese").unwrap();
    assert_eq!(lib.collections().unwrap().iter().filter(|c| c.id.to_string() == collection).count(), 1);
    commands::move_deck(&mut lib, &deck, Some(&collection)).unwrap();
    commands::rename_deck(&mut lib, &deck, "Kana").unwrap();
    let kana = deck_named(&lib, "Kana");
    assert_eq!(
        (kana.id.to_string(), kana.collection.map(|c| c.to_string())),
        (deck.clone(), Some(collection.clone()))
    );
    commands::move_deck(&mut lib, &deck, None).unwrap();
    assert_eq!(deck_named(&lib, "Kana").collection, None);
    let filed = commands::create_deck(&mut lib, "Kanji 2", Some(&collection)).unwrap();
    assert_eq!(deck_named(&lib, "Kanji 2").collection.map(|c| c.to_string()), Some(collection));
    assert_eq!(deck_named(&lib, "Kanji 2").id.to_string(), filed);
}

/// A deck or collection deleted on another device while its dialog was
/// open: the screen is told it's gone, not to try again.
#[test]
fn naming_or_moving_a_deleted_deck_is_gone() {
    let mut lib = library();
    let deck = commands::create_deck(&mut lib, "Kanji", None).unwrap();
    let collection = commands::create_collection(&mut lib, "Japanese").unwrap();
    let gone = |r: Result<_, CommandError>| matches!(r, Err(CommandError::Gone));
    lib.delete(EntityRef::Collection(collection.parse().unwrap())).unwrap();
    assert!(gone(commands::move_deck(&mut lib, &deck, Some(&collection))));
    assert!(gone(commands::create_deck(&mut lib, "Kana", Some(&collection)).map(|_| ())));
    lib.delete(EntityRef::Deck(deck.parse().unwrap())).unwrap();
    assert!(gone(commands::rename_deck(&mut lib, &deck, "Kana")));
    assert!(gone(commands::move_deck(&mut lib, &deck, None)));
    assert!(gone(commands::set_deck_language(&mut lib, &deck, "rust")));
}

/// Adding to, or moving a card into, a deck deleted since it was shown is
/// `Gone`, so the editor can say which thing went.
#[test]
fn adding_to_or_moving_into_a_deleted_deck_is_gone() {
    let mut lib = library();
    let gone = |r: Result<_, CommandError>| matches!(r, Err(CommandError::Gone));
    let home = commands::create_deck(&mut lib, "Home", None).unwrap();
    let away = commands::create_deck(&mut lib, "Away", None).unwrap();
    let input = || commands::CardInput {
        kind: CardKind::Basic,
        front: "Q".into(),
        back: "A".into(),
        extra: String::new(),
        choices: vec![],
    };
    let card = commands::add_cards(&mut lib, &home, vec![input()]).unwrap().remove(0);
    let seen = commands::card_for_edit(&lib, &card).unwrap().unwrap().seen;
    lib.delete(EntityRef::Deck(away.parse().unwrap())).unwrap();
    assert!(gone(commands::add_cards(&mut lib, &away, vec![input()]).map(|_| ())));
    let edit = commands::CardEdit {
        deck: Some(away.clone()),
        kind: None,
        front: None,
        back: None,
        extra: None,
        choices: None,
        nice: None,
    };
    assert!(gone(commands::edit_card(&mut lib, &card, &seen, edit).map(|_| ())));
}

#[test]
fn bad_ids_cursors_and_days_are_errors() {
    let mut lib = library();
    let deck = deck_named(&lib, "Rust").id.to_string();
    let bad_id = |r: Result<_, CommandError>| matches!(r, Err(CommandError::BadId { .. }));
    assert!(bad_id(commands::card(&lib, "x").map(|_| ())));
    assert!(bad_id(commands::rename_deck(&mut lib, "x", "Name")));
    assert!(bad_id(commands::move_deck(&mut lib, "x", None)));
    assert!(bad_id(commands::move_deck(&mut lib, &deck, Some("x"))));
    assert!(bad_id(commands::create_deck(&mut lib, "Name", Some("x")).map(|_| ())));
    assert!(bad_id(
        commands::browse(&lib, BrowseInput { deck: Some("x".into()), ..all_cards() }, None, 10).map(|_| ())
    ));

    let bad_input = |r: Result<_, CommandError>| matches!(r, Err(CommandError::BadInput { .. }));
    assert!(bad_input(commands::browse(&lib, all_cards(), Some("garbage"), 10).map(|_| ())));
    for limit in [0, 501] {
        assert!(bad_input(commands::browse(&lib, all_cards(), None, limit).map(|_| ())), "{limit}");
        assert!(bad_input(commands::browse_at(&lib, all_cards(), 0, limit).map(|_| ())), "{limit}");
    }
    assert!(bad_id(
        commands::browse_at(&lib, BrowseInput { deck: Some("x".into()), ..all_cards() }, 0, 10).map(|_| ())
    ));
    for day in [T0 - 36 * HOUR_MS - 1, T0 + 36 * HOUR_MS + 1, i64::MIN, i64::MAX] {
        assert!(bad_input(commands::decks(&lib, day).map(|_| ())), "{day}");
    }
    for day in [T0 - 36 * HOUR_MS, T0 + 36 * HOUR_MS] {
        assert!(commands::decks(&lib, day).is_ok(), "{day}");
    }
    let json = serde_json::to_value(commands::decks(&lib, i64::MIN).unwrap_err()).unwrap();
    assert_eq!(json["kind"], "badInput", "{json}");
}

#[test]
fn names_are_checked() {
    let mut lib = library();
    let deck = deck_named(&lib, "Rust").id.to_string();
    let long = "x".repeat(121);
    let cases = [
        ("", NameProblem::Empty),
        ("   ", NameProblem::Empty),
        (long.as_str(), NameProblem::Long),
        ("a\tb", NameProblem::Control),
        ("a\nb", NameProblem::Control),
        ("a\u{202E}b", NameProblem::Control),
    ];
    for (name, reason) in cases {
        let refused = |r: Result<(), CommandError>| r == Err(CommandError::BadName { reason });
        assert!(refused(commands::create_deck(&mut lib, name, None).map(|_| ())), "{name:?}");
        assert!(refused(commands::create_collection(&mut lib, name).map(|_| ())), "{name:?}");
        assert!(refused(commands::rename_deck(&mut lib, &deck, name)), "{name:?}");
    }
    let json = serde_json::to_value(CommandError::BadName { reason: NameProblem::Long }).unwrap();
    assert_eq!(json, serde_json::json!({ "kind": "badName", "reason": "long" }));
    // At the limit, counted in characters, and trimmed first.
    let accented = "é".repeat(120);
    commands::create_deck(&mut lib, &format!(" {accented} "), None).unwrap();
    deck_named(&lib, &accented);
    commands::rename_deck(&mut lib, &deck, "  עברית ודברים  ").unwrap();
    deck_named(&lib, "עברית ודברים");
}

#[test]
fn two_decks_may_share_a_name() {
    let mut lib = library();
    let one = commands::create_deck(&mut lib, "Same", None).unwrap();
    let two = commands::create_deck(&mut lib, "Same", None).unwrap();
    assert_ne!(one, two);
    let same: Vec<String> =
        lib.decks(0).unwrap().into_iter().filter(|d| d.name == "Same").map(|d| d.id.to_string()).collect();
    assert_eq!(same.len(), 2);
}

// ---------- study ----------

/// A library with one deck of `n` basic cards, and its clock.
fn study_library(n: usize) -> (Library, ManualClock, Vec<kata_core::ids::CardId>) {
    let clock = ManualClock::new(T0);
    let mut lib = Library::open_in_memory(Box::new(clock.clone())).unwrap();
    let deck = lib.create_deck("Spanish", None).unwrap();
    let cards = (0..n)
        .map(|i| NewCard {
            kind: CardKind::Typed,
            front: format!("Word {i}"),
            back: format!("palabra {i}"),
            extra: String::new(),
            tags: vec![],
        })
        .collect();
    let ids = lib.add_cards(deck, cards).unwrap();
    (lib, clock, ids)
}

fn front_of(card: kata_core::ids::CardId) -> PromptInput {
    PromptInput { card: card.to_string(), key: "front".into() }
}

fn day(day_start: i64) -> DayInput {
    DayInput {
        day_start,
        next_day_start: day_start + 24 * HOUR_MS,
        local_day: i32::try_from(day_start.div_euclid(24 * HOUR_MS)).unwrap(),
    }
}

fn flip(day_start: i64) -> StudyInput {
    StudyInput {
        scope: ScopeInput::All,
        mode: StudyMode::Flip,
        day: day(day_start),
        cards: None,
        ask: Ask::Today,
        holding: vec![],
    }
}

fn asked(page: &kata_core::store::StudyPage) -> Vec<kata_core::ids::CardId> {
    page.prompts.iter().map(|p| p.view.prompt.card).collect()
}

#[test]
fn study_pages_ask_due_then_new() {
    let (mut lib, clock, ids) = study_library(4);
    commands::review(&mut lib, &front_of(ids[2]), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    clock.advance(24 * HOUR_MS);
    let day = clock.now_ms() - HOUR_MS;
    let page = commands::study(&lib, &flip(day), None, 2).unwrap();
    assert_eq!(page.total, Some(4));
    assert_eq!(asked(&page), [ids[2], ids[0]], "the due card, then the first new one");
    let rest = commands::study(&lib, &flip(day), page.next.as_deref(), 10).unwrap();
    assert_eq!(asked(&rest), [ids[1], ids[3]]);
    assert_eq!((rest.total, rest.next), (Some(2), None), "a later page counts what's left");
    let json = serde_json::to_value(&page).unwrap();
    assert!(json["prompts"][0]["view"]["frontHtml"].is_string(), "names cross in camelCase: {json}");
    assert_eq!(json["prompts"][0]["view"]["prompt"]["key"], "front");
    assert_eq!(json["prompts"][1]["answer"], "palabra 0");
}

#[test]
fn todays_view_reads_its_day_and_refuses_a_bad_one() {
    let (lib, clock, _ids) = study_library(4);
    let start = clock.now_ms() - HOUR_MS;
    let today = commands::today(&lib, &day(start)).unwrap();
    assert_eq!(today.offered.len(), 4, "no daily time: the new cards");
    let json = serde_json::to_value(&today).unwrap();
    assert_eq!(json["budgetMs"], serde_json::Value::Null, "names cross in camelCase: {json}");
    assert_eq!(json["byDeck"][0][1], 4);
    assert_eq!(json["offered"][0]["key"], "front");
    let short = DayInput { next_day_start: start + 12 * HOUR_MS, ..day(start) };
    let far = day(start - 3 * 24 * HOUR_MS);
    let no_date = DayInput { local_day: i32::MAX, ..day(start) };
    for bad in [short, far, no_date] {
        assert!(matches!(commands::today(&lib, &bad), Err(CommandError::BadInput { .. })), "{bad:?}");
    }
    let parsed: DayInput =
        serde_json::from_value(serde_json::json!({ "dayStart": 1, "nextDayStart": 2, "localDay": 3 }))
            .unwrap();
    assert_eq!(parsed, DayInput { day_start: 1, next_day_start: 2, local_day: 3 });
}

#[test]
fn a_study_input_reads_from_the_webview() {
    let deck = "01938a6d-0000-7000-8000-000000000001";
    let json = serde_json::json!({
        "scope": { "kind": "deck", "deck": deck },
        "mode": "multiple_choice",
        "day": { "dayStart": T0, "nextDayStart": T0 + 24 * HOUR_MS, "localDay": 20_426 },
        "cards": 20,
    });
    let input: StudyInput = serde_json::from_value(json).unwrap();
    assert_eq!(input.scope, ScopeInput::Deck { deck: deck.into() });
    assert_eq!((input.mode, input.day.day_start, input.cards), (StudyMode::MultipleChoice, T0, Some(20)));
    assert_eq!((input.day.next_day_start, input.day.local_day), (T0 + 24 * HOUR_MS, 20_426));
    assert_eq!(input.holding, [], "holding nothing when left out");
    let json = serde_json::json!({
        "scope": { "kind": "all" },
        "mode": "flip",
        "day": { "dayStart": T0, "nextDayStart": T0 + 24 * HOUR_MS, "localDay": 20_426 },
        "cards": null,
        "holding": [{ "card": deck, "key": "c2" }],
    });
    let input: StudyInput = serde_json::from_value(json).unwrap();
    assert_eq!(input.holding, [PromptInput { card: deck.into(), key: "c2".into() }]);
    let all: ScopeInput = serde_json::from_value(serde_json::json!({ "kind": "all" })).unwrap();
    assert_eq!(all, ScopeInput::All);
    for bad in [
        serde_json::json!({ "kind": "deck" }),
        serde_json::json!({ "kind": "everything" }),
        serde_json::json!({ "kind": "deck", "deck": deck, "more": 1 }),
    ] {
        assert!(serde_json::from_value::<ScopeInput>(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn a_bad_study_query_is_refused() {
    let (lib, _, _) = study_library(2);
    let bad_input = |r: Result<_, CommandError>| matches!(r, Err(CommandError::BadInput { .. }));
    assert!(bad_input(commands::study(&lib, &flip(T0 - 37 * HOUR_MS), None, 10)));
    assert!(bad_input(commands::study(&lib, &StudyInput { cards: Some(0), ..flip(T0) }, None, 10)));
    assert!(bad_input(commands::study(&lib, &flip(T0), Some("garbage"), 10)));
    assert!(bad_input(commands::study(&lib, &flip(T0), None, 0)));
    assert!(bad_input(commands::study(&lib, &flip(T0), None, 501)));
    let deck = StudyInput { scope: ScopeInput::Deck { deck: "x".into() }, ..flip(T0) };
    assert!(matches!(commands::study(&lib, &deck, None, 10), Err(CommandError::BadId { .. })));
    let held =
        StudyInput { holding: vec![PromptInput { card: "x".into(), key: "front".into() }], ..flip(T0) };
    assert!(commands::study(&lib, &held, None, 10).is_err(), "a held prompt is checked");
}

#[test]
fn a_later_page_of_today_leaves_out_what_the_session_holds() {
    let (mut lib, _, ids) = study_library(3);
    commands::set_setting(&mut lib, "daily_minutes", "20").unwrap();
    let first = commands::study(&lib, &flip(T0), None, 1).unwrap();
    assert_eq!(asked(&first), [ids[0]]);
    let held = StudyInput { holding: vec![front_of(ids[0])], ..flip(T0) };
    let second = commands::study(&lib, &held, first.next.as_deref(), 1).unwrap();
    assert_eq!(asked(&second), [ids[1]], "the held prompt isn't given again");
    assert_eq!(second.total, Some(2));
}

#[test]
fn a_review_moves_the_card_out_of_due() {
    let (mut lib, clock, ids) = study_library(1);
    assert_eq!(commands::next_due(&lib, &ScopeInput::All).unwrap(), None);
    let first = commands::review(&mut lib, &front_of(ids[0]), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    let due = first.due_ms.expect("a reviewed prompt has a due time");
    assert!(due > T0);
    assert_eq!(commands::next_due(&lib, &ScopeInput::All).unwrap(), Some(due));
    clock.set(due);
    let day = due - HOUR_MS;
    assert_eq!(asked(&commands::study(&lib, &flip(day), None, 10).unwrap()), ids);
    let again = commands::review(&mut lib, &front_of(ids[0]), Grade::Good, StudyMode::Flip, 1_000).unwrap();
    assert_ne!(again.review, first.review);
    assert!(again.due_ms.unwrap() > due);
    assert_eq!(commands::study(&lib, &flip(day), None, 10).unwrap().total, Some(0));
}

#[test]
fn retract_puts_it_back() {
    let (mut lib, _, ids) = study_library(1);
    let reviewed =
        commands::review(&mut lib, &front_of(ids[0]), Grade::Easy, StudyMode::Flip, 1_000).unwrap();
    assert_eq!(commands::study(&lib, &flip(T0), None, 10).unwrap().total, Some(0));
    commands::retract(&mut lib, &reviewed.review).unwrap();
    let page = commands::study(&lib, &flip(T0), None, 10).unwrap();
    assert_eq!(asked(&page), ids);
    assert_eq!(page.prompts[0].state, CardState::New);
    // Undoing twice does nothing more.
    commands::retract(&mut lib, &reviewed.review).unwrap();
    assert_eq!(commands::next_due(&lib, &ScopeInput::All).unwrap(), None);
    let unknown = format!("{}:999", reviewed.review.split_once(':').unwrap().0);
    assert_eq!(commands::retract(&mut lib, &unknown), Err(CommandError::Gone));
    for bad in ["x", "", &format!("{}:0", ids[0])] {
        assert!(matches!(commands::retract(&mut lib, bad), Err(CommandError::BadId { .. })), "{bad}");
    }
}

#[test]
fn a_deleted_cards_review_is_gone() {
    let (mut lib, _, ids) = study_library(2);
    lib.delete(EntityRef::Card(ids[0])).unwrap();
    let gone = commands::review(&mut lib, &front_of(ids[0]), Grade::Good, StudyMode::Flip, 1_000);
    assert_eq!(gone, Err(CommandError::Gone));
    assert_eq!(commands::check_typed(&lib, &front_of(ids[0]), "x", Accents::Count), Err(CommandError::Gone));
    // A prompt the card doesn't ask is gone too.
    let back = PromptInput { card: ids[1].to_string(), key: "back".into() };
    assert_eq!(
        commands::review(&mut lib, &back, Grade::Good, StudyMode::Flip, 1_000),
        Err(CommandError::Gone)
    );
    assert_eq!(commands::check_typed(&lib, &back, "x", Accents::Count), Err(CommandError::Gone));
    let json = serde_json::to_value(CommandError::Gone).unwrap();
    assert_eq!(json, serde_json::json!({ "kind": "gone" }));
    // Other commands keep saying what went wrong.
    assert!(matches!(
        lib.review(
            kata_core::ids::PromptRef { card: ids[0], key: kata_core::ids::PromptKey::Front },
            Grade::Good,
            StudyMode::Flip,
            1_000,
        ),
        Err(kata_core::CoreError::NotFound(_))
    ));
}

#[test]
fn bad_prompts_are_refused() {
    let (mut lib, _, ids) = study_library(1);
    let bad_key = PromptInput { card: ids[0].to_string(), key: "side".into() };
    let bad_card = PromptInput { card: "x".into(), key: "front".into() };
    assert!(matches!(
        commands::review(&mut lib, &bad_key, Grade::Good, StudyMode::Flip, 0),
        Err(CommandError::BadInput { .. })
    ));
    assert!(matches!(
        commands::review(&mut lib, &bad_card, Grade::Good, StudyMode::Flip, 0),
        Err(CommandError::BadId { .. })
    ));
    assert!(matches!(
        commands::check_typed(&lib, &bad_key, "x", Accents::Count),
        Err(CommandError::BadInput { .. })
    ));
    assert!(matches!(
        commands::check_typed(&lib, &bad_card, "x", Accents::Count),
        Err(CommandError::BadId { .. })
    ));
}

/// One of decision 50's cases, shared with the webview's fake
/// (`app/src/core/typed-cases.json`), so both check answers alike.
#[derive(serde::Deserialize)]
struct TypedCase {
    answer: String,
    given: String,
    count: bool,
    ignore: bool,
}

#[test]
fn typed_checks_agree() {
    let cases: Vec<TypedCase> =
        serde_json::from_str(include_str!("../../../app/src/core/typed-cases.json")).unwrap();
    assert!(cases.len() > 20);
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let deck = lib.create_deck("D", None).unwrap();
    for case in cases {
        let card = lib
            .add_card(
                deck,
                NewCard {
                    kind: CardKind::Typed,
                    front: "Q".into(),
                    back: case.answer.clone(),
                    extra: String::new(),
                    tags: vec![],
                },
            )
            .unwrap();
        for (accents, right) in [(Accents::Count, case.count), (Accents::Ignore, case.ignore)] {
            let verdict = commands::check_typed(&lib, &front_of(card), &case.given, accents).unwrap();
            assert_eq!(verdict.right, right, "{:?} for {:?}, accents {accents:?}", case.given, case.answer);
            assert_eq!(verdict.expected, case.answer.trim_matches('`'));
        }
    }
}

#[test]
fn a_typed_answer_is_checked_up_to_1000_characters() {
    let (mut lib, _, ids) = study_library(1);
    let longest = "a".repeat(1_000);
    assert!(!commands::check_typed(&lib, &front_of(ids[0]), &longest, Accents::Count).unwrap().right);
    let over = "é".repeat(1_001);
    assert!(matches!(
        commands::check_typed(&lib, &front_of(ids[0]), &over, Accents::Count),
        Err(CommandError::BadInput { .. })
    ));
    // A prompt whose answer is too long to type has none to check against.
    let deck = lib.decks(T0).unwrap()[0].id;
    let long = lib
        .add_card(
            deck,
            NewCard {
                kind: CardKind::Basic,
                front: "Q".into(),
                back: "one line\n\nand another".into(),
                extra: String::new(),
                tags: vec![],
            },
        )
        .unwrap();
    assert!(matches!(
        commands::check_typed(&lib, &front_of(long), "x", Accents::Count),
        Err(CommandError::BadInput { .. })
    ));
}

#[test]
fn the_workload_reads_each_setting_and_sets_one() {
    let mut lib = library();
    let workload = commands::workload(&lib).unwrap();
    assert_eq!((workload.daily_minutes, workload.new_per_day, workload.early_days), (None, 20, 2));
    commands::set_setting(&mut lib, "daily_minutes", "20").unwrap();
    commands::set_setting(&mut lib, "easy_days", "[6,7]").unwrap();
    commands::set_setting(&mut lib, "holidays", r#"[{"from":"2027-01-04","to":"2027-01-08"}]"#).unwrap();
    let workload = serde_json::to_value(commands::workload(&lib).unwrap()).unwrap();
    assert_eq!(
        (&workload["finalDays"], &workload["finalCards"]),
        (&serde_json::json!(2), &serde_json::json!("likely_forget"))
    );
    commands::set_setting(&mut lib, "final_days", "3").unwrap();
    commands::set_setting(&mut lib, "final_cards", r#""every_card""#).unwrap();
    let workload = serde_json::to_value(commands::workload(&lib).unwrap()).unwrap();
    assert_eq!(
        (&workload["finalDays"], &workload["finalCards"]),
        (&serde_json::json!(3), &serde_json::json!("every_card"))
    );
    assert_eq!(workload["dailyMinutes"], 20);
    assert_eq!(workload["easyDays"], serde_json::json!([6, 7]));
    assert_eq!(workload["holidays"], serde_json::json!([{ "from": "2027-01-04", "to": "2027-01-08" }]));
    commands::set_setting(&mut lib, "daily_minutes", "null").unwrap();
    assert_eq!(commands::workload(&lib).unwrap().daily_minutes, None);
    for (name, value) in [
        ("daily_minutes", "-5"),
        ("easy_days", "[8]"),
        ("no_such", "1"),
        ("daily_minutes", "x"),
        ("final_days", "15"),
        ("final_cards", r#""all""#),
    ] {
        assert!(
            matches!(commands::set_setting(&mut lib, name, value), Err(CommandError::BadInput { .. })),
            "{name} = {value}"
        );
    }
}

#[test]
fn a_decks_assessments_and_nice_mark_are_set() {
    let mut lib = library();
    let deck = commands::decks(&lib, T0).unwrap()[0].id.to_string();
    commands::set_deck_course(
        &mut lib,
        &deck,
        Some(vec!["2027-03-01".into(), "2027-02-01".into()]),
        Some(true),
    )
    .unwrap();
    let row = commands::decks(&lib, T0).unwrap().into_iter().find(|d| d.id.to_string() == deck).unwrap();
    assert_eq!((row.assessments, row.nice), (vec!["2027-02-01".to_owned(), "2027-03-01".to_owned()], true));
    commands::set_deck_course(&mut lib, &deck, None, Some(false)).unwrap();
    let row = commands::decks(&lib, T0).unwrap().into_iter().find(|d| d.id.to_string() == deck).unwrap();
    assert_eq!((row.assessments.len(), row.nice), (2, false), "a field left out is left as it is");
    let bad = commands::set_deck_course(&mut lib, &deck, Some(vec!["2027-02-30".into()]), None);
    assert!(matches!(bad, Err(CommandError::BadInput { .. })));
    assert!(matches!(commands::set_deck_course(&mut lib, "x", None, None), Err(CommandError::BadId { .. })));
}

#[test]
fn a_session_can_ask_everything_due() {
    let input: StudyInput = serde_json::from_value(serde_json::json!({
        "scope": { "kind": "all" }, "mode": "flip", "cards": null, "ask": "allDue",
        "day": { "dayStart": T0, "nextDayStart": T0 + 24 * HOUR_MS, "localDay": 20_425 }
    }))
    .unwrap();
    assert_eq!(input.ask, Ask::AllDue);
    let without: StudyInput = serde_json::from_value(serde_json::json!({
        "scope": { "kind": "all" }, "mode": "flip", "cards": null,
        "day": { "dayStart": T0, "nextDayStart": T0 + 24 * HOUR_MS, "localDay": 20_425 }
    }))
    .unwrap();
    assert_eq!(without.ask, Ask::Today, "today's offer unless asked");
}

/// Answers to the front prompts of `cards`, given at once but not yet
/// written.
fn left_out(cards: &[kata_core::ids::CardId]) -> Vec<kata_core::store::Unwritten> {
    cards
        .iter()
        .map(|&card| kata_core::store::Unwritten {
            prompt: kata_core::ids::PromptRef { card, key: kata_core::ids::PromptKey::Front },
            at_ms: T0,
            duration_ms: 0,
        })
        .collect()
}

#[test]
fn todays_offer_pages_on_past_answers_not_yet_written() {
    let (mut lib, _clock, _) = study_library(6);
    commands::set_setting(&mut lib, "daily_minutes", "20").unwrap();
    let all = asked(&commands::study(&lib, &flip(T0), None, 10).unwrap());
    assert_eq!(all.len(), 6);
    // The first offered waits unwritten: never given, and the pages after
    // give the rest, each once.
    let out = left_out(&all[..1]);
    let first = commands::study_pending(&lib, &flip(T0), None, 2, &out).unwrap();
    assert_eq!((asked(&first), first.total), (all[1..3].to_vec(), Some(5)));
    let holding = first.prompts.iter().map(|p| front_of(p.view.prompt.card)).collect();
    let held = StudyInput { holding, ..flip(T0) };
    let second = commands::study_pending(&lib, &held, first.next.as_deref(), 10, &out).unwrap();
    assert_eq!((asked(&second), second.total), (all[3..].to_vec(), Some(3)));
    // A first page all waiting unwritten starts the session all the same.
    let out = left_out(&all[..2]);
    let first = commands::study_pending(&lib, &flip(T0), None, 2, &out).unwrap();
    assert_eq!((asked(&first), first.total), (all[2..4].to_vec(), Some(4)));
}

#[test]
fn a_study_session_counts_and_limits_past_answers_not_yet_written() {
    let (lib, _clock, ids) = study_library(6);
    // Waiting on the second page: the first page's count is what's left.
    let out = left_out(&ids[3..4]);
    let first = commands::study_pending(&lib, &flip(T0), None, 2, &out).unwrap();
    assert_eq!((asked(&first), first.total), (ids[..2].to_vec(), Some(5)));
    // A session of 3 cards asks 3, none of them waiting.
    let three = StudyInput { cards: Some(3), ..flip(T0) };
    let page = commands::study_pending(&lib, &three, None, 10, &left_out(&ids[..1])).unwrap();
    assert_eq!((asked(&page), page.total), (ids[1..4].to_vec(), Some(3)));
}

#[test]
fn todays_offer_counts_answers_not_yet_written_as_written() {
    let (mut lib, _clock, _) = study_library(6);
    commands::set_setting(&mut lib, "daily_minutes", "20").unwrap();
    let before = commands::today(&lib, &day(T0)).unwrap();
    let waiting = [kata_core::store::Unwritten {
        duration_ms: 60_000,
        ..left_out(&before.offered[..1].iter().map(|p| p.card).collect::<Vec<_>>())[0]
    }];
    let today = commands::today_pending(&lib, &day(T0), &waiting).unwrap();
    // As once written: its prompt answered, and its minute used.
    assert!(!today.offered.contains(&waiting[0].prompt));
    assert_eq!(today.used_ms, before.used_ms + 60_000);
    assert_eq!(today.minutes_left, before.minutes_left.map(|m| m - 1));
    let offered: u32 = today.by_deck.iter().map(|(_, n)| n).sum();
    assert_eq!(offered as usize, today.offered.len());
}
