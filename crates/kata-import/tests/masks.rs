// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes from the older Image Occlusion Enhanced add-on, one for each part
//! of a picture, joined into one picture card for each picture.

mod common;

use std::collections::HashMap;
use std::fmt::Write as _;

use common::parts::{
    CELL, Files, Part, bytes_asking, bytes_of, file, package, package_named, part, rect, with_cards,
};
use common::read_bytes;
use kata_core::ids::PromptKey;
use kata_core::model::CardKind;
use kata_import::plan::{self, Again, ImportPlan, SkipWhy};
use kata_import::{Limits, Package};
use kata_render::Picture;

const NOW: i64 = 1_803_945_600_000;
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
fn a_view_box_of_the_same_proportions_or_stretched_to_fit_is_read() {
    let shown = [
        "viewBox=\"0 0 100 50\"",
        // A size in whole pixels is a little out.
        "viewBox=\"0 0 100.3 50\"",
        "viewBox=\"0 0 100 100\" preserveAspectRatio=\"none\"",
    ];
    for shown in shown {
        let svg = file(&rect("a1-ao-1", 20)).replace("<svg ", &format!("<svg {shown} "));
        let plan = planned(&package(&[part("a1-ao", 1)], &[("a1-ao-O.svg", svg)]));
        assert_eq!(plan.cards.len(), 1, "{shown}: {:?}", plan.skipped);
    }
}

#[test]
fn a_picture_whose_styles_move_its_shapes_is_left_out_and_listed() {
    let good = rect("a1-ao-1", 20);
    let styled = |css: &str| file(&format!("<style>{css}</style>{good}"));
    let drawings = [
        styled("rect { fill: red; TRANSFORM : translate(40px, 0px) }"),
        styled("/*/*/ rect { x: 5px }"),
        styled("text { content: '/*' } rect { x: 5px }"),
        styled("text { font-family: 'Arial' } rect { x/* */: 5px }"),
        styled("<!-- don't --> rect { x: 5px }"),
        // Set by a shape, its group or the drawing itself.
        file(&good.replace("<rect ", "<rect style=\"fill:red;x:90px\" ")),
        file(&format!("<g style=\"translate: 9px\">{good}</g>")),
        file(&good).replace("<svg ", "<svg style=\"rotate:9deg\" "),
    ];
    for drawing in drawings {
        let plan = planned(&package(&[part("a1-ao", 1)], &[("a1-ao-O.svg", drawing.clone())]));
        assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]), "{drawing}");
    }
}

#[test]
fn a_style_that_only_paints_is_read() {
    let shape = rect("a1-ao-1", 20)
        .replace("<rect ", "<rect style=\"fill:#fff; stroke-width: 2; text-transform:none\" ");
    let painted = format!(
        "<style>/* width: 4px; @import */ text {{ font: 'Arial; x: 1' }} .mask {{ fill: red; opacity: .5 }}</style><g style=\"stroke:red\">{shape}</g>"
    );
    let plan = planned(&package(&[part("a1-ao", 1)], &[("a1-ao-O.svg", file(&painted))]));
    assert_eq!((plan.cards.len(), plan.skipped), (1, vec![]));
}

fn sources(plan: &ImportPlan) -> Vec<&str> {
    plan.cards.iter().map(|c| c.card.source.as_ref().unwrap().id.as_str()).collect()
}

#[test]
fn words_told_with_the_answers_are_joined_each_once() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60), rect("a1-ao-3", 100)].concat();
    let parts = [
        part("a1-ao", 1),
        Part { remarks: "Another word", ..part("a1-ao", 2) },
        Part { remarks: "", ..part("a1-ao", 3) },
    ];
    let plan = planned(&package(&parts, &[("a1-ao-O.svg", file(&shapes))]));
    assert_eq!(sources(&plan), ["anki:ioe:a1-ao"]);
    assert_eq!(plan.cards[0].card.new.extra, "From a **leaf**\n\nAnother word");
}

