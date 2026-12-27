// SPDX-License-Identifier: AGPL-3.0-or-later
//! `kata mcp`: Kata's MCP server, which an assistant starts and talks to
//! over standard input and output, one JSON-RPC message a line. Standard
//! output carries messages only; the session ends with its input.
//!
//! Both of MCP's styles are answered: a session opened with `initialize`
//! (2025-11-25 and the versions before it), and requests that each carry
//! their version and client in `_meta` (2026-07-28, found by
//! `server/discover`). Each tool call reaches the library afresh (decision
//! 136), so a session started with Kata closed lets go of the library once
//! Kata opens.

use std::io::{self, BufRead, Write};
use std::path::Path;

use kata_api::{ApiError, Caller, CardEdit, CardInput, DeckLine, DraftFrom, Request, Response};
use kata_core::model::CardKind;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::reach;

/// The newest version of the `initialize` style, answered to any version
/// it doesn't know.
const LATEST_OPENED: &str = "2025-11-25";
const OPENED_VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", LATEST_OPENED];
const MODERN: &str = "2026-07-28";
const SUPPORTED: [&str; 2] = [MODERN, LATEST_OPENED];

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";

/// The most a result's text holds, in characters.
const RESULT_CHARS: usize = 20_000;
/// The most cards one `add_cards` takes.
const MOST_CARDS: usize = 500;
/// Cards asked for a page of `find_cards`, before it shrinks to fit.
const PAGE: u32 = 100;
/// The most a line in may hold: a call with 500 cards of the largest
/// fields, and room besides.
const LINE_BYTES: u64 = 160 * 1024 * 1024;

const PARSE_ERROR: i64 = -32_700;
const INVALID_REQUEST: i64 = -32_600;
const NO_METHOD: i64 = -32_601;
const BAD_PARAMS: i64 = -32_602;
const UNSUPPORTED_VERSION: i64 = -32_022;

const NO_NAME: &str = "an assistant";

const INSTRUCTIONS: &str = "Kata is a flashcard app. Cards you add arrive in Kata's Drafts, and \
changes you make to a card arrive as suggestions (a card still in Drafts is changed itself), for \
the person to keep or discard, unless they have chosen to let them go straight in; each result \
says which happened. Fields are \
Markdown. Pass `source` (a document's title or path) and `passage` (the text a card came from) so \
the person can check each card against it. Kata's search: words, \"quoted phrases\", deck:Name \
(decks inside it too), front:, back:, tag:, is:new, is:due, is:suspended, and - before any of them.";

/// A refusal of the request itself, as JSON-RPC sends it.
struct Fault {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl Fault {
    fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }
}

/// What the session knows: the name `initialize` gave.
#[derive(Default)]
struct Session {
    name: Option<String>,
}

/// Answers messages until the input ends.
///
/// # Errors
/// When standard output can't be written: the client has gone.
pub fn serve(folder: &Path) -> io::Result<()> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut out = io::stdout().lock();
    let mut session = Session::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = io::Read::take(&mut input, LINE_BYTES).read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        if !line.ends_with(b"\n") && read as u64 == LINE_BYTES {
            // Too long to be a message: skip the rest of it, keeping none.
            skip_line(&mut input)?;
            send(&mut out, &failure(&Value::Null, &Fault::new(INVALID_REQUEST, "The message is too long.")))?;
            continue;
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        if let Some(reply) = answer(&mut session, folder, &line) {
            send(&mut out, &reply)?;
        }
    }
}

/// Reads past the next newline (or to the end) without keeping what it reads.
fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            return Ok(());
        }
        if let Some(at) = buf.iter().position(|&b| b == b'\n') {
            input.consume(at + 1);
            return Ok(());
        }
        let n = buf.len();
        input.consume(n);
    }
}

fn send(out: &mut impl Write, message: &Value) -> io::Result<()> {
    writeln!(out, "{message}")?;
    out.flush()
}

