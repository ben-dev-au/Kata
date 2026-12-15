// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading Mochi files, pasted or saved text, Excel sheets and Markdown
//! notes: the made-up fixtures, and text as other apps write it.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use common::{Entry, entries, fixture, write, zip};
use kata_import::notes::NoteKind::{Basic, Cloze, Reversed};
use kata_import::text::{self, Role, Separator};
use kata_import::{ImportError, Limits, Package, PackageFiles, SourceKind, mochi, notes, xlsx};

fn deck_paths(package: &Package) -> Vec<Vec<String>> {
    let mut paths: Vec<Vec<String>> = package.decks.values().cloned().collect();
    paths.sort();
    paths
}

fn grades(package: &Package) -> BTreeMap<u8, usize> {
    let mut counts = BTreeMap::new();
    for review in &package.reviews {
        *counts.entry(review.grade).or_insert(0) += 1;
    }
    counts
}

fn path(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| (*p).to_string()).collect()
}

#[test]
fn the_mochi_fixture_reads() {
    let package = mochi::read(&fixture("sample.mochi"), &Limits::DEFAULT).unwrap();
    assert_eq!(package.source, SourceKind::Mochi);
    assert_eq!(package.name, "sample");
    assert_eq!(package.notes.len(), 53);
    assert_eq!(package.cards.len(), 54);
    assert_eq!(package.reviews.len(), 114);
    assert_eq!(grades(&package), BTreeMap::from([(1, 17), (3, 97)]));
    let media: Vec<&str> = package.media.keys().map(String::as_str).collect();
    assert_eq!(media, ["cell.png", "hola.mp3", "mito.png"]);
    assert_eq!(
        deck_paths(&package),
        [
            path(&["Biology"]),
            path(&["Languages"]),
            path(&["Languages", "Spanish"]),
            path(&["Programming"]),
            path(&["Programming", "Go"]),
        ]
    );
    // A template's fields come in its order, each card's value in its place.
    let vocab = package.types.values().find(|t| t.name == "Vocabulary").unwrap();
    assert_eq!(vocab.fields, ["Word", "Meaning", "Example"]);
    let dog = package.notes.iter().find(|n| n.fields.first().is_some_and(|f| f == "el perro")).unwrap();
    assert_eq!(dog.fields, ["el perro", "the dog", "Veo el perro desde aquí."]);
    assert_eq!(dog.tags, ["vocab"]);
    // A durations is in seconds; answers keep their own times.
    let first = package
        .reviews
        .iter()
        .find(|r| package.cards.iter().any(|c| c.id == r.card && c.note == dog.id))
        .unwrap();
    assert_eq!(first.at_ms, 1_792_918_800_000);
    assert_eq!(first.duration_ms, 9_000);
    // An archived card comes in suspended.
    assert_eq!(package.cards.iter().filter(|c| c.suspended).count(), 1);
}

#[test]
fn a_mochi_attachment_is_read_by_its_entry() {
    let package = mochi::read(&fixture("sample.mochi"), &Limits::DEFAULT).unwrap();
    let mut files = PackageFiles::open_attachments(&fixture("sample.mochi"), &Limits::DEFAULT).unwrap();
    let cell = &package.media["cell.png"];
    assert_eq!(files.media(&cell.entry, 1 << 20).unwrap().map(|b| b.len()), Some(3_159));
    // The data file is not an attachment, and an Anki package's opener
    // still reads numbered entries only.
    assert_eq!(files.media("data.json", 1 << 20).unwrap(), None);
    let mut anki = PackageFiles::open(&fixture("sample.mochi"), &Limits::DEFAULT).unwrap();
    assert_eq!(anki.media("cell.png", 1 << 20).unwrap(), None);
}

/// Transit JSON as Mochi writes it, rewritten as EDN, with no cache codes.
mod transit_to_edn {
    use serde_json::Value;

    pub struct Cache(Vec<String>);

    const DIGITS: u32 = 44;

    impl Cache {
        pub fn new() -> Cache {
            Cache(Vec::new())
        }

        fn read(&mut self, s: &str, key: bool) -> String {
            if let Some(code) = s.strip_prefix('^').filter(|c| *c != " ") {
                let n = code.chars().fold(0, |n, c| n * DIGITS + (c as u32 - 48));
                return self.0[n as usize].clone();
            }
            if s.len() > 3 && (key || s.starts_with("~:") || s.starts_with("~#") || s.starts_with("~$")) {
                if self.0.len() == (DIGITS * DIGITS) as usize {
                    self.0.clear();
                }
                self.0.push(s.to_string());
            }
            s.to_string()
        }

        fn scalar(s: &str) -> String {
            if let Some(k) = s.strip_prefix("~:") {
                format!(":{k}")
            } else if let Some(ms) = s.strip_prefix("~m") {
                format!("#inst {}", serde_json::to_string(&iso(ms.parse().unwrap())).unwrap())
            } else {
                serde_json::to_string(
                    s.strip_prefix('~').filter(|r| r.starts_with('~') || r.starts_with('^')).unwrap_or(s),
                )
                .unwrap()
            }
        }

