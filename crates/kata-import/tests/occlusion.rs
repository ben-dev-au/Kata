// SPDX-License-Identifier: AGPL-3.0-or-later
//! Anki's own image occlusion notes as picture cards.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use kata_core::clock::ManualClock;
use kata_core::ids::PromptKey;
use kata_core::model::{CardKind, Grade};
use kata_core::store::Library;
use kata_import::apply::apply;
use kata_import::plan::{self, Again, Choices, ImportPlan, RowChoice, Side, SkipWhy, TagChoice};
use kata_import::{
    MediaEntry, Note, NoteType, Package, SourceCard, SourceKind, SourceReview, SourceState, Template,
};

const NOW: i64 = 1_803_945_600_000;
const RECT: &str = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:oi=1}}";
const OVAL: &str = "{{c3::image-occlusion:ellipse:left=.5:top=.2:rx=.1:ry=.1:fill=#ff0000:oi=1}}";
const CELL: &str = "<img src=\"cell (1).png\">";

/// Anki's image occlusion type with its fields named in another language,
/// and these notes, each with cards for the first and third questions; the
/// third was answered once.
fn package(notes: &[[&str; 5]]) -> Package {
    let names = ["Ocultación", "Imagen", "Cabecera", "Detrás extra", "Comentarios"];
    let side = |more: &str| {
        format!(
            "{{{{#Cabecera}}}}<div>{{{{Cabecera}}}}</div>{{{{/Cabecera}}}}<div style=\"display: none\">{{{{cloze:Ocultación}}}}</div>{{{{Imagen}}}}{more}"
        )
    };
    let mut out = Package {
        source: SourceKind::Anki,
        name: "made-up".into(),
        decks: [(1, vec!["Cells".to_string()])].into(),
        types: [(
            8,
            NoteType {
                name: "Oclusión de imagen".into(),
                fields: names.map(str::to_owned).to_vec(),
                templates: vec![Template {
                    name: "1".into(),
                    front: side(""),
                    back: side("{{Detrás extra}}"),
                }],
                css: String::new(),
                cloze: true,
            },
        )]
        .into(),
        notes: Vec::new(),
        cards: Vec::new(),
        reviews: Vec::new(),
        media: BTreeMap::from([("cell (1).png".into(), MediaEntry { entry: "0".into(), size: 9 })]),
        skipped: Vec::new(),
    };
    for (id, fields) in (1_i64..).zip(notes) {
        out.notes.push(Note {
            id,
            guid: format!("g{id}"),
            mid: 8,
            modified_s: 5,
            fields: fields.map(str::to_owned).to_vec(),
            tags: vec!["cells".into()],
        });
        for ord in [0, 2] {
            let card = id * 10 + i64::from(ord);
            out.cards.push(SourceCard {
                id: card,
                note: id,
                deck: 1,
                ord,
                state: SourceState::Review,
                suspended: false,
            });
        }
        let (card, at_ms) = (id * 10 + 2, 1_700_000_100_000);
        out.reviews.push(SourceReview { card, at_ms, grade: 3, duration_ms: 4_000, kind: 1 });
    }
    out
}

fn planned(package: &Package, choices: impl Into<Choices>) -> ImportPlan {
    plan::build(package, &HashMap::new(), choices, NOW)
}

#[test]
fn a_note_becomes_one_picture_card_with_its_progress() {
    let shapes = format!("{RECT}<br>{OVAL}<br>");
    let plan = planned(
        &package(&[[&shapes, CELL, "Which <b>part</b>?", "Seen in <i>leaves</i>.", "never shown"]]),
        Again::Update,
    );
    assert_eq!(plan.skipped, []);
    let card = &plan.cards[0].card;
    assert_eq!(card.new.kind, CardKind::Picture);
    assert_eq!(card.new.front, format!("Which **part**?\n\n![](cell%20(1).png)\n\n{RECT}\n{OVAL}"));
    assert_eq!((card.new.back.as_str(), card.new.extra.as_str()), ("", "Seen in *leaves*."));
    assert_eq!(card.new.tags, ["cells"]);
    let answers: Vec<_> = card.reviews.iter().map(|r| (r.key, r.grade)).collect();
    assert_eq!(answers, [(PromptKey::cloze(3).unwrap(), Grade::Good)]);
    assert_eq!(plan.cards[0].images, ["cell (1).png"]);
    assert_eq!(plan.media.images, 1);
}

