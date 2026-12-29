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
use kata_core::day::Day;
use kata_core::event::EntityRef;
use kata_core::model::{CardKind, Grade, NewCard, StudyMode};
use kata_core::store::{Ask, BrowseQuery, CardSort, CardState, DeleteCounts, Library, SortKey};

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
    assert_eq!(
        commands::decks(&lib, &day(T0 - HOUR_MS)).unwrap().decks,
        lib.decks(&Day::utc(T0 - HOUR_MS)).unwrap()
    );
    assert_eq!(commands::collections(&lib).unwrap(), lib.collections().unwrap());
    let json = serde_json::to_value(commands::decks(&lib, &day(T0)).unwrap()).unwrap();
    assert!(json["decks"][0]["id"].is_string(), "ids cross as strings: {json}");
    assert!(json["decks"][0]["reviewedToday"].is_number(), "names cross in camelCase: {json}");
}

/// The app takes the day from the core, never working one out itself: the
/// deck list and today's view each say the day they counted, its date and
/// its edges, from the zone and instant the app sent.
#[test]
fn the_deck_list_and_todays_view_say_the_day_they_counted() {
    let lib = library();
    let sydney = commands::DayInput { zone: "Australia/Sydney".into(), now: T0 };
    let used = Day::in_zone("Australia/Sydney", T0).unwrap();
    let said = serde_json::json!({
        "localDay": used.local_day(),
        "startMs": used.start_ms(),
        "endMs": used.end_ms(),
    });
    let decks = serde_json::to_value(commands::decks(&lib, &sydney).unwrap()).unwrap();
    assert_eq!(decks["day"], said);
    let today = serde_json::to_value(commands::today(&lib, &sydney).unwrap()).unwrap();
    assert_eq!(today["day"], said);
}

#[test]
fn a_bad_id_is_an_error() {
    for text in ["", "x", "not-a-uuid", "../../etc/passwd", "00000000-0000-0000-0000-00000000000g"] {
        assert!(matches!(commands::deck_id(text), Err(CommandError::BadId { .. })), "{text}");
    }
    let id = library().decks(&Day::utc(0)).unwrap()[0].id;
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
    lib.decks(&Day::utc(0)).unwrap().into_iter().find(|d| d.name == name).unwrap()
}

fn all_cards() -> BrowseInput {
    BrowseInput::default()
}

#[test]
fn a_list_is_asked_for_as_the_page_writes_it() {
    let lib = library();
    let deck = deck_named(&lib, "Spanish").id;
    let asked: BrowseInput = serde_json::from_value(serde_json::json!({
        "text": "q", "deck": null, "states": ["new", "due"], "decks": [deck.to_string()],
        "kinds": ["basic", "multiple_choice"], "tags": null, "forgotten": false, "suspended": false,
        "sort": { "key": "question", "reversed": true },
    }))
    .unwrap();
    let core = BrowseQuery {
        text: "q".into(),
        states: Some(vec![CardState::New, CardState::Due]),
        decks: Some(vec![deck]),
        kinds: Some(vec![CardKind::Basic, CardKind::MultipleChoice]),
        suspended: Some(false),
        sort: Some(CardSort { key: SortKey::Question, reversed: true }),
        ..BrowseQuery::default()
    };
    let page = commands::browse(&lib, asked, None, 50).unwrap();
    assert_ne!(page.rows, [], "the list must hold cards to compare");
    assert_eq!(page, lib.browse(&core, None, 50).unwrap());
    let bad = BrowseInput { decks: Some(vec!["x".into()]), ..BrowseInput::default() };
    let bad_id = CommandError::BadId { id: "x".into() };
    assert_eq!(commands::browse(&lib, bad, None, 50), Err(bad_id.clone()));
    assert_eq!(commands::tags_used(&lib, Some("x")), Err(bad_id));
    assert_eq!(commands::tags_used(&lib, None).unwrap(), lib.tags_used(None).unwrap());
}

