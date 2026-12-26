// SPDX-License-Identifier: AGPL-3.0-or-later
//! The import's budgets: a made-up package the size of a big medical deck
//! (35,000 notes of about 1 KB of fields, 70,000 cards, 600,000 answers),
//! read and planned within 3 s, planned again as a choice is made within
//! 1 s, then imported within 25 s (10 s for the
//! cards, up to 15 s more for a history that long). Exits 1 if a budget is
//! missed.
//!
//! Run with `cargo run --release -p kata-import --example plan_bench`.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use kata_core::clock::ManualClock;
use kata_core::store::Library;
use kata_import::apply::apply;
use kata_import::plan::{self, Again, Choices};
use kata_import::{Limits, PackageFiles, anki};

const NOTES: i64 = 35_000;
const ANSWERS: i64 = 600_000;
const PLAN_MS: f64 = 3_000.0;
const AGAIN_MS: f64 = 1_000.0;
const IMPORT_MS: f64 = 25_000.0;
/// 1 January 2026; answers fall in the two years after it.
const T0: i64 = 1_767_225_600_000;
const NOW: i64 = T0 + 730 * 86_400_000;

const MODELS: &str = r#"{
  "1": {"id": 1, "name": "Basic (and reversed card)", "type": 0, "css": ".card { font-family: arial; }",
        "flds": [{"name": "Front", "ord": 0}, {"name": "Back", "ord": 1}],
        "tmpls": [{"name": "Card 1", "ord": 0, "qfmt": "{{Front}}", "afmt": "{{FrontSide}}<hr id=answer>{{Back}}"},
                  {"name": "Card 2", "ord": 1, "qfmt": "{{Back}}", "afmt": "{{FrontSide}}<hr id=answer>{{Front}}"}]},
  "2": {"id": 2, "name": "Cloze", "type": 1, "css": ".card { font-family: arial; }",
        "flds": [{"name": "Text", "ord": 0}, {"name": "Back Extra", "ord": 1}],
        "tmpls": [{"name": "Cloze", "ord": 0, "qfmt": "{{cloze:Text}}", "afmt": "{{cloze:Text}}<br>{{Back Extra}}"}]}
}"#;

/// A note's fields, about 1 KB of the HTML Anki writes.
fn fields(n: i64, cloze: bool) -> String {
    let topic =
        ["the heart", "the kidney", "the liver", "the lungs", "the brain"][usize::try_from(n % 5).unwrap()];
    let detail = format!(
        "<div>Note {n} on <b>{topic}</b>: blood flows through <i>four chambers</i>, and the \
         <span style=\"color: rgb(255, 0, 0);\">valves</span> keep it moving one way.</div>\
         <ul><li>first point about {topic}</li><li>second point, with <code>dose = 5 mg</code></li></ul>\
         <div>Pressure is \\(P = F / A\\), and the rate rises with demand.<br>See the diagram.</div>"
    );
    let padding = "<div>More about this, written out at length as notes often are, so each note is \
                   about the size of a medical deck's.</div>"
        .repeat(4);
    if cloze {
        format!("In {{{{c1::{topic}}}}}, note {n} says {{{{c2::{n} beats}}}}. {detail}\u{1f}{padding}")
    } else {
        format!("What does note {n} say about {topic}? {detail}\u{1f}{padding}")
    }
}

