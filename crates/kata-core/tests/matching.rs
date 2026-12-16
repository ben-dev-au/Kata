// SPDX-License-Identifier: AGPL-3.0-or-later
//! Matching cards on a condition, as AnkiConnect tools and `kata find`
//! search: words, a field's whole text, decks with those inside, tags,
//! numeric ids and states, each turned round by `Not`.

mod common;

use common::{T0, card, device_at};
use kata_core::event::CardField;
use kata_core::ids::{CardId, api_id};
use kata_core::model::{CardKind, NewCard};
use kata_core::store::{CardMatch, Library, MatchField};

fn found(lib: &Library, condition: &CardMatch) -> Vec<CardId> {
    lib.match_cards(condition).unwrap().into_iter().map(|(id, _)| id).collect()
}

fn note(front: &str, back: &str, tags: &[&str]) -> NewCard {
    NewCard {
        back: back.into(),
        tags: tags.iter().map(|&t| t.to_owned()).collect(),
        ..card(CardKind::Basic, front)
    }
}

#[test]
fn conditions_match_the_cards_they_name() {
    let (mut lib, _) = device_at(T0);
    let biology = lib.create_deck("Biology", None).unwrap();
    let cells = lib.create_deck("Cells", None).unwrap();
    lib.move_deck(cells, Some(biology), None).unwrap();
    let other = lib.create_deck("History", None).unwrap();
    let [mito, ribo] = lib
        .add_cards(
            cells,
            vec![
                note("Mitochondria", "The cell's power", &["organelle"]),
                note("Ribosome", "Makes protein", &["organelle::small"]),
            ],
        )
        .unwrap()[..]
    else {
        panic!()
    };
    let [rome] = lib.add_cards(other, vec![note("Rome founded", "753 BC", &["dates"])]).unwrap()[..] else {
        panic!()
    };
    lib.edit_card(rome, vec![CardField::Suspended(true)]).unwrap();

    assert_eq!(found(&lib, &CardMatch::All(vec![])), [mito, ribo, rome], "every card, in the order added");
    assert_eq!(found(&lib, &CardMatch::Text("CELL".into())), [mito], "case ignored, any field");
    assert_eq!(found(&lib, &CardMatch::Text("cell's power".into())), [mito], "a phrase");
    assert_eq!(
        found(&lib, &CardMatch::Field(MatchField::Front, "ribosome".into())),
        [ribo],
        "the whole field"
    );
    assert_eq!(found(&lib, &CardMatch::Field(MatchField::Front, "ribo".into())), Vec::<CardId>::new());
    assert_eq!(
        found(&lib, &CardMatch::Field(MatchField::Back, "*protein".into())),
        [ribo],
        "`*` for any run"
    );
    assert_eq!(
        found(&lib, &CardMatch::Field(MatchField::Front, "100%".into())),
        Vec::<CardId>::new(),
        "`%` is only text"
    );
    assert_eq!(found(&lib, &CardMatch::Decks(vec![biology])), [mito, ribo], "decks inside included");
    assert_eq!(found(&lib, &CardMatch::Decks(vec![])), Vec::<CardId>::new());
    assert_eq!(found(&lib, &CardMatch::Tag("organelle".into())), [mito, ribo], "a tag and those under it");
    assert_eq!(found(&lib, &CardMatch::Tag("organ*".into())), [mito, ribo]);
    assert_eq!(found(&lib, &CardMatch::Tag("dates".into())), [rome]);
    assert_eq!(found(&lib, &CardMatch::ApiIds(vec![api_id(&ribo.as_uuid()), 7])), [ribo]);
    assert_eq!(found(&lib, &CardMatch::Suspended), [rome]);
    assert_eq!(found(&lib, &CardMatch::New), [mito, ribo, rome]);
    assert_eq!(found(&lib, &CardMatch::Due), Vec::<CardId>::new(), "new cards aren't due");
    assert_eq!(found(&lib, &CardMatch::Not(Box::new(CardMatch::Decks(vec![biology])))), [rome]);
    assert_eq!(
        found(
            &lib,
            &CardMatch::All(vec![
                CardMatch::Tag("organelle".into()),
                CardMatch::Not(Box::new(CardMatch::Text("power".into())))
            ])
        ),
        [ribo]
    );
    let with_ids = lib.match_cards(&CardMatch::Decks(vec![other])).unwrap();
    assert_eq!(with_ids, [(rome, api_id(&rome.as_uuid()))]);
}

