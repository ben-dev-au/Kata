// SPDX-License-Identifier: AGPL-3.0-or-later
//! Picture cards: the question, the picture and its boxes, read from the
//! front's text. The cases are shared with the page
//! (`app/src/core/picture-cases.json`), so both read a card alike.

#[path = "common/timing.rs"]
#[expect(dead_code, reason = "shared with tests that measure growth")]
mod timing;

use kata_render::{Form, Picture};
use serde_json::{Value, json};

fn read(front: &str) -> Value {
    let picture = Picture::read(front);
    let boxes: Vec<Value> = picture
        .boxes
        .iter()
        .map(|b| {
            let [l, t, w, h] = b.at;
            let mut out = json!({
                "numbers": b.numbers.iter().map(|n| n.get()).collect::<Vec<_>>(),
                "form": b.form.name(), "at": [l, t, w, h], "turn": b.turn, "covers": b.covers, "name": b.name,
            });
            if let Form::Polygon(points) = &b.form {
                out["points"] = json!(points);
            }
            out
        })
        .collect();
    json!({
        "question": picture.question,
        "image": picture.image.map(|i| json!({ "alt": i.alt, "src": i.src })),
        "boxes": boxes,
        "broken": picture.broken.len(),
    })
}

/// Every number in `value` as a float, as JSON tells 4 from 4.0.
fn floats(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(a) => a.into_iter().map(floats).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, floats(v))).collect(),
        other => other,
    }
}

#[test]
fn the_shared_cases_read_as_they_say() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../app/src/core/picture-cases.json")).unwrap();
    assert!(cases.len() > 8);
    for mut case in cases {
        let case = case.as_object_mut().unwrap();
        let why = case.remove("why").unwrap();
        let front = case.remove("front").unwrap();
        assert_eq!(floats(read(front.as_str().unwrap())), floats(Value::Object(case.clone())), "{why}");
    }
}

#[test]
fn numbers_are_those_of_readable_boxes() {
    let numbers = |front: &str| {
        kata_render::picture_numbers(front).into_iter().map(std::num::NonZero::get).collect::<Vec<_>>()
    };
    let at = "left=0:top=0:width=.1:height=.1";
    assert_eq!(
        numbers(&format!("{{{{c2,5::image-occlusion:rect:{at}}}}} {{{{c1::image-occlusion:rect:{at}}}}}")),
        [1, 2, 5]
    );
    assert_eq!(numbers("{{c1::image-occlusion:rect:left=0}} {{c2::word}}"), Vec::<u16>::new());
}

#[test]
fn huge_and_hostile_fronts_are_read_in_one_pass() {
    let start = timing::Stopwatch::now();
    for piece in [
        "{{c1::image-occlusion:",
        "{{c1::image-occlusion:rect:left=0",
        "{{c1,1,1",
        "\\",
        "![](",
        "![a](b)\n",
        "}}{{c1::",
        ":=",
    ] {
        let front = piece.repeat(256 * 1024 / piece.len());
        let _ = Picture::read(&front);
        let _ = kata_render::picture_numbers(&front);
    }
    assert!(start.elapsed() < std::time::Duration::from_millis(1_500), "{:?}", start.elapsed());
}

#[test]
fn a_front_without_its_boxes() {
    let without = |text: &str, cut| kata_render::without_boxes(text, cut).into_owned();
    let at = "left=0:top=0:width=.1:height=.1:name=Nucleus";
    assert_eq!(
        without(&format!("Where?\n![](a.png)\n{{{{c1::image-occlusion:rect:{at}}}}}\nMore"), false),
        "Where?\n![](a.png)\nMore"
    );
    assert_eq!(without(&format!("{{{{c1,2::image-occlusion:rect:{at}}}}}"), false), "");
    assert_eq!(without("{{c1::image-occlusion:star:name=Nucleus", false), "", "a broken one too");
    assert_eq!(without("The {{c1::heart}}", false), "The {{c1::heart}}");
    // The start of a front, read for a list, may stop inside a box.
    assert_eq!(without("Where?\n{{c1::image-occ", true), "Where?\n");
    assert_eq!(without("Where?\n{{c1", true), "Where?\n");
    assert_eq!(without("Where?\n{{c1", false), "Where?\n{{c1");
}

fn html(front: &str) -> String {
    kata_render::Renderer::new().card().render_picture(front).html
}

#[test]
fn a_picture_card_shows_its_question_then_its_picture_with_its_boxes() {
    let front = "What is **this**?\n\n![A \"cell\"](media/cell.png)\n\n\
        {{c1::image-occlusion:rect:left=.042:top=.27:width=.126:height=.056:angle=1250:name=\"N\" & <b>:oi=1}}\n\
        {{c1,2::image-occlusion:polygon:left=.1:top=.7:points=0,0 .2,0 .1,.1}}\n\
        {{c0::image-occlusion:text:left=.05:top=.1:text=a<b:fs=.04}}\n{{c3::image-occlusion:rect:left=.1}}";
    assert_eq!(
        html(front),
        "<p>What is <strong>this</strong>?</p>\n\
         <div class=\"kata-picture\"><img src=\"media/cell.png\" alt=\"A &quot;cell&quot;\">\
         <span class=\"kata-box\" data-box=\"1\" data-form=\"rect\" data-at=\"4.2 27 12.6 5.6\" data-turn=\"45\" data-covers=\"\" data-name=\"&quot;N&quot; &amp; &lt;b&gt;\"></span>\
         <span class=\"kata-box\" data-box=\"1 2\" data-form=\"polygon\" data-at=\"10 70 20 10\" data-points=\"0 0 100 0 50 100\"></span>\
         <span class=\"kata-box\" data-form=\"text\" data-at=\"5 10 0 4\" data-name=\"a&lt;b\"></span></div>\n"
    );
}

#[test]
fn a_picture_card_s_own_text_gets_no_more_than_any_card() {
    // Not its own picture: no address, as in any card, and nothing runs.
    let remote =
        html("![x](https://example.com/a.png)\n{{c1::image-occlusion:rect:left=0:top=0:width=.1:height=.1}}");
    assert!(!remote.contains("example.com"), "{remote}");
    assert!(remote.contains("data-box=\"1\""), "{remote}");
    let forged = html(
        "<div class=\"kata-picture\"><span class=\"kata-box\" data-box=\"9\">x</span></div>\n\n![](media/a.png)",
    );
    assert!(!forged.contains("data-box"), "{forged}");
    assert_eq!(forged.matches("kata-picture").count(), 1, "{forged}");
    // With no picture there is nothing to put boxes over.
    assert_eq!(
        html("Where?\n{{c1::image-occlusion:rect:left=0:top=0:width=.1:height=.1}}"),
        "<p>Where?</p>\n"
    );
}
