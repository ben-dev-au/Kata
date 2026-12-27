// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each command: the request it makes, and its answer as lines to read or,
//! with `--json`, as the API sends it.

use std::fmt::Write as _;
use std::io::Read;
use std::path::PathBuf;

use kata_api::{ApiError, Backend, Caller, CardEdit, CardInput, ImportHow, MAX_CARDS, Request, Response};
use kata_core::model::CardKind;

use crate::args::Args;
use crate::cards::{self, Format};

/// Why a command didn't run: the command line was wrong (exit 2), or Kata
/// refused it (exit 1).
pub enum Failure {
    Usage(String),
    Refused(ApiError),
}

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Self::Refused(e)
    }
}

/// Standard input, read once, for the one value given as `-`.
#[derive(Default)]
pub struct Input {
    taken: bool,
}

impl Input {
    fn bytes(&mut self) -> Result<Vec<u8>, Failure> {
        if std::mem::replace(&mut self.taken, true) {
            return Err(Failure::Usage("Only one value can be `-`: standard input reads once.".into()));
        }
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|e| ApiError::Failed(format!("Standard input couldn't be read: {e}.")))?;
        Ok(bytes)
    }

    /// `value`, or standard input (its last line break dropped) for `-`.
    fn value(&mut self, value: &str) -> Result<String, Failure> {
        if value != "-" {
            return Ok(value.to_owned());
        }
        let text = String::from_utf8(self.bytes()?)
            .map_err(|_| Failure::Usage("Standard input isn't UTF-8 text.".into()))?;
        let text = text.strip_suffix('\n').unwrap_or(&text);
        Ok(text.strip_suffix('\r').unwrap_or(text).to_owned())
    }

    fn flag(&mut self, args: &Args, name: &str) -> Result<Option<String>, Failure> {
        args.flag(name).map(|v| self.value(v)).transpose()
    }
}

/// The request the command line asks for.
///
/// # Errors
/// `Usage` for flags that don't go together or values that aren't known.
pub fn requests(args: &Args, input: &mut Input) -> Result<Vec<Request>, Failure> {
    let word = args.words.first().map(|w| input.value(w)).transpose()?.unwrap_or_default();
    Ok(match args.command.as_str() {
        "decks" => vec![Request::Decks],
        "create-deck" => vec![Request::CreateDeck { path: word }],
        "find" => vec![Request::Find {
            query: word,
            after: input.flag(args, "after")?,
            limit: input.flag(args, "limit")?.map(|l| number(&l, "--limit")).transpose()?,
        }],
        "card" => vec![Request::Card { id: word }],
        "add" => add(args, input, &word)?,
        "edit" => vec![Request::EditCard { id: word, edit: edit(args, input)?, suggest: None }],
        "import" => vec![Request::Import { path: absolute(&word)?, how: how(args)? }],
        other => return Err(Failure::Usage(format!("`kata {other}` isn't a command."))),
    })
}

fn number(text: &str, flag: &str) -> Result<u32, Failure> {
    text.parse().map_err(|_| Failure::Usage(format!("`{flag}` takes a number, not `{text}`.")))
}

fn kind(name: &str) -> Result<CardKind, Failure> {
    match name {
        "basic" => Ok(CardKind::Basic),
        "reversed" => Ok(CardKind::Reversed),
        "cloze" => Ok(CardKind::Cloze),
        "typed" => Ok(CardKind::Typed),
        "picture" => Ok(CardKind::Picture),
        _ => Err(Failure::Usage(format!(
            "`--kind` is basic, reversed, cloze, typed or picture, not `{name}`."
        ))),
    }
}

fn tags(list: &str) -> Vec<String> {
    list.split(',').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect()
}

/// The path as Kata will read it: a relative one is from here.
fn absolute(path: &str) -> Result<PathBuf, Failure> {
    std::path::absolute(path).map_err(|e| Failure::Usage(format!("`{path}` isn't a path: {e}.")))
}

fn how(args: &Args) -> Result<Option<ImportHow>, Failure> {
    let ways = [
        ("add-new-only", ImportHow::AddNewOnly),
        ("read-again", ImportHow::ReadAgain),
        ("replace", ImportHow::Replace),
    ];
    let mut chosen = ways.into_iter().filter(|(switch, _)| args.switch(switch)).map(|(_, how)| how);
    match (chosen.next(), chosen.next()) {
        (_, Some(_)) => {
            Err(Failure::Usage("Choose one of `--add-new-only`, `--read-again` and `--replace`.".into()))
        }
        (how, None) => Ok(how),
    }
}

