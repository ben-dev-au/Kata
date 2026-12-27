// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes from the older Image Occlusion Enhanced add-on, one for each part
//! of a picture, joined into one picture card for each picture.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use common::{Entry, LEGACY_SCHEMA, legacy_with, read_bytes, with_media_list};
use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_import::plan::{self, Again, ImportPlan, SkipWhy};
use kata_import::{Limits, Package};
use kata_render::Picture;

const NOW: i64 = 1_803_945_600_000;
/// The add-on's fields, in its order.
const FIELDS: [&str; 11] = [
    "ID (hidden)",
    "Header",
    "Image",
    "Question Mask",
    "Footer",
    "Remarks",
    "Sources",
    "Extra 1",
    "Extra 2",
    "Answer Mask",
    "Original Mask",
];

/// One note as the add-on makes it: a part of a picture.
#[derive(Clone)]
struct Part {
    /// The picture's id and mode, `<id>-ao`.
    set: &'static str,
    number: u32,
    remarks: &'static str,
    tags: &'static str,
}

fn part(set: &'static str, number: u32) -> Part {
    Part { set, number, remarks: "From a <b>leaf</b>", tags: "cells" }
}

impl Part {
    fn fields(&self) -> [String; 11] {
        let Part { set, number, remarks, .. } = self;
        let image = |name: String| format!("<img src=\"{name}\" />");
        [
            format!("{set}-{number}"),
            "Which part?".into(),
            image("cell.png".into()),
            image(format!("{set}-{number}-Q.svg")),
            String::new(),
            (*remarks).into(),
            String::new(),
            String::new(),
            String::new(),
            image(format!("{set}-{number}-A.svg")),
            image(format!("{set}-O.svg")),
        ]
    }
}

/// Mask files, by name.
type Files = Vec<(&'static str, String)>;

/// A mask file as the add-on's editor writes one, holding `shapes`.
fn file(shapes: &str) -> String {
    format!(
        "<svg width=\"200\" height=\"100\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:svg=\"http://www.w3.org/2000/svg\">\n\
         <!-- made up -->\n<g>\n<title>Labels</title>\n</g>\n<g>\n<title>Masks</title>\n{shapes}\n</g>\n</svg>"
    )
}

fn rect(id: &str, x: u32) -> String {
    format!(
        "<rect id=\"{id}\" x=\"{x}\" y=\"10\" width=\"20\" height=\"10\" fill=\"#FFEBA2\" stroke=\"#2D2D2D\"/>"
    )
}

/// A package of `parts`, one card each, answered once, and the mask `files`.
fn package_named(type_name: &str, parts: &[Part], files: &[(&str, String)]) -> Package {
    package_of(type_name, parts, files, 1)
}

/// As [`package`], each note with `cards` cards, as an altered type makes.
fn with_cards(parts: &[Part], files: &[(&str, String)], cards: i64) -> Package {
    package_of("Image Occlusion Enhanced", parts, files, cards)
}

fn package_of(type_name: &str, parts: &[Part], files: &[(&str, String)], cards: i64) -> Package {
    let fields: Vec<String> =
        FIELDS.iter().enumerate().map(|(i, f)| format!("{{\"name\": \"{f}\", \"ord\": {i}}}")).collect();
    let shown = |names: &[&str]| {
        names.iter().fold(String::new(), |mut out, n| {
            let _ = write!(out, "{{{{#{n}}}}}<div>{{{{{n}}}}}</div>{{{{/{n}}}}}");
            out
        })
    };
    let models = format!(
        "{{\"9\": {{\"id\": 9, \"name\": \"{type_name}\", \"type\": 0, \"css\": \".card {{}}\", \"flds\": [{}], \
         \"tmpls\": [{{\"name\": \"IO Card\", \"ord\": 0, \"qfmt\": \"{}\", \"afmt\": \"{}\"}}]}}}}",
        fields.join(", "),
        shown(&["Header", "Image", "Question Mask", "Footer"]),
        shown(&["Header", "Image", "Answer Mask", "Footer", "Remarks", "Sources", "Extra 1", "Extra 2"]),
    );
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute("UPDATE col SET models = ?1", [&models]).unwrap();
        for (i, part) in (1_i64..).zip(parts) {
            c.execute(
                "INSERT INTO notes VALUES (?1, ?2, 9, ?3, ?4, ?5)",
                rusqlite::params![i, format!("g{i}"), 5 + i, part.tags, part.fields().join("\u{1f}")],
            )
            .unwrap();
            for ord in 0..cards {
                let card = i * 10 + ord;
                c.execute("INSERT INTO cards VALUES (?1, ?2, 1, ?3, 2, 2)", [card, i, ord]).unwrap();
                c.execute(
                    "INSERT INTO revlog VALUES (?1, ?2, 3, 4000, 1)",
                    [1_700_000_100_000 + i + ord * 1_000, card],
                )
                .unwrap();
            }
        }
    });
    let mut names = BTreeMap::from([("0".to_string(), "cell.png".to_string())]);
    let mut extra = vec![Entry::stored("0", b"\x89PNG\r\n\x1a\nmade up".to_vec())];
    for (i, (name, svg)) in (1..).zip(files) {
        names.insert(i.to_string(), (*name).to_string());
        extra.push(Entry::deflated(&i.to_string(), svg.clone().into_bytes()));
    }
    let list = serde_json::to_vec(&names).unwrap();
    read_bytes(&with_media_list(&bytes, list, extra), &Limits::DEFAULT).unwrap()
}