#[test]
fn the_type_says_where_its_fields_go() {
    let plan = planned(&package(&[[RECT, CELL, "", "", ""]]), Again::Update);
    let t = &plan.types[0];
    assert_eq!((t.kind, t.notes), (CardKind::Picture, 1));
    let sides: Vec<Side> = t.fields.iter().map(|(_, side)| *side).collect();
    assert_eq!(sides, [Side::Picture, Side::Picture, Side::Front, Side::Extra, Side::Out]);
}

#[test]
fn one_that_cannot_be_read_whole_is_left_out_and_listed() {
    let broken = format!("{RECT}<br>{{{{c3::image-occlusion:rect:left=.1}}}}");
    let words = format!("{RECT}<br>{{{{c3::an ordinary cloze}}}}");
    let plan = planned(
        &package(&[
            [RECT, CELL, "good", "", ""],
            [&broken, CELL, "a shape with no size", "", ""],
            [&words, CELL, "a question that is no shape", "", ""],
            ["", CELL, "no shapes", "", ""],
            [RECT, "", "no picture", "", ""],
            [RECT, "<img src=\"a.png\"><img src=\"b.png\">", "two pictures", "", ""],
        ]),
        Again::Update,
    );
    assert_eq!(plan.skipped, [(SkipWhy::ImageOcclusion, 5)]);
    assert_eq!(plan.cards.len(), 1);
}

#[test]
fn a_picture_card_stays_one_whatever_is_chosen() {
    let package = package(&[[RECT, CELL, "Which?", "note", "remark"]]);
    let asked = |kind| {
        let row = RowChoice {
            kind: Some(kind),
            tags: [("extra".to_string(), TagChoice::Add)].into(),
            ..RowChoice::default()
        };
        let mut choices = Choices::default();
        choices.decks.insert(Vec::new(), row);
        // Every field somewhere else, the picture's own too.
        choices.fields.insert("8".into(), vec![Side::Out, Side::Out, Side::Back, Side::Out, Side::Extra]);
        choices
    };
    for kind in [CardKind::Basic, CardKind::Cloze, CardKind::Typed, CardKind::Reversed] {
        let plan = planned(&package, asked(kind));
        let new = &plan.cards[0].card.new;
        assert_eq!(new.kind, CardKind::Picture, "{kind:?}");
        assert_eq!(new.front, format!("![](cell%20(1).png)\n\n{RECT}"));
        // The fields that can be moved are.
        assert_eq!((new.back.as_str(), new.extra.as_str()), ("", "Which?\n\nremark"));
        assert_eq!(new.tags, ["cells", "extra"]);
    }
}

#[test]
fn no_other_card_can_be_made_a_picture() {
    let mut package = package(&[["one", "two", "", "", ""]]);
    let t = package.types.get_mut(&8).unwrap();
    (t.name, t.cloze) = ("Words".into(), false);
    let mut choices = Choices::default();
    choices.decks.insert(Vec::new(), RowChoice { kind: Some(CardKind::Picture), ..RowChoice::default() });
    let plan = planned(&package, choices);
    assert_eq!(plan.cards[0].card.new.kind, CardKind::Basic);
}

#[test]
fn a_row_says_the_question_and_never_a_shape() {
    let front = format!("Which part?\n\n![A cell](cell.png)\n\n{RECT}");
    assert_eq!(plan::front_line(CardKind::Picture, &front), "Which part?");
    assert_eq!(plan::front_line(CardKind::Picture, &format!("![](cell.png)\n\n{RECT}")), "");
    let package = package(&[[RECT, "", "No picture here", "", ""]]);
    assert_eq!(plan::note_line(&package.notes[0]), "No picture here");
}

