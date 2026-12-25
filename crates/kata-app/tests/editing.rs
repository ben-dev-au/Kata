// SPDX-License-Identifier: AGPL-3.0-or-later
//! The editor's commands, without Tauri: adding cards, reading one to edit,
//! saving without losing another's change, images and the deck's language.

use kata_app::commands::{self, CardEdit, CardInput, CommandError, EditOutcomeView, FieldName};
use kata_app::state::open_library;
use kata_core::clock::ManualClock;
use kata_core::event::{CardField, MAX_FIELD_BYTES};
use kata_core::model::{CardKind, StudyMode};
use kata_core::store::Library;

const T0: i64 = 1_764_800_000_000;

/// The smallest valid PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
    0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn library() -> (Library, String) {
    let mut lib = Library::open_in_memory(Box::new(ManualClock::new(T0))).unwrap();
    let deck = commands::create_deck(&mut lib, "Capitals", None).unwrap();
    (lib, deck)
}

fn input(kind: CardKind, front: &str, back: &str) -> CardInput {
    CardInput {
        kind,
        front: front.into(),
        back: back.into(),
        extra: String::new(),
        choices: vec![],
        tags: vec![],
    }
}

fn edit() -> CardEdit {
    CardEdit {
        deck: None,
        kind: None,
        front: None,
        back: None,
        extra: None,
        choices: None,
        nice: None,
        tags: None,
    }
}

#[test]
fn cards_added_read_back_for_editing() {
    let (mut lib, deck) = library();
    let mut choice = input(CardKind::MultipleChoice, "Capital of Peru?", "Lima");
    choice.choices = vec!["Quito".into(), "La Paz".into()];
    let ids = commands::add_cards(&mut lib, &deck, vec![input(CardKind::Basic, "France", "Paris"), choice])
        .unwrap();
    assert_eq!(ids.len(), 2);
    let card = commands::card_for_edit(&lib, &ids[1]).unwrap().unwrap();
    assert_eq!(card.id.to_string(), ids[1]);
    assert_eq!(card.deck.to_string(), deck);
    assert_eq!(
        (card.kind, card.front.as_str(), card.back.as_str()),
        (CardKind::MultipleChoice, "Capital of Peru?", "Lima")
    );
    assert_eq!(card.choices, ["Quito", "La Paz"]);
    assert_eq!(card.seen.len(), 2 * 8 * 29, "each edited field's clock, as hex");
    assert_eq!(commands::card_for_edit(&lib, "0193a4f0-1c2d-7e3f-8a9b-0c1d2e3f4a5b").unwrap(), None);
    assert!(matches!(commands::card_for_edit(&lib, "nope"), Err(CommandError::BadId { .. })));
    assert!(matches!(
        commands::add_cards(&mut lib, "nope", vec![input(CardKind::Basic, "a", "b")]),
        Err(CommandError::BadId { .. })
    ));
}

#[test]
fn an_edit_saves_from_its_read_and_not_over_a_newer_change() {
    let (mut lib, deck) = library();
    let id = commands::add_cards(&mut lib, &deck, vec![input(CardKind::Basic, "France", "Paris")])
        .unwrap()
        .remove(0);
    let read = commands::card_for_edit(&lib, &id).unwrap().unwrap();
    let mut back = edit();
    back.back = Some("Paris, on the Seine".into());
    let EditOutcomeView::Saved { seen } = commands::edit_card(&mut lib, &id, &read.seen, back).unwrap()
    else {
        panic!("not saved")
    };
    assert_ne!(seen, read.seen);
    // Another window changes the kind; an edit from the old read is not saved.
    let mut kind = edit();
    kind.kind = Some(CardKind::Reversed);
    assert!(matches!(
        commands::edit_card(&mut lib, &id, &seen, kind).unwrap(),
        EditOutcomeView::Saved { .. }
    ));
    let mut front = edit();
    front.front = Some("Mine".into());
    let EditOutcomeView::ChangedElsewhere { card } =
        commands::edit_card(&mut lib, &id, &seen, front).unwrap()
    else {
        panic!("saved over a newer change")
    };
    assert_eq!((card.kind, card.front.as_str()), (CardKind::Reversed, "France"));
    // Deleted meanwhile: gone, and nothing is written.
    kata_core::store::Library::delete(&mut lib, kata_core::event::EntityRef::Card(id.parse().unwrap()))
        .unwrap();
    assert_eq!(commands::edit_card(&mut lib, &id, &card.seen, edit()).unwrap(), EditOutcomeView::Gone);
    assert!(matches!(
        commands::edit_card(&mut lib, &id, "not a stamp", edit()),
        Err(CommandError::BadInput { .. })
    ));
}