#[test]
fn parts_with_their_own_answers_to_type_in_are_cards_of_their_own() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60)].concat();
    let parts = [part("a1-ao", 1), Part { remarks: "Another word", ..part("a1-ao", 2) }];
    let media = [(CELL, b"\x89PNG\r\n\x1a\nmade up".to_vec()), ("a1-ao-O.svg", file(&shapes).into_bytes())];
    let question = ["Header", "Image", "Question Mask", "type:Remarks"];
    let bytes = bytes_asking(&question, "Image Occlusion Enhanced", &parts, &media, 1);
    let plan = planned(&read_bytes(&bytes, &Limits::DEFAULT).unwrap());
    // Together, one part's answer would be shown beside another's.
    let extras: Vec<&str> = plan.cards.iter().map(|c| c.card.new.extra.as_str()).collect();
    assert_eq!(extras, ["From a **leaf**", "Another word"]);
}

#[test]
fn words_typed_beside_an_answers_mask_are_told_with_the_answer() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60)].concat();
    let files = [("a1-ao-O.svg", file(&shapes))];
    let typed = "<br><br><br>In a leaf:<br>1) the <b>wall</b><br>2) the sap";
    let parts = [
        Part { header: "Which wall?", remarks: "", by_answer: typed, ..part("a1-ao", 1) },
        Part { header: "Which sap?", by_answer: "<div>Sap</div>", ..part("a1-ao", 2) },
    ];
    let plan = planned(&package(&parts, &files));
    assert_eq!(plan.skipped, []);
    let extras: Vec<&str> = plan.cards.iter().map(|c| c.card.new.extra.as_str()).collect();
    assert_eq!(
        extras,
        ["In a leaf:\n1\\) the **wall**\n2\\) the sap", "From a **leaf**\n\n**Answer Mask**\n\nSap"]
    );
    // The masks themselves are never shown.
    assert!(plan.cards.iter().all(|c| c.images == [CELL]));
    // Most parts with nothing typed there are still one card with the rest.
    let parts = [part("a1-ao", 1), Part { by_answer: " Sap", ..part("a1-ao", 2) }];
    let plan = planned(&package(&parts, &files));
    assert_eq!((plan.cards.len(), plan.skipped), (1, vec![]));
    assert_eq!(plan.cards[0].card.new.extra, "From a **leaf**\n\n**Answer Mask**\n\nSap");
}

#[test]
fn words_typed_beside_a_questions_mask_are_asked_with_it() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60)].concat();
    let parts = [Part { by_question: " Look left", ..part("a1-ao", 1) }, part("a1-ao", 2)];
    let plan = planned(&package(&parts, &[("a1-ao-O.svg", file(&shapes))]));
    assert_eq!(plan.skipped, []);
    let questions: Vec<String> =
        plan.cards.iter().map(|c| Picture::read(&c.card.new.front).question).collect();
    assert_eq!(questions, ["Which part?\n\n**Question Mask**\n\nLook left", "Which part?"]);
}

#[test]
fn a_picture_of_the_owners_named_like_a_mask_is_kept() {
    let parts = [Part { remarks: "See <img src=\"diagram-A.svg\">", ..part("a1-ao", 1) }];
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20))), ("diagram-A.svg", file(&rect("x", 20)))];
    let plan = planned(&package(&parts, &files));
    assert_eq!(plan.skipped, []);
    assert_eq!(plan.cards[0].card.new.extra, "See ![](diagram-A.svg)");
}

#[test]
fn a_mask_is_told_however_its_image_is_written() {
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20))), ("a1-ao-1-A.svg", file(&rect("a1-ao-1", 20)))];
    for mask in [
        "<img src=\"a1-ao-1-A%2Esvg\">",
        "<img src=\"a1-ao-1-A.svg\" title=\"a > b\">",
        "<IMG SRC=\"a1-ao-1-A.svg\">",
        "<img title='>' src=a1-ao-1-A.svg>",
        "<img src=a1-ao-1-A.svg/>",
        "<img src =\n\"a1-ao-1-A.svg\">",
        "<img data-src=\"x.png\" src=\"a1-ao-1-A.svg\">",
        "<img alt=\"src=x\" src=\"a1-ao-1-A.svg\">",
        "<img src=\"&#97;1-ao-1-A.svg\">",
    ] {
        let plan = planned(&package(&[Part { remarks: mask, ..part("a1-ao", 1) }], &files));
        assert_eq!(plan.skipped, [], "{mask}");
        assert_eq!((plan.cards[0].card.new.extra.as_str(), &*plan.cards[0].images), ("", &[CELL.into()][..]));
    }
}