        pub fn edn(&mut self, v: &Value, key: bool) -> String {
            match v {
                Value::Null => "nil".into(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                Value::String(s) => {
                    let s = self.read(s, key);
                    Cache::scalar(&s)
                }
                Value::Array(items) => {
                    if items.first().and_then(Value::as_str) == Some("^ ") {
                        let mut out = Vec::new();
                        for pair in items[1..].chunks(2) {
                            out.push(format!("{} {}", self.edn(&pair[0], true), self.edn(&pair[1], false)));
                        }
                        return format!("{{{}}}", out.join(", "));
                    }
                    let mut parts = Vec::new();
                    for (i, x) in items.iter().enumerate() {
                        // A two-item array may be a tag and its value; each string is read once.
                        if let (0, 2, Some(first)) = (i, items.len(), x.as_str()) {
                            let first = self.read(first, false);
                            if first == "~#set" {
                                let inner = items[1]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .map(|y| self.edn(y, false))
                                    .collect::<Vec<_>>();
                                return format!("#{{{}}}", inner.join(" "));
                            }
                            parts.push(Cache::scalar(&first));
                            continue;
                        }
                        parts.push(self.edn(x, false));
                    }
                    format!("[{}]", parts.join(" "))
                }
                Value::Object(_) => unreachable!("Transit writes maps as arrays"),
            }
        }
    }

    /// `ms` as an RFC 3339 time in UTC.
    fn iso(ms: i64) -> String {
        let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
        // Days since 1970 to a civil date (Howard Hinnant's algorithm).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        let (h, m, s, milli) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1_000 % 60, rest % 1_000);
        format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{milli:03}-00:00")
    }
}

#[test]
fn an_edn_mochi_file_reads_the_same() {
    let json: serde_json::Value = serde_json::from_slice(
        &common::entries(&fixture("sample.mochi")).into_iter().find(|(n, _)| n == "data.json").unwrap().1,
    )
    .unwrap();
    let edn = transit_to_edn::Cache::new().edn(&json, false);
    let mut entries = vec![Entry::deflated("data.edn", edn.into_bytes())];
    for (name, bytes) in common::entries(&fixture("sample.mochi")) {
        if name != "data.json" {
            entries.push(Entry::stored(&name, bytes));
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let edn_file = write(dir.path(), "sample.mochi", &zip(&entries));
    let from_edn = mochi::read(&edn_file, &Limits::DEFAULT).unwrap();
    let from_json = mochi::read(&fixture("sample.mochi"), &Limits::DEFAULT).unwrap();
    assert_eq!(from_edn.notes, from_json.notes);
    assert_eq!(from_edn.cards, from_json.cards);
    assert_eq!(from_edn.reviews, from_json.reviews);
    assert_eq!(from_edn.decks, from_json.decks);
    assert_eq!(from_edn.types, from_json.types);
    assert_eq!(from_edn.media.keys().collect::<Vec<_>>(), from_json.media.keys().collect::<Vec<_>>());
}

#[test]
fn a_mochi_file_with_too_many_notes_is_refused() {
    let limits = Limits { notes: 10, ..Limits::DEFAULT };
    assert!(matches!(mochi::read(&fixture("sample.mochi"), &limits), Err(ImportError::TooLarge { .. })));
}

#[test]
fn a_zip_without_mochi_data_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let other = write(dir.path(), "other.mochi", &zip(&[Entry::stored("notes.txt", b"hello".to_vec())]));
    let error = mochi::read(&other, &Limits::DEFAULT).unwrap_err();
    assert_eq!(error.to_string(), "This file isn't a Mochi export.");
    let not_zip = write(dir.path(), "png.mochi", b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        mochi::read(&not_zip, &Limits::DEFAULT).unwrap_err().to_string(),
        "This file isn't a Mochi export."
    );
}

#[test]
fn edn_outside_what_mochi_writes_is_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    for bad in ["{:decks [#uuid \"x\"]}", "{:decks [", &"[".repeat(10_000)] {
        let file =
            write(dir.path(), "bad.mochi", &zip(&[Entry::stored("data.edn", bad.as_bytes().to_vec())]));
        assert!(
            matches!(
                mochi::read(&file, &Limits::DEFAULT),
                Err(ImportError::Unsupported(_) | ImportError::Damaged(_))
            ),
            "{bad:.20}"
        );
    }
}

#[test]
fn the_quizlet_export_reads() {
    let source = text::read(&std::fs::read(fixture("quizlet-export.txt")).unwrap(), "quizlet-export.txt");
    assert_eq!(source.source, "Quizlet");
    assert_eq!(source.separator, Some(Separator::Tab));
    assert!(!source.header);
    assert_eq!(source.rows.len(), 12);
    assert_eq!(
        source.rows[0],
        ["photosynthesis", "how plants turn light, water and CO2 into sugar and oxygen"]
    );
    assert_eq!(text::guess_roles(&source.rows, source.header), [Role::Front, Role::Back]);
}

#[test]
fn the_spreadsheet_reads() {
    let source = text::read(&std::fs::read(fixture("cs-terms.csv")).unwrap(), "cs-terms.csv");
    assert_eq!(source.source, "Spreadsheet");
    assert_eq!(source.separator, Some(Separator::Comma));
    assert!(source.header);
    // The header and 6 rows.
    assert_eq!(source.rows.len(), 7);
    assert_eq!(source.rows[4][0], "What does \"idempotent\" mean?");
    assert_eq!(text::guess_roles(&source.rows, source.header), [Role::Front, Role::Back, Role::Tags]);
}

#[test]
fn quoted_new_lines_stay_in_their_cell() {
    let source = text::read(&std::fs::read(fixture("cs-terms.csv")).unwrap(), "cs-terms.csv");
    assert_eq!(
        source.rows[6][1],
        "Two keys mapping to the same bucket.\nHandled by chaining or open addressing."
    );
    assert_eq!(source.rows[6][2], "data-structures");
}

#[test]
fn windows_line_endings_and_a_bom_read_cleanly() {
    let source = text::read(b"\xef\xbb\xbfTerm\tDefinition\r\nchat\tcat\r\nchien\tdog\r\n", "words.txt");
    assert!(source.header);
    assert_eq!(source.rows, [["Term", "Definition"], ["chat", "cat"], ["chien", "dog"]]);
}

#[test]
fn latin_1_text_reads() {
    let source = text::read(b"caf\xe9\tcoffee\nna\xefve\tnaive\n\x93quoted\x94\tsmart quotes\n", "words.txt");
    assert_eq!(source.rows[0][0], "café");
    assert_eq!(source.rows[1][0], "naïve");
    // Windows-1252's own characters in the 0x80 to 0x9f range.
    assert_eq!(source.rows[2][0], "\u{201c}quoted\u{201d}");
}

#[test]
fn other_separators_are_found() {
    let dashes = text::read(b"hola - hello\nadios - goodbye\ngracias - thanks\n", "words.txt");
    assert_eq!(dashes.separator, Some(Separator::Dash));
    assert_eq!(dashes.rows[2], ["gracias", "thanks"]);
    let semis = text::read(b"Front;Back\nuno;one\ndos;two\n", "words.txt");
    assert_eq!(semis.separator, Some(Separator::Semicolon));
    assert_eq!(semis.rows.len(), 3);
    // Quizlet's custom export: rows joined by `;` on one line.
    let one_line = text::read(b"uno,one;dos,two;tres,three", "words.txt");
    assert_eq!(one_line.rows, [["uno", "one"], ["dos", "two"], ["tres", "three"]]);
}

#[test]
fn the_excel_sheet_reads() {
    let source = xlsx::read(&fixture("french.xlsx"), &Limits::DEFAULT).unwrap();
    assert_eq!(source.source, "Excel");
    assert_eq!(source.name, "french");
    assert!(source.header);
    assert_eq!(source.rows.len(), 9);
    assert_eq!(source.rows[0], ["Term", "Definition"]);
    assert_eq!(source.rows[4], ["s'il vous plaît", "please"]);
    assert_eq!(text::guess_roles(&source.rows, source.header), [Role::Front, Role::Back]);
}

/// An `.xlsx` holding `sheet` as its first worksheet, with shared `strings`.
fn workbook(sheet: &str, strings: &str) -> Vec<u8> {
    zip(&[
        Entry::deflated("xl/worksheets/sheet1.xml", sheet.as_bytes().to_vec()),
        Entry::deflated("xl/sharedStrings.xml", strings.as_bytes().to_vec()),
    ])
}

#[test]
fn a_merged_cell_fills_its_first_cell_only() {
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
        <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>
        <row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2" t="s"><v>3</v></c></row>
        <row r="3"><c r="A3"/><c r="B3" t="s"><v>4</v></c></row>
        <row r="4"><c r="A4" t="str"><v>sum</v></c><c r="C4"><v>42</v></c></row>
        </sheetData><mergeCells count="1"><mergeCell ref="A2:A3"/></mergeCells></worksheet>"#;
    let strings = r"<sst><si><t>Front</t></si><si><t>Back</t></si><si><t>merged</t></si><si><r><t>first </t></r><r><t>run</t></r></si><si><t>second</t><rPh><t>reading</t></rPh></si></sst>";
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "merged.xlsx", &workbook(sheet, strings));
    let source = xlsx::read(&file, &Limits::DEFAULT).unwrap();
    assert_eq!(
        source.rows,
        [
            path(&["Front", "Back"]),
            path(&["merged", "first run"]),
            path(&["", "second"]),
            path(&["sum", "", "42"])
        ]
    );
}