#[test]
fn a_field_past_256_kb_is_too_large_by_name() {
    let (mut lib, deck) = library();
    let full = "x".repeat(MAX_FIELD_BYTES);
    let over = format!("{full}y");
    let mut card = input(CardKind::Basic, &full, "b");
    assert!(commands::add_cards(&mut lib, &deck, vec![card.clone()]).is_ok(), "exactly the limit is kept");
    let options = CardInput { choices: vec![full.clone(), "y".into()], ..card.clone() };
    assert_eq!(
        commands::add_cards(&mut lib, &deck, vec![options]),
        Err(CommandError::TooLarge { field: FieldName::Choices })
    );
    card.extra = over.clone();
    assert_eq!(
        commands::add_cards(&mut lib, &deck, vec![card]),
        Err(CommandError::TooLarge { field: FieldName::Extra })
    );
    let id = commands::add_cards(&mut lib, &deck, vec![input(CardKind::MultipleChoice, "q", "a")])
        .unwrap()
        .remove(0);
    let seen = commands::card_for_edit(&lib, &id).unwrap().unwrap().seen;
    for (field, change) in [
        (FieldName::Front, CardEdit { front: Some(over.clone()), ..edit() }),
        (FieldName::Back, CardEdit { back: Some(over.clone()), ..edit() }),
        // Options count whole.
        (FieldName::Choices, CardEdit { choices: Some(vec![full.clone(), "y".into()]), ..edit() }),
    ] {
        assert_eq!(commands::edit_card(&mut lib, &id, &seen, change), Err(CommandError::TooLarge { field }));
    }
}

#[test]
fn an_image_is_kept_and_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = open_library(&dir.path().join("library.kata")).unwrap();
    let stored = commands::add_media(&mut lib, PNG).unwrap();
    let name = stored.strip_prefix("media/").unwrap();
    assert!(kata_core::store::media::is_media_name(name), "{stored}");
    assert_eq!(commands::add_media(&mut lib, b"<svg/>"), Err(CommandError::NotAnImage));
    let mut big = PNG.to_vec();
    big.resize(kata_core::store::MEDIA_BYTES + 1, 0);
    assert_eq!(commands::add_media(&mut lib, &big), Err(CommandError::TooLarge { field: FieldName::Image }));
}

#[test]
fn the_decks_language_is_set_and_listed() {
    let (mut lib, deck) = library();
    commands::set_deck_language(&mut lib, &deck, "rust").unwrap();
    let decks = commands::decks(&lib, &commands::DayInput { zone: "UTC".into(), now: T0 }).unwrap().decks;
    assert_eq!(decks[0].code_language, "rust");
    commands::set_deck_language(&mut lib, &deck, "").unwrap();
    assert_eq!(
        commands::decks(&lib, &commands::DayInput { zone: "UTC".into(), now: T0 }).unwrap().decks[0]
            .code_language,
        ""
    );
    // A language is a short name, never text to show.
    for bad in ["Rust", "c++ ", "x".repeat(33).as_str(), "a/b"] {
        assert!(
            matches!(commands::set_deck_language(&mut lib, &deck, bad), Err(CommandError::BadInput { .. })),
            "{bad}"
        );
    }
}

#[test]
fn one_card_is_read_as_a_session_asks_it() {
    let (mut lib, deck) = library();
    let id = commands::add_cards(&mut lib, &deck, vec![input(CardKind::Reversed, "France", "Paris")])
        .unwrap()
        .remove(0);
    let prompts = commands::study_card(&lib, &id, StudyMode::Flip).unwrap();
    let keys: Vec<String> = prompts.iter().map(|p| p.view.prompt.key.to_string()).collect();
    assert_eq!(keys, ["front", "back"]);
    assert!(matches!(commands::study_card(&lib, "nope", StudyMode::Flip), Err(CommandError::BadId { .. })));
}

