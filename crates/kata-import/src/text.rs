// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text with one card per row: Quizlet's "Copy text" export, CSV and TSV
//! from Brainscape, Noji, `StudySmarter` or any spreadsheet. The layout is
//! found from the text itself; which column is which is guessed from a
//! header row when there is one, and the person can change it.

/// What the columns are separated by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Separator {
    Tab,
    Comma,
    Semicolon,
    /// ` - `, a dash with a space each side.
    Dash,
}

impl Separator {
    fn text(self) -> &'static str {
        match self {
            Separator::Tab => "\t",
            Separator::Comma => ",",
            Separator::Semicolon => ";",
            Separator::Dash => " - ",
        }
    }
}

/// Rows read from text or a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSource {
    /// Where it seems to come from, for the plan's words: "Quizlet",
    /// "Spreadsheet", "Excel" or "Text".
    pub source: &'static str,
    /// The file's name without its extension; empty for pasted text.
    pub name: String,
    /// Every row with something in it, cells trimmed; the header first, if any.
    pub rows: Vec<Vec<String>>,
    /// `None` for a sheet, which has cells of its own.
    pub separator: Option<Separator>,
    /// Whether the first row names the columns.
    pub header: bool,
    /// What an Anki export's `#html:` line says: every cell is HTML, or
    /// none is. `None` judges each cell by what it holds.
    pub html: Option<bool>,
}

/// What the `#key:value` lines at the top of Anki's "Notes in Plain Text"
/// export say about the rows below them.
#[derive(Default)]
struct AnkiHeader<'a> {
    /// Whether there were any such lines: the rows are then lines.
    seen: bool,
    separator: Option<Separator>,
    /// `#html:true` or `#html:false`.
    html: Option<bool>,
    /// `#columns:`, the columns' names.
    columns: Option<&'a str>,
    /// Columns named by `#tags column:3` and the like (counted from 1).
    named: Vec<(usize, &'static str)>,
}

impl AnkiHeader<'_> {
    /// The header row these lines give, if they name any column.
    fn header(&self, separator: Separator, rows: &[Vec<String>]) -> Option<Vec<String>> {
        if let Some(columns) = self.columns {
            return Some(columns.split(separator.text()).map(|c| c.trim().to_string()).collect());
        }
        let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
        let width = self.named.iter().map(|&(at, _)| at).max()?.max(widest);
        let mut names = vec![String::new(); width];
        for &(at, name) in &self.named {
            names[at - 1] = name.to_string();
        }
        Some(names)
    }
}

/// Anki's `#key:value` lines at the text's start, and the text after them.
/// A line with another key ends them: it is a row.
fn anki_header(text: &str) -> (AnkiHeader<'_>, &str) {
    let mut header = AnkiHeader::default();
    let mut rest = text;
    while let Some(line) = rest.strip_prefix('#') {
        let (line, after) = line.split_once('\n').unwrap_or((line, ""));
        let Some((key, value)) = line.split_once(':') else { break };
        // Columns past the 1,000th are a damaged line, not a real export.
        let column = || value.trim().parse::<usize>().ok().filter(|&at| (1..=1000).contains(&at));
        match key.trim().to_ascii_lowercase().as_str() {
            "separator" => {
                header.separator = match value.trim().to_ascii_lowercase().as_str() {
                    "tab" | "\t" => Some(Separator::Tab),
                    "comma" | "," => Some(Separator::Comma),
                    "semicolon" | ";" => Some(Separator::Semicolon),
                    _ => None,
                };
            }
            "columns" => header.columns = Some(value),
            "tags column" => header.named.extend(column().map(|at| (at, "Tags"))),
            "notetype column" => header.named.extend(column().map(|at| (at, "Notetype"))),
            "deck column" => header.named.extend(column().map(|at| (at, "Deck"))),
            "guid column" => header.named.extend(column().map(|at| (at, "GUID"))),
            "html" => header.html = value.trim().parse().ok(),
            "tags" | "deck" | "notetype" | "if matches" => {}
            _ => break,
        }
        header.seen = true;
        rest = after;
    }
    (header, rest)
}

/// What a column becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Front,
    Back,
    Extra,
    Tags,
    Skip,
}