#[test]
fn a_sheet_that_unpacks_too_far_is_refused() {
    let sheet = format!("<worksheet><sheetData>{}</sheetData></worksheet>", "<row/>".repeat(200_000));
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "big.xlsx", &workbook(&sheet, "<sst/>"));
    let limits = Limits { text_bytes: 100_000, ..Limits::DEFAULT };
    assert!(matches!(xlsx::read(&file, &limits), Err(ImportError::TooLarge { .. })));
}

#[test]
fn the_notes_read() {
    let source =
        notes::read(&std::fs::read_to_string(fixture("obsidian-notes.md")).unwrap(), "obsidian-notes.md");
    let kinds: Vec<_> = source.cards.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [Basic, Basic, Reversed, Basic, Cloze]);
    assert_eq!(source.skipped, 2);
    assert_eq!(
        (source.cards[1].front.as_str(), source.cards[1].back.as_str()),
        ("What port does HTTPS use?", "443")
    );
    assert_eq!(source.cards[3].back, "1. Client sends SYN\n2. Server replies SYN-ACK\n3. Client sends ACK");
    assert_eq!(source.cards[4].front, "The default subnet mask for a /24 network is {{c1::255.255.255.0}}.");
    assert_eq!(source.name, "obsidian-notes");
}

fn mochi_with(entry: &str, data: &str) -> Result<Package, ImportError> {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "made-up.mochi", &zip(&[Entry::stored(entry, data.as_bytes().to_vec())]));
    mochi::read(&file, &Limits::DEFAULT)
}