/// One request a thousand cards, the most an add takes.
fn add(args: &Args, input: &mut Input, deck: &str) -> Result<Vec<Request>, Failure> {
    let card_kind = args.flag("kind").map(kind).transpose()?;
    let cards = if let Some(file) = args.flag("file") {
        if ["front", "back", "extra", "tags"].iter().any(|f| args.flag(f).is_some()) {
            return Err(Failure::Usage(
                "`--file` brings its own fields; leave out `--front` and the rest.".into(),
            ));
        }
        let format = match args.flag("format") {
            Some(name) => Some(Format::named(name).ok_or_else(|| {
                Failure::Usage(format!("`--format` is md, csv, tsv or json, not `{name}`."))
            })?),
            None => Format::of(file),
        };
        let bytes = if file == "-" {
            input.bytes()?
        } else {
            std::fs::read(file).map_err(|e| ApiError::BadInput(format!("`{file}` can't be read: {e}.")))?
        };
        let format = match (format, file) {
            (Some(format), _) => format,
            (None, "-") => Format::guessed(&bytes),
            (None, _) => {
                return Err(Failure::Usage(format!(
                    "Kata reads .md, .csv, .tsv and .json cards; name `{file}`'s with `--format`."
                )));
            }
        };
        if card_kind.is_some() && matches!(format, Format::Json | Format::Notes) {
            return Err(Failure::Usage(
                "`--kind` is for a sheet's rows; each card in JSON or Markdown says its own.".into(),
            ));
        }
        let (cards, skipped) = cards::read(&bytes, format, card_kind.unwrap_or(CardKind::Basic))?;
        if skipped > 0 {
            eprintln!("{skipped} left out: rows or paragraphs with no card in them.");
        }
        cards
    } else {
        let front = input.flag(args, "front")?.ok_or_else(|| {
            Failure::Usage("`kata add` needs `--front` (and usually `--back`), or `--file`.".into())
        })?;
        vec![CardInput {
            kind: card_kind.unwrap_or(CardKind::Basic),
            front,
            back: input.flag(args, "back")?.unwrap_or_default(),
            extra: input.flag(args, "extra")?.unwrap_or_default(),
            choices: Vec::new(),
            tags: input.flag(args, "tags")?.as_deref().map_or_else(Vec::new, tags),
        }]
    };
    batches(deck, cards)
}

/// Adds of at most [`MAX_CARDS`] cards each, and each small enough for
/// one request: a thousand long cards would be past what Kata takes.
fn batches(deck: &str, cards: Vec<CardInput>) -> Result<Vec<Request>, Failure> {
    // Room for the deck's name and the rest of the request around the cards.
    // Written out, each byte of the name may take up to six.
    let room = (kata_api::server::Limits::DEFAULT.body_bytes - 64 * 1024)
        .checked_sub(deck.len().saturating_mul(6))
        .filter(|room| *room > 0)
        .ok_or_else(|| Failure::Usage("The deck's name is too long to send.".into()))?;
    let mut sent = Vec::new();
    let (mut batch, mut size) = (Vec::new(), 0);
    for card in cards {
        // As sent: JSON, a comma between cards.
        let bytes = serde_json::to_string(&card).map_or(0, |json| json.len()) + 1;
        if !batch.is_empty() && (batch.len() == MAX_CARDS || size + bytes > room) {
            sent.push(std::mem::take(&mut batch));
            size = 0;
        }
        size += bytes;
        batch.push(card);
    }
    if !batch.is_empty() {
        sent.push(batch);
    }
    Ok(sent
        .into_iter()
        .map(|cards| Request::AddCards { deck: deck.to_owned(), cards, draft: None })
        .collect())
}

fn edit(args: &Args, input: &mut Input) -> Result<CardEdit, Failure> {
    let edit = CardEdit {
        deck: input.flag(args, "deck")?,
        kind: args.flag("kind").map(kind).transpose()?,
        front: input.flag(args, "front")?,
        back: input.flag(args, "back")?,
        extra: input.flag(args, "extra")?,
        choices: None,
        nice: None,
        tags: input.flag(args, "tags")?.as_deref().map(tags),
    };
    if edit == CardEdit::default() {
        return Err(Failure::Usage(
            "`kata edit` needs something to change: `--front`, `--back` and so on.".into(),
        ));
    }
    Ok(edit)
}