#[test]
fn the_picture_is_found_however_its_tag_is_written() {
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20)))];
    for image in ["<IMG SRC=\"cell.png\">", "<Img src='cell.png'>", "<img alt=\"<img\" src=\"cell.png\">"] {
        let plan = planned(&package(&[Part { image: image.into(), ..part("a1-ao", 1) }], &files));
        assert_eq!((&plan.skipped[..], plan.cards.len()), (&[][..], 1), "{image}");
        assert_eq!(plan.cards[0].images, [CELL], "{image}");
    }
}

#[test]
fn an_image_alone_in_the_remarks_is_kept_however_its_tag_is_written() {
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20))), ("extra.svg", file(&rect("x", 20)))];
    for remarks in ["<img src=\"extra.svg\">", "<IMG src=\"extra.svg\">", "<Img SRC='extra.svg'>"] {
        let plan = planned(&package(&[Part { remarks, ..part("a1-ao", 1) }], &files));
        assert_eq!(plan.cards[0].card.new.extra, "![](extra.svg)", "{remarks}");
    }
}

/// In an address a browser reads `&not` as written unless `;` ends it.
#[test]
fn an_image_whose_name_only_reads_as_a_masks_with_a_sign_in_it_is_kept() {
    let name = "R&notes-ao-1-A.svg";
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20))), (name, file(&rect("x", 20)))];
    let remarks = "<img src=\"R&notes-ao-1-A.svg\">";
    let plan = planned(&package(&[Part { remarks, ..part("a1-ao", 1) }], &files));
    assert_eq!(plan.cards[0].card.new.extra, format!("![]({name})"));
}

#[test]
fn a_part_with_another_question_is_a_card_of_its_own() {
    let shapes = [rect("a1-ao-1", 20), rect("a1-ao-2", 60), rect("a1-ao-3", 100)].concat();
    let parts = [part("a1-ao", 1), Part { header: "And this?", ..part("a1-ao", 2) }, part("a1-ao", 3)];
    let plan = planned(&package(&parts, &[("a1-ao-O.svg", file(&shapes))]));
    assert_eq!(sources(&plan), ["anki:ioe:a1-ao", "anki:ioe:a1-ao-2"]);
    let numbers = |i: usize| kata_render::picture_numbers(&plan.cards[i].card.new.front).len();
    assert_eq!((numbers(0), numbers(1)), (2, 1));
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
            "a drawing moved whole",
            one(),
            vec![("a1-ao-O.svg", file(&good).replace("<svg ", "<svg transform=\"translate(9 0)\" "))],
        ),
        (
            "a drawing shown at other proportions",
            one(),
            vec![("a1-ao-O.svg", file(&good).replace("<svg ", "<svg viewBox=\"0 0 100 100\" "))],
        ),
        (
            "a mode Kata doesn't know",
            vec![part("a1-xx", 1)],
            vec![("a1-xx-O.svg", file(&rect("a1-xx-1", 20)))],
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
fn two_notes_alike_are_a_card_each() {
    let parts = [part("a1-ao", 1), part("a1-ao", 1)];
    let plan = planned(&package(&parts, &[("a1-ao-O.svg", file(&rect("a1-ao-1", 20)))]));
    assert_eq!(plan.skipped, []);
    assert_eq!(sources(&plan), ["anki:ioe:a1-ao", "anki:ioe:a1-ao-1"]);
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

#[test]
fn a_picture_in_the_remarks_never_takes_the_place_of_the_one_asked() {
    let parts = [
        Part { remarks: "Beside <img src=\"stem.png\">", ..part("a1-ao", 1) },
        Part { remarks: "<img src=\"stem.png\">", ..part("b2-ao", 1) },
        // Most notes of this type have a picture there, and one lacks its own.
        Part { remarks: "<img src=\"stem.png\">", image: String::new(), ..part("c3-ao", 1) },
    ];
    let files =
        ["a1", "b2", "c3"].map(|id| (format!("{id}-ao-O.svg"), file(&rect(&format!("{id}-ao-1"), 20))));
    let files: Vec<(&str, String)> = files.iter().map(|(name, svg)| (name.as_str(), svg.clone())).collect();
    let plan = planned(&package(&parts, &files));
    assert_eq!(plan.skipped, [(SkipWhy::ImageOcclusion, 1)]);
    let shown: Vec<&str> =
        plan.cards.iter().map(|c| Picture::read(&c.card.new.front).image.unwrap().src).collect();
    assert_eq!(shown, [CELL, CELL]);
}

#[test]
fn a_picture_only_told_with_the_answer_is_never_the_one_asked() {
    let image = "<img src=\"cell.png\"> Fig. 1".to_owned();
    let parts = [Part { image, remarks: "<img src=\"stem.png\">", ..part("a1-ao", 1) }];
    let files = [("a1-ao-O.svg", file(&rect("a1-ao-1", 20))), ("stem.png", "made up".into())];
    let plan = planned(&package(&parts, &files));
    assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]));
}