#[test]
fn a_mochi_file_whose_data_is_not_a_map_is_refused() {
    for (entry, data) in [("data.json", "null"), ("data.json", "5"), ("data.edn", "nil"), ("data.edn", "[]")]
    {
        let error = mochi_with(entry, data).unwrap_err();
        assert_eq!(error.to_string(), "This file isn't a Mochi export.", "{entry}: {data}");
    }
    // An export with nothing in it is still one.
    assert_eq!(mochi_with("data.edn", "{:decks [] :cards []}").unwrap().notes.len(), 0);
}

#[test]
fn a_short_non_ascii_key_is_not_cached() {
    // Transit's writer caches a key longer than 3 UTF-16 units: `~:cards`
    // is code 0, `~:content` 1 and `~:id` 2, but the two-character key isn't
    // cached at all, though it is 6 bytes.
    let json = r#"["^ ","~:cards",[["^ ","中文","x","~:content","A\n---\nB","~:id","c1"],["^ ","^1","C\n---\nD","^2","c2"]]]"#;
    let package = mochi_with("data.json", json).unwrap();
    let second = &package.notes[1];
    assert_eq!((second.guid.as_str(), second.fields[0].as_str()), ("mochi:c2", "C"));
}

#[test]
fn a_long_cache_code_is_damaged_not_a_panic() {
    for code in ["^LLLLLLLLLLLL", "^000"] {
        let json = format!(r#"["^ ","~:cards",[["^ ","{code}","x"]]]"#);
        assert!(matches!(mochi_with("data.json", &json), Err(ImportError::Damaged(_))), "{code}");
    }
}

#[test]
fn a_leading_empty_cell_keeps_its_column() {
    let source = text::read(b"\tcat\tpet\nchien\tdog\tpet\n", "words.tsv");
    assert_eq!(source.rows, [["", "cat", "pet"], ["chien", "dog", "pet"]]);
    // A spreadsheet's index column, whose header cell is empty.
    let source = text::read(b"\tfront\tback\n0\tchien\tdog\n1\tchat\tcat\n", "words.tsv");
    assert!(source.header);
    assert_eq!(text::guess_roles(&source.rows, source.header), [Role::Extra, Role::Front, Role::Back]);
}

#[test]
fn a_csv_cell_holding_hashes_keeps_its_rows() {
    let source = text::read(b"x,\"literal #### marker\"\ny,z\n", "words.csv");
    assert_eq!(source.rows, [["x", "literal #### marker"], ["y", "z"]]);
    let source = text::read(b"a,b\nc,#### heading text\ne,f\n", "words.csv");
    assert_eq!(source.rows, [["a", "b"], ["c", "#### heading text"], ["e", "f"]]);
    let source = text::read(b"x,one; two; three", "words.csv");
    assert_eq!(source.rows, [["x", "one; two; three"]]);
    let source = text::read(b"x\t\"literal #### marker\"\ny\tz\n", "words.txt");
    assert_eq!(source.rows, [["x", "literal #### marker"], ["y", "z"]]);
    // Quizlet's custom export still splits its rows at the marker.
    let source = text::read(b"uno\tone####dos\ttwo####tres\tthree", "words.txt");
    assert_eq!(source.rows, [["uno", "one"], ["dos", "two"], ["tres", "three"]]);
}

#[test]
fn a_first_row_starting_with_a_or_q_is_a_card_not_a_header() {
    for list in [
        "apple\tfruit\npear\tfruit\n",
        "la maison\ta house\nle chien\tthe dog\n",
        "quick\tschnell\nslow\tlangsam\n",
    ] {
        assert!(!text::read(list.as_bytes(), "words.txt").header, "{list}");
    }
    for header in ["Q\tA\nx\ty\n", "Q1\tA1\nx\ty\n", "q.\ta.\nx\ty\n", "Q 1\tA 1\nx\ty\n"] {
        assert!(text::read(header.as_bytes(), "words.txt").header, "{header}");
    }
}

fn cards(markdown: &str) -> Vec<(String, String, notes::NoteKind)> {
    notes::read(markdown, "n.md").cards.into_iter().map(|c| (c.front, c.back, c.kind)).collect()
}

fn card(front: &str, back: &str, kind: notes::NoteKind) -> (String, String, notes::NoteKind) {
    (front.to_string(), back.to_string(), kind)
}

#[test]
fn a_separator_inside_a_code_fence_makes_no_card() {
    assert_eq!(cards("Intro\n\n```rust\nuse std::collections::HashMap;\n\nlet a = b::c();\n```\n").len(), 0);
    assert_eq!(cards("~~~~\nx::y\n~~~\nstill::code\n~~~~\n").len(), 0);
    assert_eq!(cards("Call `std::mem::take` to move out.").len(), 0);
    // Code that is part of a card stays in it, blank lines and all.
    assert_eq!(
        cards("How do you print?\n?\n```\nprint(1)\n\nprint(2)\n```"),
        [card("How do you print?", "```\nprint(1)\n\nprint(2)\n```", Basic)]
    );
    // A highlight in code is code, not a cloze; outside code, it is one.
    assert_eq!(cards("```\nThe ==answer== here\n```").len(), 0);
    assert_eq!(cards("The ==answer== here").len(), 1);
}

#[test]
fn a_heading_just_above_a_question_stays_off_the_card() {
    assert_eq!(cards("# Topic\nWhat is it?\n?\nThe answer"), [card("What is it?", "The answer", Basic)]);
    assert_eq!(cards("Intro\n## Words\nchat::cat"), [card("chat", "cat", Basic)]);
}

#[test]
fn colons_inside_a_highlight_stay_in_the_cloze() {
    assert_eq!(cards("Use ==std::vector== here."), [card("Use {{c1::std::vector::}} here.", "", Cloze)]);
    assert_eq!(cards("Use ==this== for::that"), [card("Use ==this== for", "that", Basic)]);
}

#[test]
fn a_line_of_spaces_ends_a_paragraph() {
    let source = notes::read("Question\n?\nAnswer\n   \t\nNext paragraph of prose.", "n.md");
    assert_eq!(
        source.cards,
        [notes::NoteCard { front: "Question".into(), back: "Answer".into(), kind: Basic }]
    );
    assert_eq!(source.skipped, 1);
}

#[test]
fn the_first_separator_on_a_line_decides_the_card() {
    assert_eq!(cards("Q:: A ::: B"), [card("Q", "A ::: B", Basic)]);
    assert_eq!(cards("Term:::Meaning::more"), [card("Term", "Meaning::more", Reversed)]);
}

#[test]
fn a_highlight_holding_an_equals_sign_is_a_cloze() {
    assert_eq!(cards("Use ==a=b== here."), [card("Use {{c1::a=b}} here.", "", Cloze)]);
    assert_eq!(cards("x === y").len(), 0);
}

#[test]
fn a_sheet_part_with_another_name_is_read() {
    let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>uno</t></is></c><c r="B1" t="inlineStr"><is><t>one</t></is></c></row></sheetData></worksheet>"#;
    let dir = tempfile::tempdir().unwrap();
    let file = write(
        dir.path(),
        "named.xlsx",
        &zip(&[Entry::deflated("xl/worksheets/data.xml", sheet.as_bytes().to_vec())]),
    );
    assert_eq!(xlsx::read(&file, &Limits::DEFAULT).unwrap().rows, [["uno", "one"]]);
    // A numbered sheet still comes first.
    let other = sheet.replace("uno", "dos").replace("one", "two");
    let both = zip(&[
        Entry::deflated("xl/worksheets/data.xml", sheet.as_bytes().to_vec()),
        Entry::deflated("xl/worksheets/sheet2.xml", other.as_bytes().to_vec()),
    ]);
    let file = write(dir.path(), "both.xlsx", &both);
    assert_eq!(xlsx::read(&file, &Limits::DEFAULT).unwrap().rows, [["dos", "two"]]);
}

#[test]
fn inline_strings_leave_out_phonetic_readings() {
    let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>漢字</t><rPh sb="0" eb="2"><t>かんじ</t></rPh></is></c><c r="B1" t="inlineStr"><is><r><t>kan</t></r><r><t>ji</t></r></is></c></row></sheetData></worksheet>"#;
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "readings.xlsx", &workbook(sheet, "<sst/>"));
    assert_eq!(xlsx::read(&file, &Limits::DEFAULT).unwrap().rows, [["漢字", "kanji"]]);
}

