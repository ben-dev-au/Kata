// SPDX-License-Identifier: AGPL-3.0-or-later
//! Picture cards: each box is asked on its own, and no list or search gives
//! its name away as text of the card's.

mod common;

use common::{T0, card, device_at, send};
use kata_core::answer::{Answer, answer_of};
use kata_core::day::Day;
use kata_core::event::{CardField, EntityRef};
use kata_core::ids::{CardId, PromptKey, PromptRef};
use kata_core::model::{CardKind, Grade, StudyMode};
use kata_core::store::{
    Ask, BrowseQuery, CardMatch, CardSort, Library, MatchField, Scope, SortKey, StudyQuery,
};

const IMAGE: &str = "![A cell](media/0000000000000000000000000000000000000000000000000000000000000000.png)";

fn boxed(number: u16, name: &str) -> String {
    format!(
        "{{{{c{number}::image-occlusion:rect:left=.{number}:top=.1:width=.1:height=.1:name={name}:oi=1}}}}"
    )
}

fn cell(boxes: &[(u16, &str)]) -> String {
    let boxes: Vec<String> = boxes.iter().map(|(n, name)| boxed(*n, name)).collect();
    format!("Which part?\n\n{IMAGE}\n\n{}", boxes.join("\n"))
}

fn library(front: &str) -> (Library, CardId) {
    let (mut lib, _) = device_at(T0);
    let deck = lib.create_deck("Cells", None).unwrap();
    let id = lib.add_card(deck, card(CardKind::Picture, front)).unwrap();
    (lib, id)
}

/// When the library's one card is next asked.
fn due(lib: &Library) -> Option<i64> {
    lib.browse(&BrowseQuery::default(), None, 10).unwrap().rows[0].due
}

fn cloze(n: u16) -> PromptKey {
    PromptKey::cloze(n).unwrap()
}

fn asked(lib: &Library, mode: StudyMode) -> Vec<(PromptKey, Option<String>, Vec<String>)> {
    let query = StudyQuery { scope: Scope::All, mode, day: Day::utc(T0), cards: None, ask: Ask::Today };
    let page = lib.study(&query, None, 50).unwrap();
    page.prompts.into_iter().map(|p| (p.view.prompt.key, p.answer, p.options)).collect()
}

#[test]
fn each_box_is_its_own_question_and_joined_ones_are_one() {
    let (lib, _) = library(&cell(&[(1, "Nucleus"), (2, "Vacuole"), (2, "Vacuole"), (4, "")]));
    let keys: Vec<_> = asked(&lib, StudyMode::Flip).into_iter().map(|a| a.0).collect();
    assert_eq!(keys, [cloze(1), cloze(2), cloze(4)]);
}

#[test]
fn a_box_written_in_the_picture_s_own_words_asks_nothing() {
    let front = format!("![{}](media/{}.png)\n{}", boxed(1, "X"), "0".repeat(64), boxed(2, "Nucleus"));
    let (lib, _) = library(&front);
    assert_eq!(asked(&lib, StudyMode::Flip).into_iter().map(|a| a.0).collect::<Vec<_>>(), [cloze(2)]);
}

#[test]
fn moving_or_naming_a_box_keeps_its_progress_and_a_broken_one_s_waits() {
    let front = cell(&[(1, "Nucleus"), (2, "Vacuole")]);
    let (mut lib, id) = library(&front);
    let first = PromptRef { card: id, key: cloze(1) };
    lib.review(first, Grade::Good, StudyMode::Flip, 1_000).unwrap();
    let first_due = due(&lib);
    assert!(first_due.is_some());
    let moved = front.replace("left=.1:", "left=.7:").replace("name=Nucleus", "name=Nuclear pore");
    lib.edit_card(id, vec![CardField::Front(moved.clone())]).unwrap();
    assert_eq!(due(&lib), first_due);
    lib.edit_card(id, vec![CardField::Front(moved.replace("left=.7:", ""))]).unwrap();
    assert_eq!(asked(&lib, StudyMode::Cram).len(), 1, "it can't be asked while it can't be read");
    lib.edit_card(id, vec![CardField::Front(moved)]).unwrap();
    assert_eq!(due(&lib), first_due);
}