#[test]
fn each_new_command_matches_the_library() {
    let mut lib = library();
    let query =
        BrowseInput { text: "q".into(), states: Some(vec![CardState::New]), ..BrowseInput::default() };
    let page = commands::browse(&lib, query.clone(), None, 2).unwrap();
    let core = BrowseQuery { text: "q".into(), states: Some(vec![CardState::New]), ..BrowseQuery::default() };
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
    commands::move_decks(&mut lib, std::slice::from_ref(&deck), None, Some(&collection)).unwrap();
    commands::rename_deck(&mut lib, &deck, "Kana").unwrap();
    let kana = deck_named(&lib, "Kana");
    assert_eq!(
        (kana.id.to_string(), kana.collection.map(|c| c.to_string())),
        (deck.clone(), Some(collection.clone()))
    );
    commands::move_decks(&mut lib, std::slice::from_ref(&deck), None, None).unwrap();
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
    assert!(gone(commands::move_decks(&mut lib, std::slice::from_ref(&deck), None, Some(&collection))));
    assert!(gone(commands::create_deck(&mut lib, "Kana", Some(&collection)).map(|_| ())));
    lib.delete(EntityRef::Deck(deck.parse().unwrap())).unwrap();
    assert!(gone(commands::rename_deck(&mut lib, &deck, "Kana")));
    assert!(gone(commands::move_decks(&mut lib, std::slice::from_ref(&deck), None, None)));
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
        tags: vec![],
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
        tags: None,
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
    assert!(bad_id(commands::move_decks(&mut lib, &["x".into()], None, None)));
    assert!(bad_id(commands::move_decks(&mut lib, std::slice::from_ref(&deck), None, Some("x"))));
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
    for now in [T0 - 36 * HOUR_MS - 1, T0 + 36 * HOUR_MS + 1, i64::MIN, i64::MAX] {
        assert!(bad_input(commands::decks(&lib, &day(now)).map(|_| ())), "{now}");
    }
    for now in [T0 - 36 * HOUR_MS, T0 + 36 * HOUR_MS] {
        assert!(commands::decks(&lib, &day(now)).is_ok(), "{now}");
    }
    let json = serde_json::to_value(commands::decks(&lib, &day(i64::MIN)).unwrap_err()).unwrap();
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
    let same: Vec<String> = lib
        .decks(&Day::utc(0))
        .unwrap()
        .into_iter()
        .filter(|d| d.name == "Same")
        .map(|d| d.id.to_string())
        .collect();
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

/// The UTC day holding `now`, as the webview asks for it.
fn day(now: i64) -> DayInput {
    DayInput { zone: "UTC".into(), now }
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
    assert_eq!(json["dueLeftOut"], false);
    // No daily time: nothing to catch up on, read on its own.
    assert_eq!(commands::catching_up(&lib, &day(start)).unwrap(), None);
    let far = day(start - 3 * 24 * HOUR_MS);
    assert!(matches!(commands::today(&lib, &far), Err(CommandError::BadInput { .. })), "{far:?}");
    assert!(matches!(commands::catching_up(&lib, &far), Err(CommandError::BadInput { .. })), "{far:?}");
    let parsed: DayInput =
        serde_json::from_value(serde_json::json!({ "zone": "Australia/Sydney", "now": 3 })).unwrap();
    assert_eq!(parsed, DayInput { zone: "Australia/Sydney".into(), now: 3 });
    let old = serde_json::json!({ "dayStart": 1, "nextDayStart": 2, "localDay": 3 });
    assert!(serde_json::from_value::<DayInput>(old).is_err(), "a day's edges are no longer taken");
}

/// A zone the database doesn't hold is refused by name, so the app can say
/// so; every command that takes a day refuses it alike.
#[test]
fn an_unknown_time_zone_is_refused_by_name() {
    let (lib, clock, _ids) = study_library(4);
    let unknown = DayInput { zone: "Mars/Olympus_Mons".into(), now: clock.now_ms() };
    let refused = CommandError::UnknownZone { zone: "Mars/Olympus_Mons".into() };
    assert_eq!(commands::today(&lib, &unknown).unwrap_err(), refused);
    assert_eq!(commands::catching_up(&lib, &unknown).unwrap_err(), refused);
    assert_eq!(commands::decks(&lib, &unknown).unwrap_err(), refused);
    let study = StudyInput { day: unknown, ..flip(clock.now_ms()) };
    assert_eq!(commands::study(&lib, &study, None, 10).unwrap_err(), refused);
    let json = serde_json::to_value(&refused).unwrap();
    assert_eq!(json, serde_json::json!({ "kind": "unknownZone", "zone": "Mars/Olympus_Mons" }));
    let sydney = DayInput { zone: "Australia/Sydney".into(), now: clock.now_ms() };
    assert!(commands::today(&lib, &sydney).is_ok());
}

#[test]
fn a_study_input_reads_from_the_webview() {
    let deck = "01938a6d-0000-7000-8000-000000000001";
    let json = serde_json::json!({
        "scope": { "kind": "deck", "deck": deck },
        "mode": "multiple_choice",
        "day": { "zone": "Australia/Sydney", "now": T0 },
        "cards": 20,
    });
    let input: StudyInput = serde_json::from_value(json).unwrap();
    assert_eq!(input.scope, ScopeInput::Deck { deck: deck.into() });
    assert_eq!((input.mode, input.day.now, input.cards), (StudyMode::MultipleChoice, T0, Some(20)));
    assert_eq!(input.day.zone, "Australia/Sydney");
    assert_eq!(input.holding, [], "holding nothing when left out");
    let json = serde_json::json!({
        "scope": { "kind": "all" },
        "mode": "flip",
        "day": { "zone": "UTC", "now": T0 },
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
    assert_eq!(commands::next_due(&lib, &ScopeInput::All, &day(T0)).unwrap(), None);
    let first = commands::review(&mut lib, &front_of(ids[0]), Grade::Again, StudyMode::Flip, 1_000).unwrap();
    let due = first.due_ms.expect("a reviewed prompt has a due time");
    assert!(due > T0);
    let next = commands::next_due(&lib, &ScopeInput::All, &day(T0)).unwrap().unwrap();
    assert_eq!(next.at, due);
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
    assert_eq!(commands::next_due(&lib, &ScopeInput::All, &day(T0)).unwrap(), None);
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
    let deck = lib.decks(&Day::utc(T0)).unwrap()[0].id;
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
    let deck = commands::decks(&lib, &day(T0)).unwrap().decks[0].id.to_string();
    commands::set_deck_course(
        &mut lib,
        &deck,
        Some(vec!["2027-03-01".into(), "2027-02-01".into()]),
        Some(true),
    )
    .unwrap();
    let row = commands::decks(&lib, &day(T0))
        .unwrap()
        .decks
        .into_iter()
        .find(|d| d.id.to_string() == deck)
        .unwrap();
    assert_eq!((row.assessments, row.nice), (vec!["2027-02-01".to_owned(), "2027-03-01".to_owned()], true));
    commands::set_deck_course(&mut lib, &deck, None, Some(false)).unwrap();
    let row = commands::decks(&lib, &day(T0))
        .unwrap()
        .decks
        .into_iter()
        .find(|d| d.id.to_string() == deck)
        .unwrap();
    assert_eq!((row.assessments.len(), row.nice), (2, false), "a field left out is left as it is");
    let bad = commands::set_deck_course(&mut lib, &deck, Some(vec!["2027-02-30".into()]), None);
    assert!(matches!(bad, Err(CommandError::BadInput { .. })));
    assert!(matches!(commands::set_deck_course(&mut lib, "x", None, None), Err(CommandError::BadId { .. })));
}

#[test]
fn a_session_can_ask_everything_due() {
    let input: StudyInput = serde_json::from_value(serde_json::json!({
        "scope": { "kind": "all" }, "mode": "flip", "cards": null, "ask": "allDue",
        "day": { "zone": "UTC", "now": T0 }
    }))
    .unwrap();
    assert_eq!(input.ask, Ask::AllDue);
    let without: StudyInput = serde_json::from_value(serde_json::json!({
        "scope": { "kind": "all" }, "mode": "flip", "cards": null,
        "day": { "zone": "UTC", "now": T0 }
    }))
    .unwrap();
    assert_eq!(without.ask, Ask::Today, "today's offer unless asked");
}

/// One of each error a command can send the webview. The match names every
/// kind without a catch-all, so a new kind can't build until it is here.
fn each_error() -> Vec<CommandError> {
    let all = vec![
        CommandError::OpenFailed(kata_app::state::OpenFailed {
            reason: OpenFailure::Locked,
            folder: String::new(),
        }),
        CommandError::BadId { id: String::new() },
        CommandError::BadName { reason: NameProblem::Empty },
        CommandError::BadInput { message: String::new() },
        CommandError::UnknownZone { zone: String::new() },
        CommandError::Gone,
        CommandError::TooLarge { field: commands::FieldName::Front },
        CommandError::NotAnImage,
        CommandError::Failed { message: String::new() },
        CommandError::Unreadable { message: String::new() },
        CommandError::AnswersWaiting { answers: 1, elsewhere: false, unlocked: 0 },
        CommandError::NotYet { message: String::new() },
    ];
    let mut seen = std::collections::HashSet::new();
    for error in &all {
        let kind = match error {
            CommandError::OpenFailed(_) => 0,
            CommandError::BadId { .. } => 1,
            CommandError::BadName { .. } => 2,
            CommandError::BadInput { .. } => 3,
            CommandError::UnknownZone { .. } => 4,
            CommandError::Gone => 5,
            CommandError::TooLarge { .. } => 6,
            CommandError::NotAnImage => 7,
            CommandError::Failed { .. } => 8,
            CommandError::Unreadable { .. } => 9,
            CommandError::AnswersWaiting { .. } => 10,
            CommandError::NotYet { .. } => 11,
        };
        seen.insert(kind);
    }
    assert_eq!(seen.len(), all.len(), "one of each kind");
    all
}

#[test]
fn the_webview_knows_every_error_kind_a_command_can_send() {
    let sent: Vec<String> = each_error()
        .iter()
        .map(|e| serde_json::to_value(e).unwrap()["kind"].as_str().unwrap().to_owned())
        .collect();
    // The webview's bridge reads its kinds from this file: one it doesn't
    // know reaches the screens as a plain failure.
    let known: Vec<String> =
        serde_json::from_str(include_str!("../../../app/src/core/error-kinds.json")).unwrap();
    assert_eq!(known, sent);
}

/// The next review comes with the date the core counts it on, in the zone
/// the app sent, so the app never dates an instant itself.
#[test]
fn the_next_review_comes_with_the_date_it_falls_on() {
    const DAY_MS: i64 = 24 * HOUR_MS;
    let zone = "America/Havana";
    // Answered so the review falls due at 02:00 UTC, the evening before in Havana.
    let interval = {
        let (mut probe, _, ids) = study_library(1);
        let due =
            commands::review(&mut probe, &front_of(ids[0]), Grade::Easy, StudyMode::Flip, 1_000).unwrap();
        due.due_ms.unwrap() - T0
    };
    let (mut lib, clock, ids) = study_library(1);
    let answered = T0 + (2 * HOUR_MS - (T0 + interval)).rem_euclid(DAY_MS);
    clock.set(answered);
    commands::review(&mut lib, &front_of(ids[0]), Grade::Easy, StudyMode::Flip, 1_000).unwrap();
    let sent = commands::DayInput { zone: zone.into(), now: answered };
    let next = commands::next_due(&lib, &ScopeInput::All, &sent).unwrap().unwrap();
    let in_havana = Day::in_zone(zone, next.at).unwrap().local_day();
    assert_ne!(in_havana, Day::utc(next.at).local_day(), "Havana's date is not UTC's");
    assert_eq!(next.local_day, in_havana);
    let json = serde_json::to_value(next).unwrap();
    assert_eq!(json, serde_json::json!({ "at": next.at, "localDay": next.local_day }));
    let unknown = commands::DayInput { zone: "Mars/Olympus_Mons".into(), now: answered };
    assert!(matches!(
        commands::next_due(&lib, &ScopeInput::All, &unknown),
        Err(CommandError::UnknownZone { .. })
    ));
}

/// Moving inside a deck, archiving, deleting a tree and restoring it, as
/// the webview asks (Phase 8b).
#[test]
fn organising_commands_move_archive_delete_and_restore() {
    let mut lib = library();
    let course = commands::create_deck(&mut lib, "Course", None).unwrap();
    let topic = commands::create_deck(&mut lib, "Topic", None).unwrap();
    commands::move_decks(&mut lib, std::slice::from_ref(&topic), Some(&course), None).unwrap();
    assert_eq!(deck_named(&lib, "Topic").parent.map(|p| p.to_string()), Some(course.clone()));
    assert!(matches!(
        commands::move_decks(&mut lib, std::slice::from_ref(&course), Some(&topic), None),
        Err(CommandError::BadInput { .. })
    ));
    commands::set_archived(&mut lib, "deck", &course, true).unwrap();
    let names: Vec<String> = lib.decks(&Day::utc(0)).unwrap().into_iter().map(|d| d.name).collect();
    let archived = serde_json::to_value(commands::archived(&lib).unwrap()).unwrap();
    assert_eq!(archived[0]["what"], serde_json::json!({ "kind": "deck", "id": course }));
    assert!(!names.iter().any(|n| n == "Course" || n == "Topic"), "{names:?}");
    commands::set_archived(&mut lib, "deck", &course, false).unwrap();
    assert!(matches!(
        commands::set_archived(&mut lib, "card", &course, true),
        Err(CommandError::BadId { .. })
    ));
    let counts = commands::delete_decks(&mut lib, std::slice::from_ref(&course)).unwrap();
    assert_eq!((counts.decks, counts.cards), (2, 0));
    let deleted = commands::recently_deleted(&lib).unwrap();
    assert_eq!(deleted.len(), 1);
    let json = serde_json::to_value(&deleted[0]).unwrap();
    assert_eq!(json["what"], serde_json::json!({ "kind": "deck", "id": course }));
    commands::restore_deleted(&mut lib, "deck", &course).unwrap();
    assert_eq!(deck_named(&lib, "Topic").parent.map(|p| p.to_string()), Some(course));
}

/// Several decks at once, and a collection renamed and deleted, as the
/// webview asks (decisions 194 and 195).
#[test]
fn sorting_commands_take_several_decks_and_whole_collections() {
    let mut lib = library();
    let [one, two] = ["One", "Two"].map(|name| commands::create_deck(&mut lib, name, None).unwrap());
    let both = [one.clone(), two.clone()];
    let place = |lib: &Library, name: &str| deck_named(lib, name).collection.map(|c| c.to_string());

    assert!(matches!(commands::move_decks_to_new(&mut lib, &both, " "), Err(CommandError::BadName { .. })));
    let made = commands::move_decks_to_new(&mut lib, &both, " Languages ").unwrap();
    assert_eq!(["One", "Two"].map(|n| place(&lib, n)), [Some(made.clone()), Some(made.clone())]);
    commands::rename_collection(&mut lib, &made, "Tongues").unwrap();
    assert!(lib.collections().unwrap().iter().any(|c| c.name == "Tongues"));

    commands::archive_decks(&mut lib, &both).unwrap();
    let counts = |c: DeleteCounts| (c.decks, c.cards);
    assert_eq!(counts(commands::collection_counts(&lib, &made).unwrap()), (2, 0), "archived ones too");
    assert_eq!(counts(commands::delete_collection(&mut lib, &made, true).unwrap()), (0, 0));
    for id in &both {
        commands::set_archived(&mut lib, "deck", id, false).unwrap();
    }
    assert_eq!(["One", "Two"].map(|n| place(&lib, n)), [None, None], "its decks were kept");
    let gone = |r: Result<_, CommandError>| matches!(r, Err(CommandError::Gone));
    assert!(gone(commands::rename_collection(&mut lib, &made, "Name")));
    assert!(gone(commands::delete_collection(&mut lib, &made, false).map(|_| ())));

    let again = commands::move_decks_to_new(&mut lib, &both, "Again").unwrap();
    assert_eq!(counts(commands::delete_collection(&mut lib, &again, false).unwrap()), (2, 0));
    let deleted = commands::recently_deleted(&lib).unwrap();
    assert_eq!((deleted[0].name.as_str(), deleted[0].decks), ("Again", 2));
    commands::restore_deleted(&mut lib, "collection", &again).unwrap();
    assert_eq!(counts(commands::delete_counts(&lib, &both).unwrap()), (2, 0));
    assert_eq!(counts(commands::delete_decks(&mut lib, &both).unwrap()), (2, 0));
    let bad_id = |r: Result<_, CommandError>| matches!(r, Err(CommandError::BadId { .. }));
    assert!(bad_id(commands::archive_decks(&mut lib, &["x".into()])));
    assert!(bad_id(commands::delete_collection(&mut lib, "x", true).map(|_| ())));
}