fn package(parts: &[Part], files: &[(&str, String)]) -> Package {
    package_named("Image Occlusion Enhanced", parts, files)
}

fn planned(package: &Package) -> ImportPlan {
    plan::build(package, &HashMap::new(), Again::Update, NOW)
}

#[test]
fn a_pictures_notes_are_one_card_with_their_progress() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60), rect("a1-ao-3", 100)].concat();
    let parts = [part("a1-ao", 2), Part { tags: "leaf cells", ..part("a1-ao", 1) }];
    let package = package(&parts, &[("a1-ao-O.svg", file(&shapes))]);
    let plan = planned(&package);
    assert_eq!(plan.skipped, []);
    assert_eq!(plan.cards.len(), 1);
    let card = &plan.cards[0].card;
    assert_eq!(card.new.kind, CardKind::Picture);
    // Its third part has no card here, so it only covers.
    assert_eq!(
        card.new.front,
        "Which part?\n\n![](cell.png)\n\n\
         {{c1::image-occlusion:rect:left=.1:top=.1:width=.1:height=.1:oi=1}}\n\
         {{c2::image-occlusion:rect:left=.3:top=.1:width=.1:height=.1:oi=1}}\n\
         {{c0::image-occlusion:rect:left=.5:top=.1:width=.1:height=.1:oi=1}}"
    );
    assert_eq!(card.new.extra, "From a **leaf**");
    let mut tags = card.new.tags.clone();
    tags.sort();
    assert_eq!(tags, ["cells", "leaf"]);
    // Only the picture is stored, never the masks.
    assert_eq!(plan.cards[0].images, ["cell.png"]);
    // Note 1 is part 2, note 2 is part 1: each answer is on its own part.
    let answers: Vec<_> = card.reviews.iter().map(|r| (r.key, r.at_ms)).collect();
    let cloze = |n: u16| PromptKey::Cloze(n.try_into().unwrap());
    assert_eq!(answers.len(), 2);
    assert!(answers.contains(&(cloze(1), 1_700_000_100_002)), "{answers:?}");
    assert!(answers.contains(&(cloze(2), 1_700_000_100_001)), "{answers:?}");
    let types: Vec<_> = plan.types.iter().map(|t| (t.kind, t.notes)).collect();
    assert_eq!(types, [(CardKind::Picture, 1)]);
}

#[test]
fn hiding_one_covers_only_the_part_asked() {
    let shapes = [rect("a1-oa-1", 20), rect("a1-oa-2", 60), rect("a1-oa-3", 100)].concat();
    let plan = planned(&package(&[part("a1-oa", 1), part("a1-oa", 3)], &[("a1-oa-O.svg", file(&shapes))]));
    let front = &plan.cards[0].card.new.front;
    let read = Picture::read(front);
    let numbers: Vec<Vec<u16>> =
        read.boxes.iter().map(|b| b.numbers.iter().map(|n| n.get()).collect()).collect();
    assert_eq!(numbers, [[1], [3]]);
    assert!(read.boxes.iter().all(|b| !b.covers), "{front}");
}

