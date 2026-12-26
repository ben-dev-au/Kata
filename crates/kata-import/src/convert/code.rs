// SPDX-License-Identifier: AGPL-3.0-or-later
//! Code in a field: which language it is (from a class, the deck's name,
//! or a guess from the code itself), and the fence around it.

/// Names other apps use for a language, to the one Kata uses.
pub(crate) fn alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "py" | "python" | "python3" => "python",
        "js" | "javascript" | "jsx" => "javascript",
        "ts" | "typescript" => "typescript",
        "rs" | "rust" => "rust",
        "sql" | "postgres" | "mysql" | "sqlite" => "sql",
        "go" | "golang" => "go",
        "java" => "java",
        "c" | "cpp" | "c++" => "cpp",
        "css" => "css",
        "html" | "xml" => "html",
        "json" => "json",
        "bash" | "sh" | "shell" => "bash",
        _ => return None,
    })
}

/// The language a deck's path names, nearest the deck first
/// (`Programming::Rust` is Rust).
#[must_use]
pub fn language_from_deck(path: &[String]) -> Option<&'static str> {
    path.iter().rev().find_map(|p| alias(p.trim().to_lowercase().as_str()))
}

/// The code fenced, the fence longer than any run of backticks in it.
pub(crate) fn fence(code: &str, language: &str) -> String {
    let tick = "`".repeat(longest_run(code, '`').max(2) + 1);
    format!("{tick}{language}\n{code}\n{tick}")
}

/// The text as a code span, its backticks more than any run in it.
pub(crate) fn span(text: &str) -> String {
    match longest_run(text, '`') {
        0 => format!("`{text}`"),
        ticks => {
            let tick = "`".repeat(ticks + 1);
            format!("{tick} {text} {tick}")
        }
    }
}

/// The longest run of `c` in `s`.
pub(crate) fn longest_run(s: &str, c: char) -> usize {
    s.split(|x| x != c).map(|run| run.chars().count()).max().unwrap_or(0)
}

/// The language a `class` or `data-lang` names: `language-python`,
/// `lang-rs`, `brush: sql`, `highlight-go`, `sourceCode rust`. Only the
/// first such name counts, and a name starts only where a class does.
pub(crate) fn language_from_class(class: &str) -> Option<&'static str> {
    const PREFIXES: [&str; 5] = ["language", "lang", "brush:", "highlight", "sourcecode"];
    let lower: Vec<char> = class.to_lowercase().chars().collect();
    for i in 0..lower.len() {
        if i > 0 && !lower[i - 1].is_whitespace() {
            continue;
        }
        for prefix in PREFIXES {
            let p: Vec<char> = prefix.chars().collect();
            if !lower[i..].starts_with(&p) {
                continue;
            }
            let mut j = i + p.len();
            while j < lower.len() && (lower[j] == '-' || lower[j] == ':' || lower[j].is_whitespace()) {
                j += 1;
            }
            let start = j;
            while j < lower.len() && (lower[j].is_ascii_alphanumeric() || lower[j] == '+' || lower[j] == '#')
            {
                j += 1;
            }
            if j > start {
                return alias(&lower[start..j].iter().collect::<String>());
            }
        }
    }
    None
}

fn word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || *c == '_')
}

/// Where a pattern can match at `i`, and how many characters it takes.
type Pattern = fn(&[char], usize) -> Option<usize>;

fn at(s: &[char], i: usize, lit: &str) -> Option<usize> {
    let mut n = 0;
    for c in lit.chars() {
        if s.get(i + n) != Some(&c) {
            return None;
        }
        n += 1;
    }
    Some(n)
}

fn at_ignoring_case(s: &[char], i: usize, lit: &str) -> Option<usize> {
    let mut n = 0;
    for c in lit.chars() {
        if !s.get(i + n).is_some_and(|x| x.eq_ignore_ascii_case(&c)) {
            return None;
        }
        n += 1;
    }
    Some(n)
}