fn failure(id: &Value, fault: &Fault) -> Value {
    let mut error = json!({"code": fault.code, "message": fault.message});
    if let Some(data) = &fault.data {
        error["data"] = data.clone();
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

/// The reply to one line; none for a notification.
fn answer(session: &mut Session, folder: &Path, line: &[u8]) -> Option<Value> {
    let Ok(message) = serde_json::from_slice::<Value>(line) else {
        return Some(failure(&Value::Null, &Fault::new(PARSE_ERROR, "That isn't JSON.")));
    };
    let Some(message) = message.as_object() else {
        return Some(failure(&Value::Null, &Fault::new(INVALID_REQUEST, "A message is one JSON object.")));
    };
    let id = message.get("id")?.clone();
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // An answer to a request Kata never sends.
        return None;
    };
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    Some(match handle(session, folder, method, &params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(fault) => failure(&id, &fault),
    })
}

fn handle(session: &mut Session, folder: &Path, method: &str, params: &Value) -> Result<Value, Fault> {
    let meta = params.get("_meta").and_then(Value::as_object);
    let modern = meta.and_then(|m| m.get(META_VERSION)).map(|v| v.as_str().unwrap_or_default());
    if let Some(version) = modern
        && version != MODERN
    {
        return Err(Fault {
            code: UNSUPPORTED_VERSION,
            message: "Unsupported protocol version".into(),
            data: Some(json!({"supported": SUPPORTED, "requested": version})),
        });
    }
    let mut result = match method {
        "initialize" => Ok(initialize(session, params)),
        "server/discover" => Ok(json!({
            "supportedVersions": SUPPORTED,
            "capabilities": {"tools": {}},
            "instructions": INSTRUCTIONS,
            "_meta": {"io.modelcontextprotocol/serverInfo": server_info()},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = meta
                .and_then(|m| m.get(META_CLIENT))
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
                .map(String::from)
                .or_else(|| session.name.clone());
            call(folder, name, params)
        }
        other => Err(Fault::new(NO_METHOD, format!("Kata's MCP server has no `{other}`."))),
    }?;
    if modern.is_some()
        && let Some(object) = result.as_object_mut()
    {
        object.insert("resultType".into(), json!("complete"));
    }
    Ok(result)
}

fn server_info() -> Value {
    json!({"name": "kata", "title": "Kata", "version": env!("CARGO_PKG_VERSION")})
}

fn initialize(session: &mut Session, params: &Value) -> Value {
    session.name = params.pointer("/clientInfo/name").and_then(Value::as_str).map(String::from);
    let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
    let version = if OPENED_VERSIONS.contains(&asked) { asked } else { LATEST_OPENED };
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": server_info(),
        "instructions": INSTRUCTIONS,
    })
}

/// A JSON Schema for a string, described.
fn text(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn tool(
    name: &str,
    title: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    reads: bool,
) -> Value {
    let mut schema = json!({"type": "object", "required": required, "additionalProperties": false});
    schema["properties"] = properties;
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": {"title": title, "readOnlyHint": reads, "destructiveHint": false, "idempotentHint": reads, "openWorldHint": false},
    })
}