#[test]
fn every_shape_the_editor_draws_is_read() {
    let shapes = "\
        <ellipse id=\"a1-ao-1\" cx=\"50\" cy=\"50\" rx=\"20\" ry=\"10\"/>\
        <path id=\"a1-ao-2\" d=\"m100,10l40,0l0,20l-40,0z\"/>\
        <rect id=\"a1-ao-3\" x=\"20\" y=\"10\" width=\"20\" height=\"10\" transform=\"rotate(90 30 15)\"/>\
        <rect id=\"a1-ao-4\" x=\"20\" y=\"10\" width=\"20\" height=\"20\" transform=\"rotate(45 30 20)\"/>\
        <g id=\"a1-ao-5\" transform=\"translate(10,0)\"><rect id=\"svg_1\" x=\"0\" y=\"0\" width=\"20\" height=\"10\"/>\
        <circle id=\"svg_2\" cx=\"100\" cy=\"50\" r=\"10\"/></g>\
        <path id=\"a1-ao-6\" d=\"M0 0C0 20 40 20 40 0Z\"/>";
    let parts: Vec<Part> = (1..=6).map(|n| part("a1-ao", n)).collect();
    let plan = planned(&package(&parts, &[("a1-ao-O.svg", file(shapes))]));
    let read = Picture::read(&plan.cards[0].card.new.front);
    assert_eq!(read.broken, [""; 0]);
    let at = |number: u16| -> Vec<(&str, [f64; 4])> {
        let asked = read.boxes.iter().filter(|b| b.numbers.iter().any(|n| n.get() == number));
        asked.map(|b| (b.form.name(), b.at)).collect()
    };
    assert_eq!(at(1), [("ellipse", [15.0, 40.0, 20.0, 20.0])]);
    assert_eq!(at(2), [("polygon", [50.0, 10.0, 20.0, 20.0])]);
    // Turned a quarter it is a box still; turned less, its corners.
    assert_eq!(at(3), [("rect", [12.5, 5.0, 5.0, 20.0])]);
    assert_eq!(at(4), [("polygon", [7.93, 5.86, 14.14, 28.28])]);
    // A group is one part: its shapes are asked together.
    assert_eq!(at(5), [("rect", [5.0, 0.0, 10.0, 10.0]), ("ellipse", [50.0, 40.0, 10.0, 20.0])]);
    // A curve reaches three quarters of the way to its handles.
    assert_eq!(at(6), [("polygon", [0.0, 0.0, 20.0, 15.0])]);
}

#[test]
fn a_view_box_sets_the_scale() {
    let svg = file(&rect("a1-ao-1", 20))
        .replace("width=\"200\" height=\"100\"", "viewBox=\"10 0 100 50\" width=\"900px\"");
    let plan = planned(&package(&[part("a1-ao", 1)], &[("a1-ao-O.svg", svg)]));
    assert_eq!(Picture::read(&plan.cards[0].card.new.front).boxes[0].at, [10.0, 20.0, 20.0, 20.0]);
}

#[test]
fn a_part_with_words_of_its_own_is_a_card_of_its_own() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60)].concat();
    let parts = [part("a1-ao", 1), Part { remarks: "Another word", ..part("a1-ao", 2) }];
    let package = package(&parts, &[("a1-ao-O.svg", file(&shapes))]);
    let plan = planned(&package);
    let extras: Vec<&str> = plan.cards.iter().map(|c| c.card.new.extra.as_str()).collect();
    assert_eq!(extras, ["From a **leaf**", "Another word"]);
    let sources: Vec<&str> = plan.cards.iter().map(|c| c.card.source.as_ref().unwrap().id.as_str()).collect();
    assert_eq!(sources, ["anki:ioe:a1-ao", "anki:ioe:a1-ao-2"]);
}