#[test]
fn a_code_span_starting_a_line_opens_no_fence() {
    assert_eq!(
        cards("```x``` :: y\n\nQ1 :: A1\n\nQ2 :: A2"),
        [card("```x```", "y", Basic), card("Q1", "A1", Basic), card("Q2", "A2", Basic)]
    );
    // A fence's info string may hold no backtick, but a tilde fence's may.
    assert_eq!(cards("~~~ `x`\na::b\n~~~\n\nQ::A"), [card("Q", "A", Basic)]);
}

#[test]
fn equals_signs_with_spaces_inside_are_not_a_highlight() {
    assert_eq!(cards("1 + 1 == 2 :: true == true"), [card("1 + 1 == 2", "true == true", Basic)]);
    assert_eq!(cards("x == y and ==z== here"), [card("x == y and {{c1::z}} here", "", Cloze)]);
}

#[test]
fn a_card_line_with_an_empty_side_keeps_the_paragraph_s_cloze() {
    let source = notes::read("The ==mitochondria== makes energy.\nstatus::", "n.md");
    assert_eq!(
        source.cards,
        [
            notes::NoteCard { front: "status".into(), back: String::new(), kind: Basic },
            notes::NoteCard {
                front: "The {{c1::mitochondria}} makes energy.\nstatus::".into(),
                back: String::new(),
                kind: Cloze
            },
        ]
    );
    assert_eq!(source.skipped, 0);
}

#[test]
fn unclosed_backtick_runs_are_read_in_one_pass() {
    // Runs of 1, 2, 3 and more backticks, none closed: each once read
    // the rest of the line looking for its partner.
    let mut line = String::new();
    let mut n = 1;
    while line.len() < 4_000_000 {
        line.push_str(&"`".repeat(n));
        line.push('x');
        n += 1;
    }
    line.push_str(" a::b");
    let started = std::time::Instant::now();
    let found = cards(&line);
    let took = started.elapsed();
    assert_eq!(found.len(), 1);
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}