/// Runs `requests` in order, stopping at the first refusal, and lets go of
/// `backend`: the text to print, and how it went. The answers so far are
/// in the text either way, so cards already added are named.
pub fn run(backend: Box<dyn Backend>, requests: Vec<Request>, json: bool) -> (String, Result<(), Failure>) {
    let mut answers = Vec::new();
    let mut refused = None;
    for request in requests {
        match backend.call(&Caller::Cli, request) {
            Ok(answer) => answers.push(answer),
            Err(e) => {
                refused = Some(e);
                break;
            }
        }
    }
    // Let go of the library before anything is printed: a reader that's
    // slow to take the output (a pager, a full pipe) mustn't keep Kata
    // waiting to open it.
    drop(backend);
    let answer = match answers.len() {
        1 => answers.pop(),
        0 => None,
        // Several adds: their ids as one list.
        _ => Some(Response::Ids(
            answers
                .into_iter()
                .flat_map(|a| if let Response::Ids(ids) = a { ids } else { Vec::new() })
                .collect(),
        )),
    };
    let text = answer.map_or_else(String::new, |answer| {
        if json { serde_json::to_string_pretty(&answer).unwrap_or_default() } else { shown(&answer) }
    });
    (text, refused.map_or(Ok(()), |e| Err(Failure::Refused(e))))
}

/// An answer as lines to read.
fn shown(answer: &Response) -> String {
    let mut out = String::new();
    match answer {
        Response::Decks(decks) => {
            for d in decks {
                let _ = writeln!(out, "{}  ({}, {} due)", d.path, counted(d.cards, "card"), d.due);
            }
        }
        Response::Ids(ids) => out = ids.join("\n"),
        Response::Page { cards, after, left } => {
            for c in cards {
                let draft = if c.draft { "  (draft)" } else { "" };
                let _ = writeln!(out, "{}  {}  {}{draft}", c.id, c.deck_path, c.front);
            }
            if cards.is_empty() {
                out.push_str("No cards match.");
            }
            if let Some(after) = after {
                eprintln!("{left} more: add `--after {after}` for the next page.");
            }
        }
        Response::Card(card) => {
            let _ = writeln!(out, "Front: {}", card.front);
            let _ = writeln!(out, "Back: {}", card.back);
            if !card.extra.is_empty() {
                let _ = writeln!(out, "Extra: {}", card.extra);
            }
            let _ = writeln!(out, "Deck: {}", card.deck_path);
            if !card.tags.is_empty() {
                let _ = writeln!(out, "Tags: {}", card.tags.join(", "));
            }
            if card.suspended {
                out.push_str("Suspended\n");
            }
            if card.draft.is_some() {
                out.push_str("A draft, waiting in Drafts\n");
            }
            let _ = write!(out, "Id: {}", card.id);
        }
        Response::Imported(done) => {
            let _ = write!(out, "Added {}, updated {}", done.added, done.updated);
            if done.answers > 0 {
                let _ = write!(out, ", {} answers brought in", done.answers);
            }
            if done.skipped > 0 {
                let _ = write!(out, "; {} cards left out", done.skipped);
            }
            if done.media_not_kept > 0 {
                let _ = write!(out, "; {} images or sounds not kept", done.media_not_kept);
            }
            out.push('.');
        }
        Response::Done
        | Response::Edited { .. }
        | Response::Media { .. }
        | Response::Counts(_)
        | Response::Tags(_)
        | Response::Flags(_)
        | Response::ApiIds(_)
        | Response::Cards(_) => {}
    }
    out.trim_end().to_owned()
}

/// `n` and `thing`, plural unless there is one.
fn counted(n: u32, thing: &str) -> String {
    if n == 1 { format!("1 {thing}") } else { format!("{n} {thing}s") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(n: usize) -> CardInput {
        CardInput {
            kind: CardKind::Basic,
            front: format!("{n} {}", "x".repeat(250 * 1024)),
            back: String::new(),
            extra: String::new(),
            choices: Vec::new(),
            tags: Vec::new(),
        }
    }

    #[test]
    fn long_cards_are_sent_in_adds_kata_takes_whole_and_in_order() {
        let most = kata_api::server::Limits::DEFAULT.body_bytes;
        let cards: Vec<CardInput> = (0..300).map(long).collect();
        let Ok(sent) = batches("Biology", cards.clone()) else { panic!("refused") };
        assert!(sent.len() > 1);
        let mut again = Vec::new();
        for request in sent {
            let wire = serde_json::to_value(&request).unwrap();
            assert!(wire["params"].to_string().len() <= most, "within one request");
            let Request::AddCards { cards, .. } = request else { panic!() };
            again.extend(cards);
        }
        assert_eq!(again, cards);
        let short = vec![CardInput { front: "Short".into(), ..long(0) }; MAX_CARDS + 1];
        assert_eq!(
            batches("Biology", short).map(|sent| sent.len()).ok(),
            Some(2),
            "and at most a thousand at once"
        );
    }

    #[test]
    fn a_deck_name_too_long_to_send_is_refused_not_a_crash() {
        let deck = "D".repeat(kata_api::server::Limits::DEFAULT.body_bytes / 6 + 1);
        assert!(matches!(batches(&deck, vec![long(0)]), Err(Failure::Usage(_))));
    }
}