/// One of `lits` at `i`, where a word boundary comes before it (a word
/// starts there, or a symbol follows a word).
fn bounded(s: &[char], i: usize, lits: &[&str]) -> Option<usize> {
    let before = word(i.checked_sub(1).and_then(|p| s.get(p)));
    if before == word(s.get(i)) {
        return None;
    }
    lits.iter().find_map(|l| at(s, i, l))
}

fn line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn line_start(s: &[char], i: usize) -> bool {
    i == 0 || line_end(s[i - 1])
}

fn python(s: &[char], i: usize) -> Option<usize> {
    if line_start(s, i) {
        // The indent, within this line only: a run of blank lines is read once.
        let mut j = i;
        while s.get(j).is_some_and(|&c| c.is_whitespace() && !line_end(c)) {
            j += 1;
        }
        if let Some(n) = ["def ", "class ", "import ", "elif ", "print("].iter().find_map(|l| at(s, j, l)) {
            return Some(j + n - i);
        }
        if let Some(n) = at(s, j, "from ") {
            let mut k = j + n;
            let start = k;
            while s.get(k).is_some_and(|c| !c.is_whitespace()) {
                k += 1;
            }
            if k > start
                && let Some(m) = at(s, k, " import")
            {
                return Some(k + m - i);
            }
        }
    }
    for w in ["self", "None"] {
        if let Some(n) = bounded(s, i, &[w])
            && !word(s.get(i + n))
        {
            return Some(n);
        }
    }
    if s[i] == ':' {
        let mut j = i + 1;
        while s
            .get(j)
            .is_some_and(|c| c.is_whitespace() && !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        {
            j += 1;
        }
        if j == s.len() || matches!(s[j], '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return Some(j - i);
        }
    }
    None
}

fn rust(s: &[char], i: usize) -> Option<usize> {
    if let Some(n) =
        bounded(s, i, &["fn ", "let mut ", "impl ", "pub fn", "Option<", "Result<", "&str", "&mut "])
    {
        return Some(n);
    }
    if word(s.get(i)) {
        if at(s, i + 1, "!(").is_some() {
            return Some(3);
        }
        if at(s, i + 1, "::").is_some() && word(s.get(i + 3)) {
            return Some(4);
        }
    }
    None
}

fn sql(s: &[char], i: usize) -> Option<usize> {
    let before = word(i.checked_sub(1).and_then(|p| s.get(p)));
    if before || !word(s.get(i)) {
        return None;
    }
    ["SELECT", "FROM", "WHERE", "JOIN", "INSERT INTO", "GROUP BY", "ORDER BY"]
        .iter()
        .find_map(|l| at_ignoring_case(s, i, l).filter(|n| !word(s.get(i + n))))
}

fn javascript(s: &[char], i: usize) -> Option<usize> {
    bounded(s, i, &["const ", "let ", "function ", "=>", "console.log", "document."])
}

fn java(s: &[char], i: usize) -> Option<usize> {
    if let Some(n) = bounded(s, i, &["public ", "private ", "static void", "System.out"]) {
        return Some(n);
    }
    let n = bounded(s, i, &["new "])?;
    let mut j = i + n;
    if !s.get(j).is_some_and(char::is_ascii_uppercase) {
        return None;
    }
    j += 1;
    while word(s.get(j)) {
        j += 1;
    }
    (s.get(j) == Some(&'(')).then_some(j + 1 - i)
}

fn cpp(s: &[char], i: usize) -> Option<usize> {
    ["#include", "std::", "cout <<", "int main("].iter().find_map(|l| at(s, i, l))
}

fn go(s: &[char], i: usize) -> Option<usize> {
    bounded(s, i, &["func ", "package ", "fmt."])
}

/// How many times `pattern` matches, scanning left to right without overlaps.
fn count(s: &[char], pattern: Pattern) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < s.len() {
        match pattern(s, i) {
            Some(len) => {
                n += 1;
                i += len.max(1);
            }
            None => i += 1,
        }
    }
    n
}