#[test]
fn a_quote_inside_a_cell_quotes_nothing() {
    let source = text::read(b"height\t5'11\"####weight\t80kg####age\t30", "quizlet.txt");
    assert_eq!(source.rows, [["height", "5'11\""], ["weight", "80kg"], ["age", "30"]]);
}

#[test]
fn a_lone_a_or_q_is_a_header_only_beside_another_name() {
    let list = "a\tto, at\nabajo\tbelow\n";
    assert!(!text::read(list.as_bytes(), "words.txt").header);
    for header in ["q\ta\nx\ty\n", "a\tTags\nx\ty\n", "Front\ta\nx\ty\n"] {
        assert!(text::read(header.as_bytes(), "words.txt").header, "{header}");
    }
}

#[test]
fn a_first_row_with_one_known_word_is_a_card() {
    for list in [
        "front\tthe forward part\nback\tthe rear\n",
        "answer\tla réponse\nquestion\tla question\n",
        "note\tune note\nsource\tune source\n",
        "word\tle mot\nexample\tl'exemple\n",
    ] {
        assert!(!text::read(list.as_bytes(), "words.txt").header, "{list}");
    }
    // Two names, or one beside a column the header leaves unnamed.
    for header in ["Front\tBack\nx\ty\n", "Term\tDefinition\nx\ty\n", "Q1\tA2\nx\ty\n", "Word\t\nx\ty\n"] {
        assert!(text::read(header.as_bytes(), "words.txt").header, "{header}");
    }
}

#[test]
fn a_closed_quote_reopens_nothing() {
    let source = text::read(b"\"a\" \"b####x\ty####z\tw", "words.txt");
    assert_eq!(source.rows.len(), 3);
}

#[test]
fn a_row_of_column_names_including_a_language_is_a_header() {
    for header in [
        "Word,English\nhouse,maison\n",
        "Kanji,English\n漢字,kanji\n",
        "English,French\nhello,bonjour\n",
        "Term,Def\nx,y\n",
        "Prompt,Response\nx,y\n",
        "Question,Correct answer\nwhat is it?,this\n",
        "Front,Back side\nx,y\n",
        "Word,Part of speech,Gender\nmaison,noun,f\n",
    ] {
        assert!(text::read(header.as_bytes(), "words.csv").header, "{header}");
    }
    // One known name beside words of the list is the list's first card.
    for list in [
        "Word,Wort\nhouse,Haus\n",
        "Question,Frage\nanswer,Antwort\n",
        "Example,Beispiel\nto go,gehen\n",
        "Translation,Paris\nwhat is the capital of France?,Paris\n",
        "Kanji,Japanese characters\n水,water\n",
        "Word,Palabra\nHouse,Casa\n",
        "Front,the forward part\nBack,the rear\n",
    ] {
        assert!(!text::read(list.as_bytes(), "words.csv").header, "{list}");
    }
}

#[test]
fn anki_s_plain_text_export_reads_its_header_lines() {
    let file =
        "#separator:tab\n#html:true\n#columns:Front\tBack\nTom &amp; Jerry\tcartoon\nif x &lt; 5\tsmall\n";
    let source = text::read(file.as_bytes(), "notes.txt");
    assert!(source.header);
    assert_eq!(source.rows, [["Front", "Back"], ["Tom &amp; Jerry", "cartoon"], ["if x &lt; 5", "small"]]);
    assert_eq!(source.html, Some(true));
    let plain = text::read(b"#separator:tab\n#html:false\nx &lt; 5\tsmall\n", "notes.txt");
    assert_eq!(plain.html, Some(false));
    assert_eq!(text::read(b"x &lt; 5\tsmall\n", "notes.txt").html, None);
}

#[test]
fn a_language_column_takes_the_back_when_none_is_named_back() {
    use text::Role::{Back, Extra, Front};
    let roles = |csv: &str| {
        let source = text::read(csv.as_bytes(), "words.csv");
        assert!(source.header, "{csv}");
        text::guess_roles(&source.rows, source.header)
    };
    assert_eq!(roles("Word,Gender,English\nHaus,das,house\n"), [Front, Extra, Back]);
    assert_eq!(roles("Word,Part of speech,English\nHaus,noun,house\n"), [Front, Extra, Back]);
    assert_eq!(roles("English,French\nhello,bonjour\n"), [Front, Back]);
}

#[test]
fn more_column_names_make_a_header() {
    for header in [
        "Verb,Meaning\nx,y\n",
        "Concept,Explanation\nx,y\n",
        "Character,Pinyin,Meaning\nx,y,z\n",
        "Hanzi,Pinyin,English\nx,y,z\n",
        "Infinitive,English\nx,y\n",
    ] {
        assert!(text::read(header.as_bytes(), "words.csv").header, "{header}");
    }
}