#[test]
fn a_type_that_asks_with_only_its_mask_never_shows_the_picture() {
    let media = [
        (CELL, b"\x89PNG\r\n\x1a\nmade up".to_vec()),
        ("a1-ao-O.svg", file(&rect("a1-ao-1", 20)).into_bytes()),
    ];
    let cards = |question: &[&str]| {
        let bytes = bytes_asking(question, "Image Occlusion Enhanced", &[part("a1-ao", 1)], &media, 1);
        let plan = planned(&read_bytes(&bytes, &Limits::DEFAULT).unwrap());
        (plan.cards.len(), plan.skipped)
    };
    assert_eq!(cards(&["Image", "Question Mask"]), (1, vec![]));
    assert_eq!(cards(&["Image", "type:Image", "Question Mask"]), (1, vec![]));
    for question in [
        &["Question Mask"][..],
        &["Header", "Question Mask"],
        &["type:Remarks"],
        &["Header", "type:Image", "Question Mask"],
    ] {
        assert_eq!(cards(question), (0, vec![(SkipWhy::ImageOcclusion, 1)]), "{question:?}");
    }
}

#[test]
fn a_mask_in_the_wrong_field_of_one_note_costs_no_other_its_words() {
    // One note's remarks hold a mask: the others' remarks are still theirs.
    let parts = [
        part("a1-ao", 1),
        part("b2-ao", 1),
        Part { remarks: "<img src=\"c3-ao-1-A.svg\">", ..part("c3-ao", 1) },
    ];
    let files =
        ["a1", "b2", "c3"].map(|id| (format!("{id}-ao-O.svg"), file(&rect(&format!("{id}-ao-1"), 20))));
    let files: Vec<(&str, String)> = files.iter().map(|(name, svg)| (name.as_str(), svg.clone())).collect();
    let plan = planned(&package(&parts, &files));
    let extras: Vec<&str> = plan.cards.iter().map(|c| c.card.new.extra.as_str()).collect();
    assert_eq!(extras, ["From a **leaf**", "From a **leaf**", ""]);
    assert_eq!(plan.skipped, []);
}

#[test]
fn a_new_card_without_its_picture_is_left_out_and_listed() {
    let svg = file(&rect("a1-ao-1", 20)).into_bytes();
    let read = |media: &[(&str, Vec<u8>)], image: &str| {
        let parts = [Part { image: image.into(), ..part("a1-ao", 1) }];
        let bytes = bytes_of("Image Occlusion Enhanced", &parts, media, 1);
        planned(&read_bytes(&bytes, &Limits::DEFAULT).unwrap())
    };
    let mask = ("a1-ao-O.svg", svg);
    let here = format!("<img src=\"{CELL}\">");
    for (media, image) in [
        (vec![mask.clone()], here.as_str()),
        (vec![mask.clone(), ("cell.mp4", b"film".to_vec())], "<img src=\"cell.mp4\">"),
        (vec![mask], "<img src=\"https://example.com/cell.png\">"),
    ] {
        let plan = read(&media, image);
        assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]), "{image}");
        assert_eq!(plan.media.images, 0);
    }
}

#[test]
fn names_and_groups_past_any_real_file_are_refused() {
    let long = format!("{}-ao-1", "a".repeat(300));
    let deep = format!("{}{}{}", "<g>".repeat(5_000), rect("a1-ao-1", 20), "</g>".repeat(5_000));
    let named = file(&format!("{}{}", rect("a1-ao-1", 20), rect(&long, 60)));
    for svg in [named, file(&deep)] {
        let plan = planned(&package(&[part("a1-ao", 1)], &[("a1-ao-O.svg", svg)]));
        assert_eq!((plan.cards.len(), plan.skipped), (0, vec![(SkipWhy::ImageOcclusion, 1)]));
    }
}