fn tools() -> Vec<Value> {
    let source = text("The document the cards come from: its title or path, at most 300 characters.");
    let passage = text("The passage they come from, at most 4,000 characters, shown beside each draft.");
    let tags =
        json!({"type": "array", "items": {"type": "string"}, "description": "Tags, `::` between levels."});
    let card = json!({
        "type": "object",
        "properties": {
            "front": text("The question, in Markdown. A cloze card's text, with {{c1::hidden}} parts. A picture card's question, then its picture (one Kata keeps, from read_card) alone on a line as ![name](media/file.png), then a box for each part asked, a line each: {{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:name=Nucleus:oi=1}}, in parts of the picture's width and height."),
            "back": text("The answer, in Markdown."),
            "extra": text("More, shown after the answer."),
            "kind": {"type": "string", "enum": ["basic", "reversed", "cloze", "typed", "picture"], "description": "Basic unless set."},
            "tags": tags,
        },
        "required": ["front"],
        "additionalProperties": false,
    });
    vec![
        tool(
            "list_decks",
            "List decks",
            "Every deck: its path (`A::B` is B inside A), id, cards and cards due. A long list comes a page at a time: `left` says how many more; pass `after` back for them.",
            json!({"after": text("From the page before, for the next.")}),
            &[],
            true,
        ),
        tool(
            "find_cards",
            "Find cards",
            "Cards matching Kata's search, a page at a time: each card's id, deck, kind, front's first line and state. `left` says how many more; pass `after` back for them.",
            json!({"query": text("Kata's search; empty finds every card. Example: deck:Biology tag:cell -is:suspended"), "after": text("From the page before, for the next.")}),
            &["query"],
            true,
        ),
        tool(
            "read_card",
            "Read a card",
            "One card in full, by its id from find_cards.",
            json!({"id": text("The card's id.")}),
            &["id"],
            true,
        ),
        tool(
            "add_cards",
            "Add cards",
            "Adds up to 500 cards to a deck. Unless the person lets them go straight in, they arrive in Kata's Drafts for the person to keep, beside the source and passage given; the result says which.",
            json!({"deck": text("The deck's path, as list_decks gives it."), "cards": {"type": "array", "items": card, "maxItems": MOST_CARDS}, "source": source, "passage": passage}),
            &["deck", "cards"],
            false,
        ),
        tool(
            "edit_card",
            "Suggest a change",
            "Changes a card's front, back, extra or tags. Unless the person lets changes go straight in, it waits in Kata's Drafts as a suggestion and the card is unchanged until they keep it; a card still in Drafts is changed itself and keeps waiting. The result says which.",
            json!({"id": text("The card's id."), "front": text("A new front."), "back": text("A new back."), "extra": text("A new extra."), "tags": tags, "source": source, "passage": passage}),
            &["id"],
            false,
        ),
        tool(
            "create_deck",
            "Create a deck",
            "Makes a deck, and any deck above it that's missing. `A::B` puts B inside A.",
            json!({"path": text("The deck's path.")}),
            &["path"],
            false,
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArguments {
    #[serde(default)]
    after: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindArguments {
    query: String,
    #[serde(default)]
    after: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdArguments {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathArguments {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewCardArguments {
    front: String,
    #[serde(default)]
    back: String,
    #[serde(default)]
    extra: String,
    #[serde(default)]
    kind: Option<CardKind>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddArguments {
    deck: String,
    cards: Vec<NewCardArguments>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    passage: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArguments {
    id: String,
    #[serde(default)]
    front: Option<String>,
    #[serde(default)]
    back: Option<String>,
    #[serde(default)]
    extra: Option<String>,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    passage: Option<String>,
}

fn arguments<T: for<'a> Deserialize<'a>>(tool: &str, value: &Value) -> Result<T, Fault> {
    T::deserialize(value)
        .map_err(|e| Fault::new(BAD_PARAMS, format!("{tool}'s arguments don't fit its schema: {e}.")))
}

fn from(source: Option<String>, passage: Option<String>) -> DraftFrom {
    DraftFrom { source, passage }
}

/// A tool's result: its text, and whether Kata refused.
fn result(text: String, refused: bool) -> Value {
    json!({"content": [{"type": "text", "text": Value::String(text)}], "isError": refused})
}

fn call(folder: &Path, name: Option<String>, params: &Value) -> Result<Value, Fault> {
    let tool = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let given = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let caller =
        Caller::Assistant { name: name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| NO_NAME.into()) };
    let request = match tool {
        "list_decks" => {
            let ListArguments { after } = arguments(tool, &given)?;
            return Ok(match list_decks(folder, &caller, after.as_deref()) {
                Ok(text) => result(text, false),
                Err(e) => result(e.to_string(), true),
            });
        }
        "find_cards" => {
            let FindArguments { query, after } = arguments(tool, &given)?;
            return Ok(match find(folder, &caller, &query, after.as_deref()) {
                Ok(text) => result(text, false),
                Err(e) => result(e.to_string(), true),
            });
        }
        "read_card" => Request::Card { id: arguments::<IdArguments>(tool, &given)?.id },
        "create_deck" => Request::CreateDeck { path: arguments::<PathArguments>(tool, &given)?.path },
        "add_cards" => {
            let AddArguments { deck, cards, source, passage } = arguments(tool, &given)?;
            if cards.len() > MOST_CARDS {
                return Ok(result(
                    format!(
                        "{} cards is more than one call takes: at most {MOST_CARDS}. Send them in calls of {MOST_CARDS} or fewer.",
                        cards.len()
                    ),
                    true,
                ));
            }
            let cards = cards
                .into_iter()
                .map(|c| CardInput {
                    kind: c.kind.unwrap_or(CardKind::Basic),
                    front: c.front,
                    back: c.back,
                    extra: c.extra,
                    choices: Vec::new(),
                    tags: c.tags,
                })
                .collect();
            Request::AddCards { deck, cards, draft: Some(from(source, passage)) }
        }
        "edit_card" => {
            let EditArguments { id, front, back, extra, tags, source, passage } = arguments(tool, &given)?;
            let edit = CardEdit { front, back, extra, tags, ..CardEdit::default() };
            Request::EditCard { id, edit, suggest: Some(from(source, passage)) }
        }
        other => {
            return Err(Fault::new(
                BAD_PARAMS,
                format!("Kata has no tool `{other}`; tools/list names them."),
            ));
        }
    };
    let asked = request.clone();
    Ok(match ask(folder, &caller, request) {
        Ok(answer) => {
            let waits = waits(folder, &caller, &asked, &answer);
            result(shown(&asked, answer, waits), false)
        }
        Err(e) => result(e.to_string(), true),
    })
}

/// Where an add or an edit landed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Landed {
    /// Straight in: the person lets assistants' cards or changes do so.
    Straight,
    /// Waiting in Drafts, as a new card or a suggested change.
    Waits,
    /// An edit to a card that is itself still a draft: changed, and still
    /// waiting to be kept.
    DraftChanged,
}

/// For an add or an edit, where it landed (the person chooses, decision
/// 67); `None` for other tools, or when a new card couldn't be read back.
/// An edit's answer says where it went, so only an add reads the card.
fn waits(folder: &Path, caller: &Caller, asked: &Request, answer: &Response) -> Option<Landed> {
    match (asked, answer) {
        // A draft takes every change at once, and stays a draft. Otherwise
        // Kata says where it went: an edit to what the card already says
        // can wait as well, and an older suggestion can wait beside one
        // that went straight in.
        (Request::EditCard { .. }, Response::Edited { draft: true, .. }) => Some(Landed::DraftChanged),
        (Request::EditCard { .. }, Response::Edited { waits: true, .. }) => Some(Landed::Waits),
        (Request::EditCard { .. }, Response::Edited { waits: false, .. }) => Some(Landed::Straight),
        (Request::AddCards { .. }, Response::Ids(ids)) => {
            match ask(folder, caller, Request::Card { id: ids.first()?.clone() }).ok()? {
                Response::Card(card) if card.draft.is_some() => Some(Landed::Waits),
                Response::Card(_) => Some(Landed::Straight),
                _ => None,
            }
        }
        _ => None,
    }
}

fn ask(folder: &Path, caller: &Caller, request: Request) -> Result<Response, ApiError> {
    reach::backend(folder)?.call(caller, request)
}

/// An answer as the assistant reads it; `waits` says where an add or an
/// edit landed.
fn shown(asked: &Request, answer: Response, waits: Option<Landed>) -> String {
    let value = match (asked, answer) {
        (Request::AddCards { cards, .. }, Response::Ids(ids)) => {
            let cards = counted(cards.len());
            let note = match waits {
                Some(Landed::Waits | Landed::DraftChanged) => {
                    format!("{cards} added to Kata's Drafts, for the person to keep or discard.")
                }
                Some(Landed::Straight) => {
                    format!("{cards} added to the deck: the person lets assistants' cards go straight in.")
                }
                None => {
                    format!("{cards} added, to Kata's Drafts unless the person lets them go straight in.")
                }
            };
            json!({"ids": ids, "note": note})
        }
        (Request::EditCard { .. }, _) => json!({"note": match waits {
            Some(Landed::Waits) => "Suggested: the change waits in Kata's Drafts, and the card is unchanged until the person keeps it.",
            Some(Landed::DraftChanged) => "Changed the draft: it still waits in Kata's Drafts for the person to keep or discard.",
            Some(Landed::Straight) => "Changed: the person lets assistants' changes go straight in.",
            None => "Sent: read the card to see whether it changed or waits in Kata's Drafts.",
        }}),
        (Request::CreateDeck { path }, Response::Ids(ids)) => json!({"id": ids.first(), "path": path}),
        (Request::Card { .. }, Response::Card(card)) => {
            let mut card = serde_json::to_value(*card).unwrap_or_default();
            if let Some(object) = card.as_object_mut() {
                // The Markdown is what an assistant edits; the HTML repeats it.
                for html in ["frontHtml", "backHtml", "extraHtml"] {
                    object.remove(html);
                }
            }
            return fitted(card);
        }
        (_, answer) => serde_json::to_value(answer).unwrap_or_default(),
    };
    fitted(value)
}

fn counted(n: usize) -> String {
    if n == 1 { "1 card".into() } else { format!("{n} cards") }
}

/// `value` as JSON text of at most [`RESULT_CHARS`]: its longest texts
/// (a card's fields, a suggestion's, a passage, a choice) cut until it fits,
/// and said so. Nothing else is ever cut (a path or a tag cut short would
/// name something else). The JSON stays whole.
fn fitted(mut value: Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= RESULT_CHARS {
        return text;
    }
    // Room for the note saying what was cut.
    let room = RESULT_CHARS - 400;
    let mut cut: Vec<String> = Vec::new();
    loop {
        let text = value.to_string();
        if text.chars().count() <= room {
            break;
        }
        let Some(at) = longest_text(&value, String::new()).map(|(at, _)| at) else { break };
        let Some(Value::String(long)) = value.pointer_mut(&at) else { break };
        let chars = long.chars().count();
        if chars <= 40 {
            break;
        }
        *long = long.chars().take(chars / 2).collect();
        let name = at.trim_start_matches('/').replace('/', ".");
        if !cut.contains(&name) {
            cut.push(name);
        }
    }
    let note = format!("Kata cut {} to fit; the card itself is whole.", cut.join(", "));
    match value.as_object_mut() {
        Some(object) if !cut.is_empty() => {
            object.insert("shortened".into(), json!(note));
        }
        _ => {}
    }
    let text = value.to_string();
    if text.chars().count() <= RESULT_CHARS {
        text
    } else {
        // Too many short texts to cut: none of it, rather than broken JSON.
        json!({"shortened": "Kata's answer is too long to show; ask for less at a time."}).to_string()
    }
}

/// Where in `value` its longest text that may be cut is, as a JSON
/// pointer, and its length as written out (quotes and escapes count).
fn longest_text(value: &Value, at: String) -> Option<(String, usize)> {
    let step = |key: &str| format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
    match value {
        Value::String(text) if cuttable(&at) => Some((at, Value::String(text.clone()).to_string().len())),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| longest_text(item, step(&i.to_string())))
            .max_by_key(|(_, n)| *n),
        Value::Object(fields) => {
            fields.iter().filter_map(|(key, item)| longest_text(item, step(key))).max_by_key(|(_, n)| *n)
        }
        _ => None,
    }
}

/// Kata's decks, as [`deck_page`] gives them.
fn list_decks(folder: &Path, caller: &Caller, after: Option<&str>) -> Result<String, ApiError> {
    match reach::backend(folder)?.call(caller, Request::Decks)? {
        Response::Decks(decks) => deck_page(&decks, after),
        other => Ok(serde_json::to_string(&other).unwrap_or_default()),
    }
}

/// The decks after `after` (the id a page ended on), whole, as many as fit
/// one answer. A list that fits is the decks alone, as ever; a longer one
/// comes a page at a time, with `after` for the next and how many are `left`.
///
/// # Errors
/// `BadInput` when the deck a page ended on is gone.
fn deck_page(decks: &[DeckLine], after: Option<&str>) -> Result<String, ApiError> {
    let start = match after {
        None => 0,
        Some(id) => decks.iter().position(|d| d.id == id).map(|at| at + 1).ok_or_else(|| {
            ApiError::BadInput(
                "The deck that page ended on is gone; list the decks again from the start.".into(),
            )
        })?,
    };
    let rest = &decks[start..];
    if after.is_none() {
        let whole = serde_json::to_string(rest).unwrap_or_default();
        if whole.chars().count() <= RESULT_CHARS {
            return Ok(whole);
        }
    }
    // Room for the page's own keys around the decks.
    let room = RESULT_CHARS - 200;
    let (mut size, mut taken) = (0, 0);
    for deck in rest {
        let chars = serde_json::to_string(deck).map_or(0, |json| json.chars().count()) + 1;
        if taken > 0 && size + chars > room {
            break;
        }
        size += chars;
        taken += 1;
    }
    let page = &rest[..taken];
    let left = rest.len() - taken;
    let mut answer = json!({"decks": page});
    if let (Some(last), true) = (page.last(), left > 0) {
        answer["after"] = json!(last.id);
        answer["left"] = json!(left);
    }
    Ok(answer.to_string())
}

/// Whether the text at pointer `at` is a card's own words: its fields, a
/// suggestion's, a draft's passage, or one of its choices.
fn cuttable(at: &str) -> bool {
    let mut steps = at.rsplit('/');
    let (last, before) = (steps.next(), steps.next());
    matches!(last, Some("front" | "back" | "extra" | "passage")) || before == Some("choices")
}

/// A page of matches that fits: as many as fit of [`PAGE`], with `after`
/// and `left` for that many.
fn find(folder: &Path, caller: &Caller, query: &str, after: Option<&str>) -> Result<String, ApiError> {
    let backend = reach::backend(folder)?;
    let mut limit = PAGE;
    loop {
        let request =
            Request::Find { query: query.to_owned(), after: after.map(String::from), limit: Some(limit) };
        let answer = backend.call(caller, request)?;
        let Response::Page { cards, .. } = &answer else {
            return Ok(serde_json::to_string(&answer).unwrap_or_default());
        };
        let text = serde_json::to_string(&answer).unwrap_or_default();
        let length = text.chars().count();
        if length <= RESULT_CHARS || cards.len() <= 1 {
            return Ok(text.chars().take(RESULT_CHARS).collect());
        }
        // Each card's share of the text, and as many as fit in what's left.
        let room = RESULT_CHARS.saturating_sub(200);
        let fits = cards.len() * room / length;
        limit = u32::try_from(fits.clamp(1, cards.len() - 1)).unwrap_or(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a long card reads as: whole JSON within the budget, saying what was cut.
    fn read_back(value: &Value) -> Value {
        let text = fitted(value.clone());
        assert!(text.chars().count() <= RESULT_CHARS, "{}", text.chars().count());
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: not whole JSON"))
    }

    /// An edit's answer says where it went, so nothing is read back: with
    /// no library to read, each answer still lands.
    #[test]
    fn an_edit_lands_from_its_answer_alone() {
        let nowhere = tempfile::tempdir().unwrap();
        let caller = Caller::Assistant { name: "Test Assistant".into() };
        let asked = Request::EditCard { id: "c1".into(), edit: CardEdit::default(), suggest: None };
        let landed = |went: bool, draft: bool| {
            waits(nowhere.path(), &caller, &asked, &Response::Edited { waits: went, draft })
        };
        assert_eq!(landed(true, false), Some(Landed::Waits));
        assert_eq!(landed(false, false), Some(Landed::Straight));
        assert_eq!(landed(true, true), Some(Landed::DraftChanged));
        assert_eq!(landed(false, true), Some(Landed::DraftChanged));
    }

    #[test]
    fn a_long_suggestion_is_shortened_and_the_answer_stays_whole() {
        let card = json!({"id": "c1", "front": "Short", "suggestion": {"front": "s".repeat(30_000), "note": {"by": "A"}}});
        let shown = read_back(&card);
        assert_eq!(shown["front"], "Short", "what fits is left alone");
        assert!(shown["suggestion"]["front"].as_str().unwrap().len() < 30_000);
        assert!(shown["shortened"].as_str().unwrap().contains("suggestion.front"), "{shown}");
    }

    #[test]
    fn text_that_grows_when_written_out_still_fits() {
        let card = json!({"id": "c1", "front": "\"".repeat(9_000), "back": "\"".repeat(9_000)});
        let shown = read_back(&card);
        let said = shown["shortened"].as_str().unwrap();
        assert!(said.contains("front") && said.contains("back"), "{said}");
    }

    #[test]
    fn only_a_cards_own_text_is_ever_cut() {
        let tags: Vec<String> = (0..200).map(|i| format!("{i:03}{}", "t".repeat(57))).collect();
        let deck = format!("Medicine::{}", "d".repeat(5000));
        let card = json!({"id": "c1", "deck": deck, "front": "f".repeat(30_000), "tags": tags});
        let back = read_back(&card);
        assert_eq!(back["deck"], card["deck"], "a path is never cut");
        assert_eq!(back["tags"], card["tags"], "nor a tag");
        assert!(back["front"].as_str().unwrap().len() < 30_000);
    }

    #[test]
    fn a_long_deck_list_comes_whole_a_page_at_a_time() {
        let path = |i: usize| format!("Medicine::Cardiology::Arrhythmias and conduction::Deck {i:03}");
        let decks: Vec<DeckLine> = (0..400)
            .map(|i| DeckLine {
                id: format!("{i:032x}"),
                path: path(i),
                cards: 10,
                due: 2,
                api_id: i64::try_from(i).unwrap(),
            })
            .collect();
        let (mut seen, mut after, mut pages) = (Vec::new(), None::<String>, 0);
        loop {
            let Ok(text) = deck_page(&decks, after.as_deref()) else { panic!("refused") };
            assert!(text.chars().count() <= RESULT_CHARS);
            let page: Value = serde_json::from_str(&text).unwrap();
            for deck in page["decks"].as_array().unwrap() {
                seen.push(deck["path"].as_str().unwrap().to_owned());
            }
            pages += 1;
            match page.get("after").and_then(Value::as_str) {
                Some(next) => after = Some(next.to_owned()),
                None => break,
            }
        }
        assert!(pages > 1);
        assert_eq!(seen, (0..400).map(path).collect::<Vec<_>>());
        // A list that fits is as it always was: the decks alone.
        let few: Value = serde_json::from_str(&deck_page(&decks[..3], None).unwrap()).unwrap();
        assert_eq!(few, serde_json::to_value(&decks[..3]).unwrap());
    }

    #[test]
    fn a_short_answer_is_as_it_was() {
        let card = json!({"id": "c1", "front": "Short"});
        assert_eq!(fitted(card.clone()), card.to_string());
    }

    #[test]
    fn skipping_a_line_stops_after_its_newline() {
        let mut input = io::Cursor::new(format!("{}\nnext\n", "x".repeat(100_000)).into_bytes());
        skip_line(&mut input).unwrap();
        let mut rest = String::new();
        io::Read::read_to_string(&mut input, &mut rest).unwrap();
        assert_eq!(rest, "next\n");
    }

    #[test]
    fn a_card_too_long_is_cut_and_says_so() {
        let card = json!({"front": "a".repeat(30_000), "back": "b", "extra": ""});
        let text = fitted(card);
        assert!(text.chars().count() <= RESULT_CHARS);
        let value: Value = serde_json::from_str(&text).unwrap();
        assert!(value["shortened"].as_str().unwrap().contains("front"));
        assert_eq!(value["back"], "b");
    }

    #[test]
    fn every_tool_schema_is_an_object_with_its_required_fields_named() {
        for tool in tools() {
            let schema = &tool["inputSchema"];
            let properties = schema["properties"].as_object().unwrap();
            for name in schema["required"].as_array().unwrap() {
                assert!(properties.contains_key(name.as_str().unwrap()), "{tool}");
            }
        }
    }
}