#[test]
fn a_box_s_name_is_its_answer_and_the_others_names_are_the_wrong_ones() {
    let (lib, _) = library(&cell(&[(1, "Nucleus"), (2, "Vacuole"), (3, "Cell wall"), (4, "Stoma"), (5, "")]));
    let typed = asked(&lib, StudyMode::Typed);
    assert_eq!(typed.len(), 4, "a box with no name has nothing to type");
    assert_eq!(typed[0].1.as_deref(), Some("Nucleus"));
    let choices = asked(&lib, StudyMode::MultipleChoice);
    assert_eq!(choices.len(), 4);
    let mut options = choices[0].2.clone();
    options.sort();
    assert_eq!(options, ["Cell wall", "Nucleus", "Stoma", "Vacuole"]);
}

#[test]
fn a_picture_s_own_names_are_all_choices_however_many_have_none() {
    let mut boxes: Vec<(u16, &str)> = (1..=8).map(|n| (n, "")).collect();
    boxes.extend([(9, "Nucleus"), (10, "Vacuole"), (11, "Cell wall"), (12, "Stoma")]);
    let (lib, _) = library(&cell(&boxes));
    let choices = asked(&lib, StudyMode::MultipleChoice);
    assert_eq!(choices.iter().map(|c| c.0).collect::<Vec<_>>(), [cloze(9), cloze(10), cloze(11), cloze(12)]);
    assert!(choices.iter().all(|c| c.2.len() == 4));
}

#[test]
fn a_name_is_read_as_it_is_written_not_as_markdown() {
    let answer = |name: &str| answer_of(CardKind::Picture, cloze(1), &boxed(1, name), "Back");
    assert_eq!(answer("2 * 3 * 4"), Some(Answer { text: "2 * 3 * 4".into(), code: false }));
    assert_eq!(answer("`x`"), Some(Answer { text: "`x`".into(), code: false }));
    assert_eq!(answer(""), None);
    assert_eq!(answer(&"a".repeat(61)), None);
    let two = format!("{}{}", boxed(1, "Red"), boxed(1, "Blue"));
    assert_eq!(
        answer_of(CardKind::Picture, cloze(1), &two, ""),
        Some(Answer { text: "Red \u{2026} Blue".into(), code: false })
    );
}

#[test]
fn a_list_shows_the_question_and_never_a_name() {
    let (mut lib, id) = library(&cell(&[(1, "Nucleus")]));
    let rows = |lib: &Library| lib.browse(&BrowseQuery::default(), None, 10).unwrap().rows;
    assert_eq!(rows(&lib)[0].front, "Which part?");
    let bare = format!("{}\n{IMAGE}", boxed(1, "Nucleus"));
    lib.edit_card(id, vec![CardField::Front(bare)]).unwrap();
    assert_eq!(rows(&lib)[0].front, IMAGE);
    // Even past where a row stops reading.
    let long: Vec<String> = (1..=9).map(|n| boxed(n, &"Nucleus".repeat(40))).collect();
    lib.edit_card(id, vec![CardField::Front(long.join("\n"))]).unwrap();
    assert_eq!(rows(&lib)[0].front, "");
    // Even when that is part way through its first box.
    let corners = ".1,.1 .2,.1 .2,.2 ".repeat(150);
    let ragged = format!(
        "{{{{c1::image-occlusion:polygon:left=.1:top=.1:name=Nucleus:points={}}}}}",
        corners.trim_end()
    );
    lib.edit_card(id, vec![CardField::Front(ragged)]).unwrap();
    assert_eq!(rows(&lib)[0].front, "");
    let sorted = BrowseQuery {
        sort: Some(CardSort { key: SortKey::Question, reversed: false }),
        ..BrowseQuery::default()
    };
    assert_eq!(lib.browse(&sorted, None, 10).unwrap().rows.len(), 1);
}

#[test]
fn a_removed_card_is_named_by_its_question() {
    let (mut lib, id) = library(&cell(&[(1, "Nucleus")]));
    lib.delete(EntityRef::Card(id)).unwrap();
    assert_eq!(lib.recently_deleted(T0 + 1_000).unwrap()[0].name, "Which part?");
}

#[test]
fn search_finds_the_question_and_names_but_not_how_a_box_is_written() {
    let (mut lib, id) = library(&cell(&[(1, "Nucleus"), (2, "Left ventricle")]));
    let found = |lib: &Library, text: &str| {
        let query = BrowseQuery { text: text.into(), ..BrowseQuery::default() };
        lib.browse(&query, None, 10).unwrap().rows.len()
    };
    for text in ["which", "NUCLEUS", "ventricle left", "nu", "cell"] {
        assert_eq!(found(&lib, text), 1, "{text:?}");
    }
    for text in ["image-occlusion", "rect", "width", "oi", "c1", "name", "which height"] {
        assert_eq!(found(&lib, text), 0, "{text:?}");
    }
    // The same words on any other card are its own.
    lib.edit_card(id, vec![CardField::Kind(CardKind::Basic)]).unwrap();
    assert_eq!(found(&lib, "width"), 1);
}