/// Writes the package's collection into `dir`, and returns the package.
fn package(dir: &Path) -> std::path::PathBuf {
    let db = dir.join("collection.anki2");
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;
         CREATE TABLE col (id integer primary key, crt integer, mod integer, ver integer, models text, decks text);
         CREATE TABLE notes (id integer primary key, guid text, mid integer, mod integer, tags text, flds text);
         CREATE TABLE cards (id integer primary key, nid integer, did integer, ord integer, type integer, queue integer);
         CREATE TABLE revlog (id integer primary key, cid integer, ease integer, time integer, type integer);",
    )
    .unwrap();
    let decks: serde_json::Value = (1..=50)
        .map(|d| {
            (
                d.to_string(),
                serde_json::json!({ "id": d, "name": format!("Medicine::Block {}::Topic {d}", d % 7) }),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into();
    c.execute("INSERT INTO col VALUES (1, 0, 0, 11, ?1, ?2)", rusqlite::params![MODELS, decks.to_string()])
        .unwrap();
    c.execute_batch("BEGIN").unwrap();
    {
        let mut note = c.prepare("INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, ?6)").unwrap();
        let mut card = c.prepare("INSERT INTO cards VALUES (?1, ?2, ?3, ?4, 2, 2)").unwrap();
        for n in 0..NOTES {
            let cloze = n % 2 == 1;
            let id = T0 + n;
            note.execute(rusqlite::params![
                id,
                format!("guid{n}"),
                1 + i64::from(cloze),
                5,
                " anatomy ",
                fields(n, cloze)
            ])
            .unwrap();
            for ord in 0..2 {
                card.execute(rusqlite::params![n * 2 + ord, id, 1 + n % 50, ord]).unwrap();
            }
        }
        let mut answer = c.prepare("INSERT INTO revlog VALUES (?1, ?2, ?3, 8000, 1)").unwrap();
        for a in 0..ANSWERS {
            let at = T0 + a * (730 * 86_400_000 / ANSWERS);
            answer.execute(rusqlite::params![at, a % (NOTES * 2), 1 + a % 4]).unwrap();
        }
    }
    c.execute_batch("COMMIT").unwrap();
    drop(c);
    let path = dir.join("big.apkg");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let deflated =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("collection.anki2", deflated).unwrap();
    zip.write_all(&std::fs::read(&db).unwrap()).unwrap();
    zip.start_file("media", deflated).unwrap();
    zip.write_all(b"{}").unwrap();
    zip.finish().unwrap();
    path
}

fn main() -> ExitCode {
    let dir = tempfile::tempdir().unwrap();
    println!("building a package of {NOTES} notes and {ANSWERS} answers...");
    let path = package(dir.path());
    let scratch = dir.path().join("scratch");
    std::fs::create_dir(&scratch).unwrap();

    let start = Instant::now();
    let read = anki::read(&path, &Limits::DEFAULT, &scratch).unwrap();
    let reading = start.elapsed();
    let planned = plan::build(&read, &HashMap::new(), Again::Update, NOW);
    let took = start.elapsed();

    assert_eq!(planned.cards.len(), 35_000);
    let plan_ok = report(
        "planning 35,000 notes",
        took.as_secs_f64(),
        PLAN_MS,
        &format!("reading {:.0} ms", reading.as_secs_f64() * 1_000.0),
    );

    // Each choice made on the table plans the file again.
    let index = plan::Index::new(&read);
    let start = Instant::now();
    let again = plan::build_with(&read, &index, &HashMap::new(), &Choices::default(), NOW);
    let rows = again.table.rows(&Choices::default(), &again.collections);
    let took = start.elapsed();
    let again_ok =
        report("planning them again", took.as_secs_f64(), AGAIN_MS, &format!("{} rows", rows.len()));

    let library =
        Mutex::new(Library::open(&dir.path().join("library.kata"), Box::new(ManualClock::new(NOW))).unwrap());
    let mut files = PackageFiles::open(&path, &Limits::DEFAULT).unwrap();
    let start = Instant::now();
    let summary = apply(&planned, Some(&mut files), &library, &|_| {}, &AtomicBool::new(false)).unwrap();
    let took = start.elapsed();
    assert_eq!(summary.added, 35_000);
    let import_ok = report(
        "importing 35,000 notes",
        took.as_secs_f64(),
        IMPORT_MS,
        &format!("{} answers", summary.answers),
    );
    if plan_ok && again_ok && import_ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Prints one timing against its budget; whether it was met.
fn report(what: &str, seconds: f64, budget_ms: f64, detail: &str) -> bool {
    let ms = seconds * 1_000.0;
    let ok = ms <= budget_ms;
    println!("{what}: {ms:.0} ms ({detail}) of {budget_ms:.0} ms {}", if ok { "ok" } else { "MISSED" });
    ok
}