/// Reads `bytes` (a file named `name`, or pasted text with no name).
#[allow(clippy::cast_precision_loss, reason = "a share of lines, compared with 0.6")]
pub fn read(bytes: &[u8], name: &str) -> TextSource {
    let text = decode(bytes);
    // Not trimmed: a first row's leading tab is its empty first cell.
    let whole = text.replace("\r\n", "\n").replace('\r', "\n");
    let (anki, text) = anki_header(&whole);
    let ext = extension(name);
    let lines: Vec<&str> = text.split('\n').filter(|l| !l.trim().is_empty()).collect();
    let share =
        |sep: &str| lines.iter().filter(|l| l.contains(sep)).count() as f64 / lines.len().max(1) as f64;
    // Quizlet's custom export marks its rows; a CSV or TSV file's rows are lines.
    let framed = ext == "csv" || ext == "tsv";
    let row_sep = if framed {
        "\n"
    } else if !anki.seen && marks_rows(text) {
        "####"
    } else if lines.len() == 1 && !anki.seen && !text.contains('\t') && text.matches(';').count() > 1 {
        ";"
    } else {
        "\n"
    };
    let separator = if let Some(separator) = anki.separator {
        separator
    } else if ext == "csv" {
        Separator::Comma
    } else if ext == "tsv" || share("\t") > 0.6 {
        Separator::Tab
    } else if share(",") > 0.6 {
        Separator::Comma
    } else if share(";") > 0.6 && row_sep != ";" {
        Separator::Semicolon
    } else if share(" - ") > 0.6 {
        Separator::Dash
    } else {
        Separator::Tab
    };
    let mut rows = parse_rows(text, separator.text(), row_sep);
    let header = if let Some(names) = anki.header(separator, &rows) {
        rows.insert(0, names);
        true
    } else {
        has_header(&rows)
    };
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
    let source = if ext == "csv" || ext == "tsv" || separator == Separator::Comma {
        "Spreadsheet"
    } else if separator == Separator::Tab && !header && widest <= 2 {
        "Quizlet"
    } else {
        "Text"
    };
    TextSource { source, name: stem(name), rows, separator: Some(separator), header, html: anki.html }
}

pub(crate) fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or_else(String::new, |(_, e)| e.to_ascii_lowercase())
}

/// A file name without its folders or its extension.
#[must_use]
pub fn stem(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').map_or(file, |(s, _)| s).to_string()
}

/// UTF-8 when it is (a byte-order mark dropped), and Windows-1252 when it
/// isn't, as older spreadsheets save text.
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

/// Windows-1252: Latin-1, but for the printable characters it puts in 0x80 to 0x9f.
fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
        '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}', '\u{90}',
        '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}',
        '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
    ];
    if (0x80..0xa0).contains(&b) { HIGH[usize::from(b - 0x80)] } else { char::from(b) }
}

/// Whether `text` holds Quizlet's `####` row marker outside a quoted cell.
/// A quote opens one only at a cell's start, as `parse_rows` reads it, so
/// the quote in `5'11"` quotes nothing.
fn marks_rows(text: &str) -> bool {
    let mut quoted = false;
    let mut cell_start = true;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if quoted {
            if let Some(after) = rest.strip_prefix("\"\"") {
                rest = after;
                continue;
            }
            quoted = c != '"';
            // What follows a closing quote joins its cell, as in `parse_rows`.
            cell_start = false;
        } else if rest.starts_with("####") {
            return true;
        } else if c == '"' && cell_start {
            quoted = true;
        } else if matches!(c, '\t' | ',' | ';' | '\n') {
            cell_start = true;
        } else if !c.is_whitespace() {
            cell_start = false;
        }
        rest = &rest[c.len_utf8()..];
    }
    false
}