#[test]
fn a_picture_beside_the_words_never_takes_the_place_of_the_one_asked() {
    let beside = "Seen <img src=\"stem.png\"> here";
    let plan = planned(
        &package(&[
            [RECT, CELL, beside, "", ""],
            [RECT, CELL, beside, "", ""],
            [RECT, "", beside, "", ""],
            [RECT, "", beside, "", ""],
            [RECT, "", beside, "", ""],
        ]),
        Again::Update,
    );
    assert_eq!(plan.cards.len(), 2);
    assert_eq!(plan.skipped, [(SkipWhy::ImageOcclusion, 3)]);
    assert!(plan.cards[0].card.new.front.ends_with(&format!("![](cell%20(1).png)\n\n{RECT}")));
}

#[test]
fn a_picture_only_told_with_the_answer_is_never_the_one_asked() {
    for front in [
        "{{Cabecera}}{{cloze:Ocultación}}",
        "{{type:cloze:Ocultación}}",
        "{{type:Cabecera}}",
        "{{cloze:Ocultación}}{{type:Imagen}}",
    ] {
        let mut package = package(&[[RECT, CELL, "Which part?", "", ""]]);
        package.types.get_mut(&8).unwrap().templates[0].front = front.into();
        let plan = planned(&package, Again::Update);
        assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]), "{front}");
    }
    // Shown as well, it is asked about however else it is named.
    let mut package = package(&[[RECT, CELL, "Which part?", "", ""]]);
    package.types.get_mut(&8).unwrap().templates[0].front =
        "{{cloze:Ocultación}}{{Imagen}}{{type:Imagen}}".into();
    let plan = planned(&package, Again::Update);
    assert_eq!((plan.cards.len(), plan.skipped), (1, vec![]));
}

#[test]
fn one_note_with_a_shape_never_makes_its_type_a_picture_s() {
    let typed = |cloze: bool, notes: &[[&str; 5]]| {
        let mut package = package(notes);
        let t = package.types.get_mut(&8).unwrap();
        (t.name, t.cloze) = ("Words".into(), cloze);
        if !cloze {
            t.templates[0].front = "{{Ocultación}}".into();
            t.templates[0].back = "{{Imagen}}".into();
        }
        planned(&package, Again::Update)
    };
    let ordinary = ["{{c1::one}} and {{c3::two}}", "", "", "", ""];
    let plan = typed(true, &[ordinary, ordinary, [RECT, CELL, "", "", ""]]);
    let kinds: Vec<CardKind> = plan.cards.iter().map(|c| c.card.new.kind).collect();
    assert_eq!(kinds, [CardKind::Cloze; 2]);
    assert_eq!(plan.skipped, [(SkipWhy::ImageOcclusion, 1)]);
    // Where clozes ask nothing, it is only text.
    let plan =
        typed(false, &[["one", "two", "", "", ""], ["three", "four", "", "", ""], [RECT, "how", "", "", ""]]);
    assert_eq!((plan.cards.len(), plan.skipped.len()), (3, 0));
    assert_eq!(plan.cards[2].card.new.kind, CardKind::Basic);
}

#[test]
fn a_newer_note_whose_picture_cannot_be_kept_leaves_its_card_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(NOW))).unwrap();
    let lib = Mutex::new(lib);
    let import = |image: &str, question: &str, modified_s: i64| {
        let mut package = package(&[[RECT, image, question, "", ""]]);
        package.notes[0].modified_s = modified_s;
        let known = lib.lock().unwrap().sources("anki:").unwrap();
        let plan = plan::build(&package, &known, Choices::from(Again::Update), NOW);
        apply(&plan, None, &lib, &|_| {}, &AtomicBool::new(false)).unwrap()
    };
    let front = || {
        let lib = lib.lock().unwrap();
        let card = lib.sources("anki:").unwrap().into_values().next().unwrap().card;
        lib.card(card).unwrap().unwrap().front
    };
    let drawn =
        "<img src=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/%3E\">";
    assert_eq!(import(drawn, "Which part?", 5).added, 1);
    let made = front();
    assert!(made.contains("](media/"), "{made}");
    let summary = import("<img src=\"data:image/svg+xml,%3Csvg%3E%3Crect%3E\">", "Which one?", 9);
    assert_eq!((summary.updated, summary.skipped), (0, vec![(SkipWhy::Pictures, 1)]));
    assert_eq!(front(), made);
}