#[test]
fn deleted_cards_never_match() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![card(CardKind::Basic, "A"), card(CardKind::Basic, "B")]).unwrap();
    lib.delete_cards(&ids[..1]).unwrap();
    assert_eq!(found(&lib, &CardMatch::All(vec![])), [ids[1]]);
}

/// Case is ignored beyond ASCII too: SQLite's own `LIKE` folds only A to Z.
#[test]
fn named_fields_and_tags_ignore_case_beyond_ascii() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("ÉTUDE", "ΣΟΦΊΑ", &["ÉCOLE::Été"])]).unwrap();
    assert_eq!(found(&lib, &CardMatch::Field(MatchField::Front, "étude".into())), ids);
    assert_eq!(found(&lib, &CardMatch::Field(MatchField::Back, "σοφ*".into())), ids);
    assert_eq!(found(&lib, &CardMatch::Tag("école".into())), ids, "and a tag under it");
    assert_eq!(found(&lib, &CardMatch::Tag("école::été".into())), ids);
    assert_eq!(
        found(&lib, &CardMatch::Field(MatchField::Front, "etude".into())),
        Vec::<CardId>::new(),
        "accents still count"
    );
}

/// Greek's final sigma is the same letter as σ and Σ, wherever a
/// wildcard leaves it in a pattern.
#[test]
fn a_final_sigma_matches_whatever_its_case_and_place() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib.add_cards(deck, vec![note("ΛΟΓΟΣ", "λόγος", &["ΚΟΣΜΟΣ"])]).unwrap();
    for pattern in ["*Σ", "*σ", "*ς", "λογος", "ΛΟΓΟς"] {
        assert_eq!(found(&lib, &CardMatch::Field(MatchField::Front, pattern.into())), ids, "front {pattern}");
    }
    assert_eq!(found(&lib, &CardMatch::Field(MatchField::Back, "*Σ".into())), ids, "back");
    assert_eq!(found(&lib, &CardMatch::Tag("*Σ".into())), ids, "tag");
    assert_eq!(found(&lib, &CardMatch::Tag("κοσμος".into())), ids, "tag, whole");
}

#[test]
fn an_id_start_of_any_length_finds_its_cards() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids =
        lib.add_cards(deck, (0..20).map(|i| card(CardKind::Basic, &format!("Card {i}"))).collect()).unwrap();
    for id in &ids {
        let whole = id.to_string();
        for len in [5, 6, 9, 13, 36] {
            let start = &whole[..len];
            let starts: Vec<CardId> = lib.cards_starting(start, 100).unwrap();
            let expected: Vec<CardId> = {
                let mut all: Vec<CardId> =
                    ids.iter().copied().filter(|i| i.to_string().starts_with(start)).collect();
                all.sort_by_key(|i| *i.as_uuid().as_bytes());
                all
            };
            assert_eq!(starts, expected, "{start}");
            assert_eq!(lib.cards_starting(&start.to_uppercase(), 100).unwrap(), expected, "upper case too");
        }
    }
    assert_eq!(lib.cards_starting("ffffffff-ffff-ffff-ffff-ffffffffffff", 10).unwrap(), Vec::<CardId>::new());
}

#[test]
fn rows_and_id_starts_find_cards() {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("D", None).unwrap();
    let ids = lib
        .add_cards(deck, vec![card(CardKind::Basic, "First\nmore"), card(CardKind::Basic, "Second")])
        .unwrap();
    let rows = lib.rows(&[ids[1], ids[0]]).unwrap();
    assert_eq!(
        rows.iter().map(|r| (r.id, r.front.as_str())).collect::<Vec<_>>(),
        [(ids[1], "Second"), (ids[0], "First")]
    );
    let start = &ids[0].to_string()[..8];
    assert_eq!(lib.cards_starting(start, 10).unwrap(), ids, "added together, so alike at the start");
    assert_eq!(lib.cards_starting(&ids[1].to_string(), 10).unwrap(), [ids[1]], "a whole id, dashes and all");
    assert!(lib.cards_starting("zz", 10).is_err());
    lib.delete_cards(&ids[..1]).unwrap();
    assert_eq!(lib.rows(&ids).unwrap().len(), 1);
}

#[test]
fn a_match_over_more_decks_than_sqlite_unions_answers() {
    let (mut lib, _) = device_at(T0);
    let decks: Vec<_> = (0..501).map(|n| lib.create_deck(&format!("Deck {n}"), None).unwrap()).collect();
    let last = lib.add_card(decks[500], card(CardKind::Basic, "Q")).unwrap();
    assert_eq!(found(&lib, &CardMatch::Decks(decks)), [last]);
}