#[test]
fn search_finds_a_name_with_the_marks_a_box_is_written_with() {
    let (mut lib, id) = library(&cell(&[(1, r"C\:N bond"), (2, r"set \{a\}"), (3, r"root\\stem")]));
    let found = |lib: &Library, text: &str| {
        let query = BrowseQuery { text: text.into(), ..BrowseQuery::default() };
        lib.browse(&query, None, 10).unwrap().rows.len()
    };
    for text in ["C:N", "c:n bond", "{a}", r"root\stem", r"t\s which", ":N"] {
        assert_eq!(found(&lib, text), 1, "{text:?}");
    }
    for text in [r"C\:N", "N:C", "left=.1:top"] {
        assert_eq!(found(&lib, text), 0, "{text:?}");
    }
    // Some of its marks written plainly, as other apps may.
    lib.edit_card(id, vec![CardField::Front(cell(&[(1, r"C:N\{a\} long:name")]))]).unwrap();
    for text in ["C:N{a}", "{a}", "long:name", "ng:na c:n"] {
        assert_eq!(found(&lib, text), 1, "{text:?}");
    }
    assert_eq!(found(&lib, r"C:N\{a\}"), 0);
    // Any other card is found by what it holds, as typed.
    lib.edit_card(id, vec![CardField::Kind(CardKind::Basic), CardField::Front("std::io".into())]).unwrap();
    assert_eq!((found(&lib, "std::io"), found(&lib, "std:io"), found(&lib, r"std\:\:io")), (1, 0, 0));
    lib.edit_card(id, vec![CardField::Front(r"std\:\:io".into())]).unwrap();
    assert_eq!((found(&lib, "std::io"), found(&lib, r"std\:\:io")), (0, 1));
}

#[test]
fn another_app_s_search_reads_a_picture_card_as_a_list_does() {
    let (lib, _) = library(&cell(&[(1, r"C\:N bond")]));
    let found = |text: &str| lib.match_cards(&CardMatch::Text(text.into())).unwrap().len();
    assert_eq!((found("c:n"), found("which"), found("cell")), (1, 1, 1));
    assert_eq!((found("rect"), found("image-occlusion"), found("width")), (0, 0, 0));
    let field =
        |pattern: &str| lib.match_cards(&CardMatch::Field(MatchField::Front, pattern.into())).unwrap().len();
    assert_eq!((field("*c:n*"), field("which*")), (1, 1));
    assert_eq!((field("*rect*"), field("*left=.1*")), (0, 0));
}

#[test]
fn a_picture_card_crosses_to_another_device() {
    let front = cell(&[(1, "Nucleus")]);
    let (lib, id) = library(&front);
    let (mut other, _) = device_at(T0);
    send(&lib, &mut other);
    let there = other.card(id).unwrap().unwrap();
    assert_eq!((there.kind, there.front.as_str()), (CardKind::Picture, front.as_str()));
    assert!(there.front_html.contains("class=\"kata-picture\""), "{}", there.front_html);
    assert_eq!(there.front_html, lib.card(id).unwrap().unwrap().front_html);
}

#[test]
fn a_card_opened_to_edit_says_which_questions_were_ever_studied() {
    let front = cell(&[(1, "Nucleus"), (2, "Vacuole"), (3, "Cell wall")]);
    let (mut lib, id) = library(&front);
    let studied = |lib: &Library| lib.card_for_edit(id).unwrap().unwrap().studied;
    assert_eq!(studied(&lib), []);
    for n in [1, 3] {
        lib.review(PromptRef { card: id, key: cloze(n) }, Grade::Good, StudyMode::Flip, 1_000).unwrap();
    }
    assert_eq!(studied(&lib), [cloze(1), cloze(3)]);
    // One removed since still has its progress: its number isn't free.
    lib.edit_card(id, vec![CardField::Front(cell(&[(1, "Nucleus"), (2, "Vacuole")]))]).unwrap();
    assert_eq!(studied(&lib), [cloze(1), cloze(3)]);
}
