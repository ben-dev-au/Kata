// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fuzzing the readers on the stable toolchain, for when `cargo fuzz`
//! (nightly, coverage-guided) can't be installed. Each target mutates the
//! fixtures where their structure lives: rows and cells of SQLite tables
//! inside a package, XML inside a sheet, JSON inside a Mochi file, as well
//! as their raw bytes; then reads and plans the result. A panic, a read
//! slower than 5 s or more than 512 MB held is a finding, saved under
//! `target/fuzz-findings/<target>/` to become a test.
//!
//! `cargo run --release -p kata-import --example fuzz -- <target> <seconds> [seed]`
//! with `<target>` one of `anki`, `mochi`, `text`, `xlsx`, `notes`, `convert`
//! or `all`. Exits 1 on any finding.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use kata_core::model::CardKind;
use kata_import::convert::{ConvertOptions, to_markdown};
use kata_import::plan::{self, Again};
use kata_import::{Limits, anki, mochi, notes, text, xlsx};
use peak_alloc::PeakAlloc;

#[global_allocator]
static MEMORY: PeakAlloc = PeakAlloc;

const NOW: i64 = 1_803_945_600_000;
const SLOW: Duration = Duration::from_secs(5);
const MEMORY_MB: f32 = 512.0;

/// A small, seedable generator: the same seed gives the same run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { usize::try_from(self.next() % n as u64).unwrap_or(0) }
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// Fragments that steer a text reader toward its edges.
const TOKENS: &[&str] = &[
    "{{c1::",
    "::",
    "}}",
    "{{c65536::x}}",
    "{{",
    "<",
    ">",
    "</div>",
    "<div>",
    "<img src=\"",
    "\"",
    "'",
    "\t",
    ",",
    ";",
    "\n",
    "\r\n",
    "$$",
    "$",
    "\\(",
    "\\)",
    "\\[",
    "```",
    "~~~",
    "<table><tr><td colspan=9999>",
    "&#x",
    "&#1114112;",
    "<br>",
    "[sound:a.mp3]",
    "<pre><code class=\"language-",
    "<b><i><u>",
    "\u{0}",
    "\u{feff}",
    "\u{202e}",
    "==",
    "<span style=\"color:",
    "](",
    "![",
    "#",
    "- ",
    "Q:",
    "A:",
    "?",
    "<!--",
    "-->",
    "<script>",
    "data:image/png;base64,",
];

fn mutate_bytes(rng: &mut Rng, data: &mut Vec<u8>, other: &[u8]) {
    for _ in 0..=rng.below(4) {
        let len = data.len();
        match rng.below(8) {
            0 if len > 0 => {
                let i = rng.below(len);
                data[i] ^= 1 << rng.below(8);
            }
            1 if len > 0 => {
                let i = rng.below(len);
                data[i] = [0, 0xff, 0x7f, 0x80, b'0', b'9'][rng.below(6)];
            }
            2 => {
                let at = rng.below(len + 1);
                let n = rng.below(16) + 1;
                let bytes: Vec<u8> = (0..n).map(|_| u8::try_from(rng.next() & 0xff).unwrap_or(0)).collect();
                data.splice(at..at, bytes);
            }
            3 if len > 1 => {
                let at = rng.below(len);
                let n = rng.below((len - at).min(64)) + 1;
                data.drain(at..at + n);
            }
            4 if len > 1 => {
                let at = rng.below(len);
                let n = rng.below((len - at).min(256)) + 1;
                let copy = data[at..at + n].to_vec();
                let to = rng.below(len + 1);
                data.splice(to..to, copy);
            }
            5 if len > 0 => data.truncate(rng.below(len)),
            6 if !other.is_empty() => {
                let at = rng.below(other.len());
                let n = rng.below((other.len() - at).min(512)) + 1;
                let to = rng.below(len + 1);
                data.splice(to..to, other[at..at + n].iter().copied());
            }
            _ => {
                let token = TOKENS[rng.below(TOKENS.len())].as_bytes();
                let to = rng.below(len + 1);
                data.splice(to..to, token.iter().copied());
            }
        }
    }
}