/// Rows of cells. A cell that starts with `"` runs to its closing quote,
/// separators and line breaks included, `""` standing for one quote.
fn parse_rows(text: &str, sep: &str, row_sep: &str) -> Vec<Vec<String>> {
    let quotable = matches!(sep, "," | "\t" | ";");
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if quoted {
            if let Some(after) = rest.strip_prefix("\"\"") {
                cell.push('"');
                rest = after;
            } else {
                if c == '"' {
                    quoted = false;
                } else {
                    cell.push(c);
                }
                rest = &rest[c.len_utf8()..];
            }
            continue;
        }
        if c == '"' && quotable && cell.trim().is_empty() {
            quoted = true;
            cell.clear();
            rest = &rest[1..];
        } else if let Some(after) = rest.strip_prefix(sep) {
            row.push(std::mem::take(&mut cell));
            rest = after;
        } else if let Some(after) = rest.strip_prefix(row_sep) {
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
            rest = if row_sep == "\n" { after } else { after.strip_prefix('\n').unwrap_or(after) };
        } else {
            cell.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    tidy(rows)
}

/// Cells trimmed, and rows with nothing in them left out.
pub(crate) fn tidy(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.into_iter()
        .map(|r| r.into_iter().map(|c| c.trim().to_string()).collect::<Vec<_>>())
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect()
}

fn lower(s: &str) -> String {
    s.trim().to_lowercase()
}

/// `q`, `q.` or `q` then a number (`Q1`, `Q 2`), and the same for `a`;
/// never a word that happens to start with the letter, such as `apple`.
fn lettered(s: &str, letter: char) -> bool {
    let Some(rest) = s.strip_prefix(letter) else { return false };
    let rest = rest.strip_prefix('.').unwrap_or(rest).trim_start();
    rest.chars().all(|c| c.is_ascii_digit())
}

fn names_front(h: &str) -> bool {
    let h = lower(h);
    [
        "front",
        "front side",
        "term",
        "terms",
        "question",
        "questions",
        "prompt",
        "word",
        "words",
        "vocab",
        "vocabulary",
        "kanji",
        "hanzi",
        "character",
        "expression",
        "verb",
        "infinitive",
        "concept",
    ]
    .contains(&h.as_str())
        || lettered(&h, 'q')
}

fn names_back(h: &str) -> bool {
    let h = lower(h);
    [
        "back",
        "back side",
        "definition",
        "definitions",
        "def",
        "answer",
        "answers",
        "correct answer",
        "meaning",
        "meanings",
        "translation",
        "reading",
        // Meaning and translation in the languages a word list is most
        // often made from.
        "bedeutung",
        "übersetzung",
        "signification",
        "traduction",
        "significado",
        "traducción",
        "significato",
        "traduzione",
        "tradução",
        "response",
    ]
    .contains(&h.as_str())
        || lettered(&h, 'a')
}

/// Names that may hold the word itself, or else its reading or an
/// example: the front only where nothing names one.
fn names_wordlike(h: &str) -> bool {
    ["phrase", "phrases", "sentence", "sentences", "lemma", "kana", "hiragana", "katakana"]
        .contains(&lower(h).as_str())
}

fn names_tags(h: &str) -> bool {
    matches!(lower(h).as_str(), "tag" | "tags")
}

/// Whether a column's header names something about a card rather than
/// part of it (its tags, deck, note type or id), which can change in the
/// file without the card changing.
pub(crate) fn names_about(h: &str) -> bool {
    names_tags(h) || names_skip(h)
}

/// Columns that hold no part of a card: which note type or deck it came
/// from, and its id, as Anki's export can add.
fn names_skip(h: &str) -> bool {
    matches!(lower(h).as_str(), "notetype" | "note type" | "deck" | "guid")
}

fn names_extra(h: &str) -> bool {
    [
        "extra",
        "note",
        "notes",
        "example",
        "examples",
        "hint",
        "comment",
        "comments",
        "explanation",
        "source",
        "context",
        "part of speech",
        "gender",
        "plural",
        "pronunciation",
        "ipa",
        "pinyin",
        "romaji",
    ]
    .contains(&lower(h).as_str())
}

/// A language's name, as a column of a word list is often headed
/// (`Word,English`). It names no role: the column keeps its place.
fn names_language(h: &str) -> bool {
    [
        "english",
        "french",
        "german",
        "spanish",
        "italian",
        "portuguese",
        "dutch",
        "russian",
        "polish",
        "swedish",
        "norwegian",
        "danish",
        "finnish",
        "greek",
        "latin",
        "turkish",
        "arabic",
        "hebrew",
        "hindi",
        "japanese",
        "chinese",
        "mandarin",
        "cantonese",
        "korean",
        "vietnamese",
        "thai",
        "indonesian",
        "malay",
    ]
    .contains(&lower(h).as_str())
}

/// Whether the first row reads as column names: short, and either two of
/// them names Kata knows (a language's name among them), or one beside a
/// column left unnamed. A word list may well start with "front" or "a", so
/// one name on its own isn't enough: guessing a header wrongly loses a card,
/// where missing one only adds a card that can be deleted. A lone `q` or
/// `a` needs another name beside it.
pub(crate) fn has_header(rows: &[Vec<String>]) -> bool {
    let Some(first) = rows.first() else { return false };
    let names = |c: &&String| {
        names_front(c)
            || names_back(c)
            || names_tags(c)
            || names_extra(c)
            || names_skip(c)
            || names_language(c)
    };
    let lone = |c: &&String| matches!(lower(c).as_str(), "q" | "q." | "a" | "a.");
    let known: Vec<&String> = first.iter().filter(names).collect();
    let beside_unnamed = known.len() == 1 && !lone(&known[0]) && first.iter().any(String::is_empty);
    rows.len() > 1 && (known.len() > 1 || beside_unnamed) && first.iter().all(|c| c.chars().count() < 40)
}

/// Which column does what: the first two are front and back and the rest
/// extra, unless a header row says otherwise.
pub fn guess_roles(rows: &[Vec<String>], header: bool) -> Vec<Role> {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut roles: Vec<Role> = (0..width)
        .map(|i| match i {
            0 => Role::Front,
            1 => Role::Back,
            _ => Role::Extra,
        })
        .collect();
    if let (true, Some(first)) = (header, rows.first()) {
        for (role, name) in roles.iter_mut().zip(first) {
            if names_front(name) {
                *role = Role::Front;
            } else if names_back(name) {
                *role = Role::Back;
            } else if names_tags(name) {
                *role = Role::Tags;
            } else if names_skip(name) {
                *role = Role::Skip;
            } else {
                // A column the header doesn't name (an index, say) is extra.
                *role = Role::Extra;
            }
        }
        // A column named for tags, or for none of a card, is never a side,
        // nor is one named for the other side.
        let unnamed = |i: usize| first.get(i).is_none_or(|n| n.trim().is_empty());
        let open = |roles: &[Role], i: usize| roles[i] == Role::Extra;
        if !roles.contains(&Role::Front) {
            // Only names Kata knows steer: the first column left unnamed;
            // then, beside one named for the back, one named for a language
            // or for something like a word (`Japanese,Reading,Meaning`,
            // `Phrase,Reading,Meaning`; beside nothing named, as in
            // `Swahili,English`, the language is the back); or, with two
            // named for the back (`No.,Reading,Meaning`), the first of
            // those; or else the first open one.
            let backs = roles.iter().filter(|r| **r == Role::Back).count();
            let at = (0..width)
                .find(|&i| open(&roles, i) && unnamed(i))
                .or_else(|| {
                    (0..width)
                        .find(|&i| {
                            open(&roles, i)
                                && first.get(i).is_some_and(|n| names_language(n) || names_wordlike(n))
                        })
                        .filter(|_| backs > 0)
                })
                .or_else(|| roles.iter().position(|r| *r == Role::Back).filter(|_| backs > 1))
                .or_else(|| (0..width).find(|&i| open(&roles, i)));
            if let Some(at) = at {
                roles[at] = Role::Front;
            }
        }
        if !roles.contains(&Role::Back) {
            // A column named for a language (`Word,Gender,English`), then
            // one left unnamed; or, with two named for the front
            // (`Word,Kanji,Lesson`), the second of those; or else the first
            // open one.
            let front = roles.iter().position(|r| *r == Role::Front);
            let free: Vec<usize> = (0..width).filter(|&i| Some(i) != front && open(&roles, i)).collect();
            let at = free
                .iter()
                .find(|&&i| first.get(i).is_some_and(|n| names_language(n)))
                .or_else(|| free.iter().find(|&&i| unnamed(i)))
                .copied()
                .or_else(|| (0..width).filter(|&i| roles[i] == Role::Front).nth(1))
                .or_else(|| free.first().copied());
            if let Some(at) = at {
                roles[at] = Role::Back;
            }
        }
    }
    roles
}