#[test]
fn a_picture_that_cannot_be_read_whole_is_left_out_and_listed() {
    let good = rect("a1-ao-1", 20);
    let one = || vec![part("a1-ao", 1)];
    let cases: Vec<(&str, Vec<Part>, Files)> = vec![
        ("no mask file", one(), vec![]),
        ("not a drawing", one(), vec![("a1-ao-O.svg", "words".into())]),
        ("cut short", one(), vec![("a1-ao-O.svg", file(&good)[..200].into())]),
        (
            "a label",
            one(),
            vec![("a1-ao-O.svg", file(&format!("{good}<text id=\"svg_2\" x=\"1\" y=\"1\">Leaf</text>")))],
        ),
        (
            "a shape with no card's name",
            one(),
            vec![("a1-ao-O.svg", file(&format!("{good}{}", rect("svg_9", 60))))],
        ),
        (
            "a shape of another picture",
            one(),
            vec![("a1-ao-O.svg", file(&format!("{good}{}", rect("b2-ao-2", 60))))],
        ),
        ("no shape for the card", one(), vec![("a1-ao-O.svg", file(&rect("a1-ao-2", 20)))]),
        (
            "a shape with no size",
            one(),
            vec![("a1-ao-O.svg", file(&good.replace("width=\"20\"", "width=\"0\"")))],
        ),
        ("an arc", one(), vec![("a1-ao-O.svg", file("<path id=\"a1-ao-1\" d=\"M0 0A5 5 0 0 1 9 9Z\"/>"))]),
        (
            "no size",
            one(),
            vec![("a1-ao-O.svg", file(&good).replace("width=\"200\" height=\"100\"", "width=\"100%\""))],
        ),
        (
            "a mode Kata doesn't know",
            vec![part("a1-xx", 1)],
            vec![("a1-xx-O.svg", file(&rect("a1-xx-1", 20)))],
        ),
        (
            "two notes for a part",
            vec![part("a1-ao", 1), part("a1-ao", 1)],
            vec![("a1-ao-O.svg", file(&good))],
        ),
    ];
    // Whatever the type is called, and never as an ordinary card.
    for name in ["Image Occlusion Enhanced", "Anatomy"] {
        for (what, parts, files) in &cases {
            let plan = planned(&package_named(name, parts, files));
            assert!(plan.cards.is_empty(), "{what}: {:?}", plan.cards);
            let listed = u32::try_from(parts.len()).unwrap();
            assert_eq!(plan.skipped, [(SkipWhy::ImageOcclusion, listed)], "{what}");
        }
    }
}

#[test]
fn one_bad_picture_leaves_the_others_and_ordinary_notes_alone() {
    let mut parts = vec![part("a1-ao", 1), part("b2-ao", 1)];
    parts.push(part("b2-ao", 2));
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20))), ("b2-ao-O.svg", "words".into())];
    let plan = planned(&package_named("Anatomy", &parts, &files));
    assert_eq!(plan.cards.len(), 1);
    assert_eq!(plan.skipped, [(SkipWhy::ImageOcclusion, 2)]);
}

#[test]
fn a_part_with_two_cards_keeps_the_first_and_never_asks_another_part() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60)].concat();
    let mut parts = vec![part("a1-ao", 1)];
    for more in [0, 1] {
        if more == 1 {
            parts.push(part("a1-ao", 2));
        }
        let package = with_cards(&parts, &[("a1-ao-O.svg", file(&shapes))], 2);
        let plan = planned(&package);
        assert_eq!(plan.cards.len(), 1);
        let keys: Vec<PromptKey> = plan.cards[0].card.reviews.iter().map(|r| r.key).collect();
        let first = |n: u16| PromptKey::Cloze(n.try_into().unwrap());
        assert_eq!(keys, (1..=more + 1).map(first).collect::<Vec<_>>());
    }
}

#[test]
fn notes_copied_with_other_words_each_have_an_id_of_their_own() {
    let parts: Vec<Part> =
        ["a", "b", "c", "d", "e"].map(|remarks| Part { remarks, ..part("a1-ao", 1) }).to_vec();
    let plan = planned(&package(&parts, &[("a1-ao-O.svg", file(&rect("a1-ao-1", 20)))]));
    let mut ids: Vec<String> = plan.cards.iter().map(|c| c.card.source.clone().unwrap().id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 5, "{ids:?}");
}

#[test]
fn shapes_too_long_for_a_card_are_left_out() {
    let corners = "1 1 ".repeat(1_500);
    let shapes = (1..=40).fold(String::new(), |mut out, n| {
        let _ = write!(out, "<path id=\"a1-ao-{n}\" d=\"M0 0 L9 0 L0 9 L{corners}Z\"/>");
        out
    });
    let plan = planned(&package(&[part("a1-ao", 1)], &[("a1-ao-O.svg", file(&shapes))]));
    assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]));
}

#[test]
fn the_same_file_read_again_matches_its_cards() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60)].concat();
    let files = [("a1-ao-O.svg", file(&shapes))];
    let ids = |parts: &[Part]| -> Vec<String> {
        planned(&package(parts, &files)).cards.iter().map(|c| c.card.source.clone().unwrap().id).collect()
    };
    // A part deleted from the source, or a card moved about, leaves the picture's id.
    assert_eq!(ids(&[part("a1-ao", 1), part("a1-ao", 2)]), ids(&[part("a1-ao", 2)]));
}