fn mutate_text(rng: &mut Rng, text: &str, other: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    mutate_bytes(rng, &mut bytes, other.as_bytes());
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A finding: what went wrong, and the input that did it.
struct Finding {
    what: String,
    input: Vec<u8>,
    extension: &'static str,
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a fixture is a zip");
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).expect("a fixture's entry");
            let name = f.name().unwrap_or_default().to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data).expect("a fixture's entry reads");
            (name, data)
        })
        .collect()
}

/// A zip of `entries`, deflated, by a minimal writer: the zip crate is
/// built to read only.
fn zip_of(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    use std::io::Write as _;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(data).expect("deflating to memory");
        let packed = z.finish().expect("deflating to memory");
        let crc = crc32fast::hash(data);
        let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let header = |sig: u32, v: &mut Vec<u8>| {
            v.extend(sig.to_le_bytes());
            if sig == 0x0201_4b50 {
                v.extend(20u16.to_le_bytes());
            }
            v.extend(20u16.to_le_bytes());
            v.extend(0u16.to_le_bytes());
            v.extend(8u16.to_le_bytes());
            v.extend(0u32.to_le_bytes());
            v.extend(crc.to_le_bytes());
            v.extend(u32::try_from(packed.len()).unwrap_or(u32::MAX).to_le_bytes());
            v.extend(u32::try_from(data.len()).unwrap_or(u32::MAX).to_le_bytes());
            v.extend(u16::try_from(name.len()).unwrap_or(u16::MAX).to_le_bytes());
            v.extend(0u16.to_le_bytes());
        };
        header(0x0403_4b50, &mut out);
        out.extend(name.as_bytes());
        out.extend(&packed);
        header(0x0201_4b50, &mut central);
        // Comment and disk numbers, then internal and external attributes.
        central.extend([0u8; 10]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = u32::try_from(out.len()).unwrap_or(u32::MAX);
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(u32::try_from(central.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// Random changes to the rows of an SQLite database's tables: odd values
/// in any column, rows deleted and repeated.
fn mutate_sqlite(rng: &mut Rng, db: &[u8], scratch: &Path) -> Vec<u8> {
    let path = scratch.join("mutating.sqlite");
    let _ = std::fs::remove_file(&path);
    std::fs::write(&path, db).expect("scratch is writable");
    if let Ok(conn) = rusqlite::Connection::open(&path) {
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .unwrap_or_default();
        for _ in 0..=rng.below(6) {
            let Some(table) = tables.get(rng.below(tables.len())) else { break };
            let columns: Vec<String> = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
                .unwrap_or_default();
            let row = "rowid = (SELECT rowid FROM \"{t}\" ORDER BY random() LIMIT 1)".replace("{t}", table);
            let _ = match rng.below(10) {
                0 => conn.execute(&format!("DELETE FROM \"{table}\" WHERE {row}"), []),
                1 => conn
                    .execute(&format!("INSERT INTO \"{table}\" SELECT * FROM \"{table}\" WHERE {row}"), []),
                _ => {
                    let Some(column) = columns.get(rng.below(columns.len())) else { continue };
                    let current: Option<String> = conn
                        .query_row(
                            &format!("SELECT CAST(\"{column}\" AS TEXT) FROM \"{table}\" WHERE {row}"),
                            [],
                            |r| r.get(0),
                        )
                        .ok()
                        .flatten();
                    let value: rusqlite::types::Value = match rng.below(9) {
                        0 => rusqlite::types::Value::Null,
                        1 => rusqlite::types::Value::Integer(
                            [i64::MIN, i64::MAX, -1, 0, 1 << 40][rng.below(5)],
                        ),
                        2 => rusqlite::types::Value::Real(f64::NAN),
                        3 => rusqlite::types::Value::Blob(vec![0xff; rng.below(64)]),
                        4 => rusqlite::types::Value::Text("x".repeat(1 << 20)),
                        5 => rusqlite::types::Value::Text("\u{1f}".repeat(rng.below(8))),
                        _ => rusqlite::types::Value::Text(mutate_text(
                            rng,
                            current.as_deref().unwrap_or(""),
                            "",
                        )),
                    };
                    conn.execute(&format!("UPDATE \"{table}\" SET \"{column}\" = ?1 WHERE {row}"), [value])
                }
            };
        }
    }
    std::fs::read(&path).unwrap_or_default()
}

/// Runs `read` on one input, turning a panic, a slow read or memory past
/// the limit into a finding.
fn check(input: &[u8], extension: &'static str, read: impl FnOnce()) -> Option<Finding> {
    MEMORY.reset_peak_usage();
    let start = Instant::now();
    let outcome = catch_unwind(AssertUnwindSafe(read));
    let took = start.elapsed();
    let peak = MEMORY.peak_usage_as_mb();
    let what = match outcome {
        Err(e) => Some(format!(
            "panicked: {}",
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_default()
        )),
        Ok(()) if took > SLOW => Some(format!("took {} ms", took.as_millis())),
        Ok(()) if peak > MEMORY_MB => Some(format!("held {peak:.0} MB")),
        Ok(()) => None,
    };
    what.map(|what| Finding { what, input: input.to_vec(), extension })
}

fn plan_text(source: &text::TextSource) {
    let roles = text::guess_roles(&source.rows, source.header);
    let _ = plan::build_text(source, &roles, CardKind::Basic, &HashMap::new(), Again::Update);
}

struct Seeds {
    legacy: Vec<(String, Vec<u8>)>,
    modern: Vec<(String, Vec<u8>)>,
    mochi: Vec<(String, Vec<u8>)>,
    xlsx: Vec<(String, Vec<u8>)>,
    texts: Vec<String>,
    notes: String,
    html: Vec<String>,
}

fn seeds() -> Seeds {
    let read = |name: &str| std::fs::read(fixture(name)).expect("a fixture");
    let text = |name: &str| String::from_utf8_lossy(&read(name)).into_owned();
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let mut html = Vec::new();
    for name in ["sample-modern.apkg", "sample-legacy.apkg"] {
        if let Ok(package) = anki::read(&fixture(name), &Limits::DEFAULT, scratch.path()) {
            html.extend(package.notes.into_iter().flat_map(|n| n.fields));
        }
    }
    Seeds {
        legacy: entries(&read("sample-legacy.apkg")),
        modern: entries(&read("sample-modern.apkg")),
        mochi: entries(&read("sample.mochi")),
        xlsx: entries(&read("french.xlsx")),
        texts: vec![text("cs-terms.csv"), text("quizlet-export.txt")],
        notes: text("obsidian-notes.md"),
        html,
    }
}

fn one(target: &str, rng: &mut Rng, seeds: &Seeds, scratch: &Path) -> Option<Finding> {
    let limits = Limits::DEFAULT;
    match target {
        "text" => {
            let base = &seeds.texts[rng.below(seeds.texts.len())];
            let other = &seeds.texts[rng.below(seeds.texts.len())];
            let input = mutate_text(rng, base, other).into_bytes();
            check(&input, "csv", || plan_text(&text::read(&input, "fuzz.csv")))
        }
        "notes" => {
            let input = mutate_text(rng, &seeds.notes, &seeds.html.join("\n"));
            check(input.as_bytes(), "md", || {
                let _ = plan::build_notes(&notes::read(&input, "fuzz.md"), &HashMap::new(), Again::Update);
            })
        }
        "convert" => {
            let base = &seeds.html[rng.below(seeds.html.len())];
            let other = &seeds.html[rng.below(seeds.html.len())];
            let input = mutate_text(rng, base, other);
            let media: BTreeSet<String> = ["heart.png".to_string(), "a.png".to_string()].into();
            let code_field = rng.chance(20);
            check(input.as_bytes(), "html", || {
                let _ =
                    to_markdown(&input, &ConvertOptions { media: &media, code_field, language_hint: None });
            })
        }
        "xlsx" => {
            let mut parts = seeds.xlsx.clone();
            let i = rng.below(parts.len());
            let other = parts[rng.below(parts.len())].1.clone();
            mutate_bytes(rng, &mut parts[i].1, &other);
            let mut input = zip_of(&parts);
            if rng.chance(20) {
                mutate_bytes(rng, &mut input, &[]);
            }
            let path = scratch.join("fuzz.xlsx");
            std::fs::write(&path, &input).ok()?;
            check(&input, "xlsx", || {
                if let Ok(source) = xlsx::read(&path, &limits) {
                    plan_text(&source);
                }
            })
        }
        "mochi" => {
            let mut parts = seeds.mochi.clone();
            let i = rng.below(parts.len());
            let other = parts[rng.below(parts.len())].1.clone();
            mutate_bytes(rng, &mut parts[i].1, &other);
            let mut input = zip_of(&parts);
            if rng.chance(20) {
                mutate_bytes(rng, &mut input, &[]);
            }
            let path = scratch.join("fuzz.mochi");
            std::fs::write(&path, &input).ok()?;
            check(&input, "mochi", || {
                if let Ok(package) = mochi::read(&path, &limits) {
                    let _ = plan::build(&package, &HashMap::new(), Again::Update, NOW);
                }
            })
        }
        "anki" => anki_one(rng, seeds, scratch, &limits),
        _ => None,
    }
}

/// A mutated Anki package, mostly by changing rows of its collection.
fn anki_one(rng: &mut Rng, seeds: &Seeds, scratch: &Path, limits: &Limits) -> Option<Finding> {
    let modern = rng.chance(50);
    let mut parts = if modern { seeds.modern.clone() } else { seeds.legacy.clone() };
    let db = if modern { "collection.anki21b" } else { "collection.anki2" };
    for part in &mut parts {
        if part.0 == db && rng.chance(80) {
            let plain = if modern {
                let mut out = Vec::new();
                let _ = ruzstd::decoding::StreamingDecoder::new(part.1.as_slice())
                    .map(|mut d| d.read_to_end(&mut out));
                out
            } else {
                part.1.clone()
            };
            let mutated = mutate_sqlite(rng, &plain, scratch);
            part.1 = if modern {
                ruzstd::encoding::compress_to_vec(
                    mutated.as_slice(),
                    ruzstd::encoding::CompressionLevel::Fastest,
                )
            } else {
                mutated
            };
        } else if rng.chance(15) {
            mutate_bytes(rng, &mut part.1, &[]);
        }
    }
    let mut input = zip_of(&parts);
    if rng.chance(15) {
        mutate_bytes(rng, &mut input, &[]);
    }
    let path = scratch.join("fuzz.apkg");
    std::fs::write(&path, &input).ok()?;
    let unpack = scratch.join("unpack");
    let _ = std::fs::remove_dir_all(&unpack);
    std::fs::create_dir_all(&unpack).ok()?;
    check(&input, "apkg", || {
        if let Ok(package) = anki::read(&path, limits, &unpack) {
            let _ = plan::build(&package, &HashMap::new(), Again::Update, NOW);
        }
    })
}

const TARGETS: &[&str] = &["anki", "mochi", "text", "xlsx", "notes", "convert"];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let target = args.first().map_or("all", String::as_str);
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0x5eed_2026);
    let targets: Vec<&str> = if target == "all" { TARGETS.to_vec() } else { vec![target] };
    if targets.iter().any(|t| !TARGETS.contains(t)) {
        eprintln!("targets: {} or all", TARGETS.join(", "));
        return ExitCode::FAILURE;
    }
    // A panic is caught and saved; its message would only clutter the run.
    std::panic::set_hook(Box::new(|_| {}));
    let seeds = seeds();
    let findings_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fuzz-findings");
    let mut found = 0;
    for target in targets {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let mut rng = Rng(seed ^ target.len() as u64 ^ 0x9e37_79b9_7f4a_7c15);
        let until = Instant::now() + Duration::from_secs(seconds);
        let mut runs = 0_u64;
        let mut kept = HashSet::new();
        while Instant::now() < until {
            runs += 1;
            if let Some(finding) = one(target, &mut rng, &seeds, scratch.path()) {
                // One file per kind of finding, so a common one doesn't flood the folder.
                let kind: String = finding.what.chars().take(80).collect();
                if kept.insert(kind) {
                    let dir = findings_dir.join(target);
                    let _ = std::fs::create_dir_all(&dir);
                    let file = dir.join(format!("{runs}.{}", finding.extension));
                    let _ = std::fs::write(&file, &finding.input);
                    println!("{target}: {} ({})", finding.what, file.display());
                }
                found += 1;
            }
        }
        println!("{target}: {runs} runs, {} kinds of finding", kept.len());
    }
    if found == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