#[test]
fn anki_s_column_lines_give_each_column_its_role() {
    use text::Role::{Back, Front, Skip, Tags};
    let file = "#separator:tab\n#html:true\n#notetype column:1\n#deck column:2\n#tags column:5\nBasic\tFrench\tchien\tdog\tanimals\n";
    let source = text::read(file.as_bytes(), "notes.txt");
    assert_eq!(text::guess_roles(&source.rows, source.header), [Skip, Skip, Front, Back, Tags]);
    let file = "#separator:tab\n#tags column:3\nchien\tdog\tanimals\n";
    let source = text::read(file.as_bytes(), "notes.txt");
    assert_eq!(text::guess_roles(&source.rows, source.header), [Front, Back, Tags]);
}

#[test]
fn a_one_line_anki_export_keeps_its_row() {
    let source =
        text::read(b"#separator:tab\n#html:true\nTom &amp; Jerry &amp; Spike\tcartoon\n", "notes.txt");
    assert_eq!(source.rows, [["Tom &amp; Jerry &amp; Spike", "cartoon"]]);
}

#[test]
fn a_tags_column_is_never_taken_for_the_front_or_back() {
    use text::Role::{Back, Front, Tags};
    let roles = |csv: &str| {
        let source = text::read(csv.as_bytes(), "words.csv");
        text::guess_roles(&source.rows, source.header)
    };
    assert_eq!(roles("Tags,Spanish,English\ngreet,hola,hello\n"), [Tags, Front, Back]);
    assert_eq!(roles("Front,Tags\nx,t\n"), [Front, Tags]);
}

#[test]
fn any_anki_header_line_keeps_a_one_line_file_from_splitting_at_semicolons() {
    let source = text::read(b"#html:true\na;b;c\n", "notes.txt");
    assert_eq!(source.rows, [["a", "b", "c"]]);
}

#[test]
fn a_mochi_file_repeating_one_long_cached_string_is_refused() {
    // One 100 KB keyword, then a thousand short codes standing for it.
    let mut data = format!("[\"^ \",\"~:decks\",[\"~:{}\"", "k".repeat(100_000));
    for _ in 0..1_000 {
        data.push_str(",\"^1\"");
    }
    data.push_str("]]");
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "bomb.mochi", &zip(&[Entry::deflated("data.json", data.into_bytes())]));
    let err = mochi::read(&path, &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
}

/// French.xlsx with its sheet replaced by `rows` (the `<row>` elements).
fn sheet_with(rows: &str, strings: Option<&str>) -> std::path::PathBuf {
    let sheet = format!(
        "<?xml version=\"1.0\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetData>{rows}</sheetData></worksheet>"
    );
    let mut parts: Vec<Entry> = entries(&fixture("french.xlsx"))
        .into_iter()
        .filter(|(name, _)| name != "xl/sharedStrings.xml")
        .map(|(name, data)| match name.as_str() {
            "xl/worksheets/sheet1.xml" => Entry::deflated(&name, sheet.clone().into_bytes()),
            _ => Entry::deflated(&name, data),
        })
        .collect();
    if let Some(strings) = strings {
        parts.push(Entry::deflated("xl/sharedStrings.xml", strings.as_bytes().to_vec()));
    }
    let dir = tempfile::tempdir().unwrap().keep();
    write(&dir, "made-up.xlsx", &zip(&parts))
}

#[test]
fn a_sheet_reaching_its_last_column_is_refused() {
    let mut rows = String::new();
    for n in 1..=100 {
        let _ = write!(rows, "<row r=\"{n}\"><c r=\"XFD{n}\"/></row>");
    }
    let err = xlsx::read(&sheet_with(&rows, None), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
}

#[test]
fn a_sheet_repeating_one_long_shared_string_is_refused() {
    let strings = format!(
        "<?xml version=\"1.0\"?><sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <si><t>{}</t></si></sst>",
        "s".repeat(100_000)
    );
    let mut rows = String::new();
    for n in 1..=1_000 {
        let _ = write!(rows, "<row r=\"{n}\"><c r=\"A{n}\" t=\"s\"><v>0</v></c></row>");
    }
    let err = xlsx::read(&sheet_with(&rows, Some(&strings)), &Limits::DEFAULT).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge { .. }), "{err:?}");
}

#[test]
fn a_long_chain_of_mochi_decks_reads_quickly_and_stops_nesting() {
    // Each deck the parent of the next, 20,000 deep.
    let mut decks = String::new();
    for i in 0..20_000 {
        let parent = if i == 0 { String::new() } else { format!(" :parent-id \"d{}\"", i - 1) };
        let _ = write!(decks, "{{:id \"d{i}\" :name \"n{i}\"{parent}}} ");
    }
    let data = format!("{{:version 2 :decks [{decks}]}}");
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "chain.mochi", &zip(&[Entry::deflated("data.edn", data.into_bytes())]));
    let started = std::time::Instant::now();
    let p = mochi::read(&path, &Limits::DEFAULT).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    let deepest = p.decks.values().map(Vec::len).max().unwrap();
    assert_eq!(deepest, kata_core::MAX_DECK_LEVELS);
    assert!(p.decks.values().any(|d| d.last().is_some_and(|n| n.ends_with("n19999"))));
}