/// The language the code looks most like, by counting each one's telltale
/// words; none when no language has more than one.
#[must_use]
pub fn guess_language(code: &str) -> Option<&'static str> {
    const LANGUAGES: [(&str, Pattern); 7] = [
        ("python", python),
        ("rust", rust),
        ("sql", sql),
        ("javascript", javascript),
        ("java", java),
        ("cpp", cpp),
        ("go", go),
    ];
    let s: Vec<char> = code.chars().collect();
    let (mut best, mut score) = (None, 1);
    for (name, pattern) in LANGUAGES {
        let n = count(&s, pattern);
        if n > score {
            best = Some(name);
            score = n;
        }
    }
    best
}

/// Whether text in a code font reads as a program: a line ends as only
/// code does, or it looks like some language and not like sentences.
pub(super) fn is_program(text: &str) -> bool {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let closes = |line: &str| line.starts_with([')', ']']) && line.chars().all(|c| ")],".contains(c));
    if text.starts_with("#!") || lines.clone().any(|l| l.ends_with([';', '{', '}', '(']) || closes(l)) {
        return true;
    }
    // A shell's comments look like headings, and may be sentences.
    let mut said = lines.clone().filter(|line| !line.starts_with('#'));
    if lines.clone().any(runs_a_command) && !said.any(is_sentence) {
        return true;
    }
    let sentences = lines.clone().filter(|line| is_sentence(line)).count();
    sentences * 2 <= lines.count() && guess_language(text).is_some()
}

/// Whether a line starts with a command a shell runs.
fn runs_a_command(line: &str) -> bool {
    const COMMANDS: [&str; 24] = [
        "awk", "cat", "cd", "chmod", "cp", "curl", "docker", "echo", "export", "git", "grep", "kill", "ls",
        "mkdir", "mv", "npm", "pip", "rm", "sed", "ssh", "sudo", "tar", "touch", "wget",
    ];
    let line = line.strip_prefix("$ ").unwrap_or(line);
    line.split(' ').next().is_some_and(|first| COMMANDS.contains(&first)) && line.contains(' ')
}

/// Whether a line is words: three or more, with no sign of a program
/// outside the code it holds between backticks. A colon may end it, and
/// words like "where" and "from" may be in it, but not shouted.
fn is_sentence(line: &str) -> bool {
    let words: String = line.split('`').step_by(2).collect::<Vec<_>>().join(" x ");
    let shouted = |word: &&str| word.len() > 2 && word.chars().all(|c| c.is_ascii_uppercase());
    let calls = || words.match_indices('(').any(|(i, _)| words[..i].ends_with(char::is_alphanumeric));
    words.split_whitespace().filter(|word| word.contains(char::is_alphabetic)).count() >= 3
        && !words.contains(['=', '{', '}', '[', ';', '<', '>', '|', '$'])
        && !calls()
        && words.split_whitespace().filter(shouted).count() < 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_guessed_from_its_words() {
        assert_eq!(guess_language("def f(self):\n    return None\n"), Some("python"));
        assert_eq!(
            guess_language("fn main() {\n    let mut x = Vec::new();\n    println!(\"{x:?}\");\n}"),
            Some("rust")
        );
        assert_eq!(guess_language("SELECT name FROM users WHERE id = 1"), Some("sql"));
        assert_eq!(guess_language("const x = () => console.log(1);"), Some("javascript"));
        assert_eq!(guess_language("#include <iostream>\nint main() { std::cout << 1; }"), Some("cpp"));
        assert_eq!(guess_language("package main\nfunc main() { fmt.Println(1) }"), Some("go"));
        assert_eq!(guess_language("hello world"), None);
    }

    #[test]
    fn a_class_names_its_language() {
        assert_eq!(language_from_class("language-python"), Some("python"));
        assert_eq!(language_from_class("brush: sql"), Some("sql"));
        assert_eq!(language_from_class("sourceCode rust"), Some("rust"));
        assert_eq!(language_from_class("highlight"), None);
        assert_eq!(language_from_deck(&["Programming".into(), "Rust".into()]), Some("rust"));
    }
}