#[test]
fn a_card_being_written_previews_as_it_will_be_studied() {
    let (lib, _) = library();
    let mut card = input(CardKind::Cloze, "{{c1::Canberra::city}} is a capital", "**ACT**");
    card.choices = vec!["`x`".into()];
    let view = commands::preview_card(&lib, &card).unwrap();
    assert!(view.front_html.contains(r#"class="kata-cloze""#), "{}", view.front_html);
    assert_eq!(view.back_html, "<p><strong>ACT</strong></p>\n");
    assert_eq!(view.choices_html, ["<p><code>x</code></p>\n"]);
    let json = serde_json::to_value(&view).unwrap();
    assert!(json.get("frontHtml").is_some() && json.get("choicesHtml").is_some(), "{json}");
    // Too large is refused by the field's name, as on saving.
    card.extra = "x".repeat(MAX_FIELD_BYTES + 1);
    let refused = commands::preview_card(&lib, &card).unwrap_err();
    assert!(matches!(refused, CommandError::TooLarge { field: FieldName::Extra }), "{refused:?}");
}

#[test]
fn a_cards_nice_mark_is_an_edit() {
    let (mut lib, deck) = library();
    let id = commands::add_cards(&mut lib, &deck, vec![input(CardKind::Basic, "France", "Paris")])
        .unwrap()
        .remove(0);
    let seen = commands::card_for_edit(&lib, &id).unwrap().unwrap().seen;
    commands::edit_card(&mut lib, &id, &seen, CardEdit { nice: Some(true), ..edit() }).unwrap();
    assert!(commands::card_for_edit(&lib, &id).unwrap().unwrap().nice);
}

#[test]
fn a_cards_tags_are_an_edit_and_meet_a_change_made_elsewhere() {
    let (mut lib, deck) = library();
    let mut card = input(CardKind::Basic, "France", "Paris");
    card.tags = vec!["europe".into()];
    let id = commands::add_cards(&mut lib, &deck, vec![card]).unwrap().remove(0);
    let read = commands::card_for_edit(&lib, &id).unwrap().unwrap();
    assert_eq!(read.tags, ["europe"]);
    let tagged =
        |tags: &[&str]| CardEdit { tags: Some(tags.iter().map(|t| (*t).into()).collect()), ..edit() };
    let saved = commands::edit_card(&mut lib, &id, &read.seen, tagged(&["europe", "capital::west"])).unwrap();
    assert!(matches!(saved, EditOutcomeView::Saved { .. }), "{saved:?}");
    // From the old read, a change of tags meets the one just made; of the back, it stands beside it.
    let met = commands::edit_card(&mut lib, &id, &read.seen, tagged(&["mine"])).unwrap();
    let EditOutcomeView::ChangedElsewhere { card } = met else { panic!("{met:?}") };
    assert_eq!(card.tags, ["europe", "capital::west"]);
    let back = CardEdit { back: Some("Paris, France".into()), ..edit() };
    let beside = commands::edit_card(&mut lib, &id, &read.seen, back).unwrap();
    assert!(matches!(beside, EditOutcomeView::Saved { .. }), "{beside:?}");
}

#[test]
fn a_new_cards_tags_are_one_word_each() {
    let (mut lib, deck) = library();
    let long = "x".repeat(121);
    for bad in ["two words", "", long.as_str()] {
        let mut card = input(CardKind::Basic, "Peru", "Lima");
        card.tags = vec!["fine".into(), bad.into()];
        let refused = commands::add_cards(&mut lib, &deck, vec![card]);
        assert!(matches!(refused, Err(CommandError::BadInput { .. })), "{bad:?}: {refused:?}");
    }
}

#[test]
fn a_tag_of_two_words_from_an_import_stays_as_others_change() {
    let (mut lib, deck) = library();
    let id = commands::add_cards(&mut lib, &deck, vec![input(CardKind::Basic, "France", "Paris")])
        .unwrap()
        .remove(0);
    lib.edit_card(id.parse().unwrap(), vec![CardField::Tags(vec!["west europe".into()])]).unwrap();
    let read = commands::card_for_edit(&lib, &id).unwrap().unwrap();
    let change = CardEdit { tags: Some(vec!["west europe".into(), "capital".into()]), ..edit() };
    let saved = commands::edit_card(&mut lib, &id, &read.seen, change).unwrap();
    assert!(matches!(saved, EditOutcomeView::Saved { .. }), "{saved:?}");
    assert_eq!(commands::card_for_edit(&lib, &id).unwrap().unwrap().tags, ["west europe", "capital"]);
}

#[test]
fn a_card_is_suspended_and_brought_back() {
    let (mut lib, deck) = library();
    let id = commands::add_cards(&mut lib, &deck, vec![input(CardKind::Basic, "France", "Paris")])
        .unwrap()
        .remove(0);
    let read = commands::card_for_edit(&lib, &id).unwrap().unwrap();
    let suspended = |lib: &Library| commands::card(lib, &id).unwrap().unwrap().suspended;
    assert!(!suspended(&lib));
    commands::suspend_card(&mut lib, &id, true).unwrap();
    assert!(suspended(&lib));
    assert_eq!(commands::study_card(&lib, &id, StudyMode::Flip).unwrap(), []);
    // An edit under way isn't met by it.
    let back = CardEdit { back: Some("Paris, France".into()), ..edit() };
    let saved = commands::edit_card(&mut lib, &id, &read.seen, back).unwrap();
    assert!(matches!(saved, EditOutcomeView::Saved { .. }), "{saved:?}");
    commands::suspend_card(&mut lib, &id, false).unwrap();
    assert!(!suspended(&lib));
    assert_eq!(commands::study_card(&lib, &id, StudyMode::Flip).unwrap().len(), 1);
    assert!(matches!(commands::suspend_card(&mut lib, "nope", true), Err(CommandError::BadId { .. })));
    let gone = commands::suspend_card(&mut lib, "0193a4f0-1c2d-7e3f-8a9b-0c1d2e3f4a5b", true);
    assert!(matches!(gone, Err(CommandError::Gone { .. })), "{gone:?}");
}
