// SPDX-License-Identifier: AGPL-3.0-or-later
//! Made-up packages from the older Image Occlusion Enhanced add-on: one note
//! for each part of a picture, and the files its masks are drawn in.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kata_import::{Limits, Package};

use super::{Entry, LEGACY_SCHEMA, legacy_with, read_bytes, with_media_list};

/// The picture every part is of.
pub const CELL: &str = "cell.png";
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
pub struct Part {
    /// The picture's id and mode, `<id>-ao`.
    pub set: &'static str,
    pub number: u32,
    pub header: &'static str,
    pub remarks: &'static str,
    pub tags: &'static str,
    /// Its picture's field.
    pub image: String,
    /// What is typed after the mask over the question, and after the one
    /// over the answer.
    pub by_question: &'static str,
    pub by_answer: &'static str,
    /// When it was changed and when it was answered; in the notes' order
    /// where it doesn't say.
    pub modified_s: Option<i64>,
    pub answered_ms: Option<i64>,
}

pub fn part(set: &'static str, number: u32) -> Part {
    Part {
        set,
        number,
        header: "Which part?",
        remarks: "From a <b>leaf</b>",
        tags: "cells",
        image: format!("<img src=\"{CELL}\" />"),
        by_question: "",
        by_answer: "",
        modified_s: None,
        answered_ms: None,
    }
}

impl Part {
    fn fields(&self) -> [String; 11] {
        let Part { set, number, header, remarks, by_question, by_answer, .. } = self;
        let image = |name: String| format!("<img src=\"{name}\" />");
        [
            format!("{set}-{number}"),
            (*header).into(),
            self.image.clone(),
            image(format!("{set}-{number}-Q.svg")) + by_question,
            String::new(),
            (*remarks).into(),
            String::new(),
            String::new(),
            String::new(),
            image(format!("{set}-{number}-A.svg")) + by_answer,
            image(format!("{set}-O.svg")),
        ]
    }
}

/// Mask files, by name.
pub type Files = Vec<(&'static str, String)>;

/// A mask file as the add-on's editor writes one, holding `shapes`.
pub fn file(shapes: &str) -> String {
    format!(
        "<svg width=\"200\" height=\"100\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:svg=\"http://www.w3.org/2000/svg\">\n\
         <!-- made up -->\n<g>\n<title>Labels</title>\n</g>\n<g>\n<title>Masks</title>\n{shapes}\n</g>\n</svg>"
    )
}

pub fn rect(id: &str, x: u32) -> String {
    format!(
        "<rect id=\"{id}\" x=\"{x}\" y=\"10\" width=\"20\" height=\"10\" fill=\"#FFEBA2\" stroke=\"#2D2D2D\"/>"
    )
}

/// A package of `parts`, one card each, answered once, and the mask `files`.
pub fn package_named(type_name: &str, parts: &[Part], files: &[(&str, String)]) -> Package {
    package_of(type_name, parts, files, 1)
}

/// As [`package`], each note with `cards` cards, as an altered type makes.
pub fn with_cards(parts: &[Part], files: &[(&str, String)], cards: i64) -> Package {
    package_of("Image Occlusion Enhanced", parts, files, cards)
}

fn package_of(type_name: &str, parts: &[Part], files: &[(&str, String)], cards: i64) -> Package {
    let media: Vec<(&str, Vec<u8>)> = std::iter::once((CELL, b"\x89PNG\r\n\x1a\nmade up".to_vec()))
        .chain(files.iter().map(|(name, svg)| (*name, svg.clone().into_bytes())))
        .collect();
    read_bytes(&bytes_of(type_name, parts, &media, cards), &Limits::DEFAULT).unwrap()
}

/// The package file itself, holding `media` and nothing else.
pub fn bytes_of(type_name: &str, parts: &[Part], media: &[(&str, Vec<u8>)], cards: i64) -> Vec<u8> {
    let question = ["Header", "Image", "Question Mask", "Footer"];
    bytes_asking(&question, type_name, parts, media, cards)
}

/// As [`bytes_of`], its type showing only these fields with the question.
pub fn bytes_asking(
    question: &[&str],
    type_name: &str,
    parts: &[Part],
    media: &[(&str, Vec<u8>)],
    cards: i64,
) -> Vec<u8> {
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
        shown(question),
        shown(&["Header", "Image", "Answer Mask", "Footer", "Remarks", "Sources", "Extra 1", "Extra 2"]),
    );
    let bytes = legacy_with(|c| {
        c.execute_batch(LEGACY_SCHEMA).unwrap();
        c.execute("UPDATE col SET models = ?1", [&models]).unwrap();
        for (i, part) in (1_i64..).zip(parts) {
            c.execute(
                "INSERT INTO notes VALUES (?1, ?2, 9, ?3, ?4, ?5)",
                rusqlite::params![
                    i,
                    format!("g{i}"),
                    part.modified_s.unwrap_or(5 + i),
                    part.tags,
                    part.fields().join("\u{1f}")
                ],
            )
            .unwrap();
            for ord in 0..cards {
                let card = i * 10 + ord;
                c.execute("INSERT INTO cards VALUES (?1, ?2, 1, ?3, 2, 2)", [card, i, ord]).unwrap();
                let at = part.answered_ms.unwrap_or(1_700_000_100_000 + i) + ord * 1_000;
                // No two take just as long.
                let taken = 4_000 + at / 3_600_000 % 50_000;
                c.execute("INSERT INTO revlog VALUES (?1, ?2, 3, ?3, 1)", [at, card, taken]).unwrap();
            }
        }
    });
    let mut names = BTreeMap::new();
    let mut extra = Vec::new();
    for (i, (name, bytes)) in media.iter().enumerate() {
        names.insert(i.to_string(), (*name).to_string());
        extra.push(Entry::deflated(&i.to_string(), bytes.clone()));
    }
    let list = serde_json::to_vec(&names).unwrap();
    with_media_list(&bytes, list, extra)
}

pub fn package(parts: &[Part], files: &[(&str, String)]) -> Package {
    package_named("Image Occlusion Enhanced", parts, files)
}