#[test]
fn a_mochi_file_whose_deck_paths_would_outgrow_it_is_refused() {
    // One long deck name, copied into the path of each deck under it.
    let mut data = format!("{{:decks [{{:id \"top\" :name \"{}\"}}", "n".repeat(128 << 10));
    for i in 0..400 {
        let _ = write!(data, " {{:id \"d{i}\" :name \"x\" :parent-id \"top\"}}");
    }
    data.push_str("] :cards []}");
    let refused = mochi_with("data.edn", &data).err();
    assert!(matches!(refused, Some(ImportError::TooLarge { .. })), "{refused:?}");
    // A few decks under a long name still read.
    let small = format!(
        "{{:decks [{{:id \"top\" :name \"{}\"}} {{:id \"d\" :name \"x\" :parent-id \"top\"}}] :cards []}}",
        "n".repeat(1_000)
    );
    assert_eq!(mochi_with("data.edn", &small).unwrap().decks.len(), 2);
}

#[test]
fn an_anki_export_keeps_its_rows_to_lines() {
    let source =
        text::read(b"#separator:tab\nfront one####literal\tback one\nfront two\tback two\n", "notes.txt");
    assert_eq!(
        source.rows,
        [vec!["front one####literal", "back one"], vec!["front two", "back two"]],
        "Quizlet's #### marker splits only Quizlet's text"
    );
}

#[test]
fn a_column_named_for_one_side_is_never_taken_for_the_other() {
    let rows = |names: &[&str]| {
        vec![names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>(), vec!["a".into(), "b".into()]]
    };
    assert_eq!(text::guess_roles(&rows(&["Answer", "Context"]), true), [Role::Back, Role::Front]);
    assert_eq!(text::guess_roles(&rows(&["Notes", "Question"]), true), [Role::Back, Role::Front]);
}

#[test]
fn two_columns_named_for_one_side_still_make_a_card() {
    let rows = |names: &[&str]| {
        vec![names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>(), vec!["a".into(), "b".into()]]
    };
    assert_eq!(text::guess_roles(&rows(&["Reading", "Meaning"]), true), [Role::Front, Role::Back]);
    assert_eq!(text::guess_roles(&rows(&["Word", "Kanji"]), true), [Role::Front, Role::Back]);
    let three = |names: &[&str]| {
        vec![
            names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>(),
            vec!["a".into(), "b".into(), "c".into()],
        ]
    };
    assert_eq!(
        text::guess_roles(&three(&["Reading", "Meaning", "Notes"]), true),
        [Role::Front, Role::Back, Role::Extra]
    );
    assert_eq!(
        text::guess_roles(&three(&["Word", "Kanji", "Notes"]), true),
        [Role::Front, Role::Back, Role::Extra]
    );
    // Only names Kata knows steer the guess: a language's name is the word
    // itself, and a column named for nothing it knows (an index, a lesson,
    // an example) never takes a side from a named one.
    let guess = |names: &[&str]| {
        let mut rows = vec![names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>()];
        rows.push((0..names.len()).map(|i| format!("cell {i}")).collect());
        text::guess_roles(&rows, true)
    };
    let (f, b, e) = (Role::Front, Role::Back, Role::Extra);
    assert_eq!(guess(&["Japanese", "Reading", "Meaning"]), [f, b, b]);
    assert_eq!(guess(&["Lesson", "Japanese", "Reading", "Meaning"]), [e, f, b, b]);
    assert_eq!(guess(&["No.", "Reading", "Meaning"]), [e, f, b]);
    assert_eq!(guess(&["Kanji", "Word", "Bedeutung"]), [f, f, b]);
    assert_eq!(guess(&["Front", "Example", "Audio"]), [f, b, e]);
    assert_eq!(guess(&["Word", "Example", "Category"]), [f, b, e]);
    assert_eq!(guess(&["Word", "Kanji", "Lesson"]), [f, b, e]);
    assert_eq!(guess(&["Kanji", "Word", "JLPT"]), [f, b, e]);
    assert_eq!(guess(&["Word", "Gender", "English"]), [f, e, b]);
    // A language's name is the word only beside a column named for the
    // back; beside nothing named it is the back.
    assert_eq!(guess(&["Swahili", "English", "Notes"]), [f, b, e]);
    assert_eq!(guess(&["Ukrainian", "English", "Example"]), [f, b, e]);
    assert_eq!(guess(&["Phrase", "Reading", "Meaning"]), [f, b, b]);
    assert_eq!(guess(&["Kana", "Reading", "Meaning"]), [f, b, b]);
    assert_eq!(guess(&["Sentence", "English", "Audio", "Notes"]), [f, b, e, e]);
    // A reading or an example is extra beside a named front: it stands in
    // only for a front nothing names.
    assert_eq!(guess(&["Kanji", "Kana", "English"]), [f, e, b]);
    assert_eq!(guess(&["Word", "Kana", "English"]), [f, e, b]);
    assert_eq!(guess(&["Japanese", "Kana", "English"]), [f, e, b]);
    assert_eq!(guess(&["Word", "Meaning", "Sentence"]), [f, b, e]);
    assert_eq!(guess(&["Word", "Phrase", "Translation"]), [f, e, b]);
    assert_eq!(guess(&["Sentence", "Translation"]), [f, b]);
    let list = text::read("phrase,Satz,\nword,Wort,\nverb,Verb,noun\n".as_bytes(), "made-up.csv");
    assert!(!list.header, "a list starting with such a word has no header");
    let source = text::read("Reading,Meaning\nyomu,to read\n".as_bytes(), "made-up.csv");
    assert!(source.header);
    assert_eq!(text::guess_roles(&source.rows, source.header), [Role::Front, Role::Back]);
}
