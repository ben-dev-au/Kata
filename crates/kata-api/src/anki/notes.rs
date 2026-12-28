// SPDX-License-Identifier: AGPL-3.0-or-later
//! Anki notes as Kata cards: the note types Kata has, fields from HTML to
//! Markdown (as an Anki import converts them), and AnkiConnect's checks
//! before adding: the deck, the note type, an empty first field, and
//! duplicates of the first field within the deck or the whole library.

use std::collections::{BTreeSet, HashMap, HashSet};

use kata_core::model::CardKind;
use kata_core::store::media::is_kept;
use kata_import::apply::link_images;
use kata_import::convert::occlusion::{self, Parts};
use kata_import::convert::{ConvertOptions, language_from_deck, to_markdown_after};
use kata_render::Picture;
use serde_json::{Value, json};

use super::envelope::Ctx;
use super::ids::number;
use crate::checks::{CardEdit, CardInput};
use crate::request::{CardView, Request, Response};
use crate::tree::parts;

/// A note type: its name, its fields in order, and the kind it makes.
type Model = (&'static str, &'static [&'static str], CardKind);

/// The note types Kata has.
pub(super) const MODELS: [Model; 4] = [
    ("Basic", &["Front", "Back"], CardKind::Basic),
    ("Basic (and reversed card)", &["Front", "Back"], CardKind::Reversed),
    ("Cloze", &["Text", "Back Extra"], CardKind::Cloze),
    ("Image Occlusion", &["Occlusion", "Image", "Header", "Back Extra", "Comments"], CardKind::Picture),
];

pub(super) const DUPLICATE: &str = "cannot create note because it is a duplicate";
pub(super) const EMPTY: &str = "cannot create note because it is empty";
const SHAPES: &str = "the Occlusion field needs shapes Kata can read, as Anki writes them, and nothing else";
const ONE_PICTURE: &str = "the Image field needs one picture, and nothing else";

/// The note type named `name`, as its fields and kind.
pub(super) fn model(name: &str) -> Result<(&'static [&'static str], CardKind), String> {
    MODELS.iter().find(|(n, ..)| *n == name).map(|&(_, fields, kind)| (fields, kind)).ok_or_else(|| {
        let shown: String = name.chars().take(120).collect();
        format!("model was not found: {shown}")
    })
}

/// The note type a card shows as, and its fields' HTML in order.
pub(super) fn shown_as(card: &CardView) -> (&'static str, Vec<(&'static str, String)>) {
    let kind = match card.kind {
        kind @ (CardKind::Cloze | CardKind::Reversed | CardKind::Picture) => kind,
        _ => CardKind::Basic,
    };
    let (name, fields, _) = MODELS.into_iter().find(|(.., k)| *k == kind).unwrap_or(MODELS[0]);
    let html = |field: &str| match field {
        "Front" | "Text" => card.front_html.clone(),
        "Back" => card.back_html.clone(),
        "Back Extra" => card.extra_html.clone(),
        "Occlusion" => {
            let boxes = Parts::read(&card.front).boxes;
            boxes.iter().map(|b| escaped(b)).collect::<Vec<_>>().join("<br>")
        }
        "Image" => Picture::read(&card.front).image.map_or_else(String::new, |image| {
            let alt = if image.alt.is_empty() {
                String::new()
            } else {
                format!(" alt=\"{}\"", escaped(&image.alt))
            };
            format!("<img src=\"{}\"{alt}>", escaped(image.src))
        }),
        // The question, which is drawn above the picture.
        "Header" => {
            let question = card.front_html.rsplit_once("<div class=\"kata-picture\">");
            question.map_or(card.front_html.as_str(), |(question, _)| question).to_owned()
        }
        _ => String::new(),
    };
    (name, fields.iter().map(|&field| (field, html(field).trim_end().to_owned())).collect())
}

/// `text` as HTML that reads back as it.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// What the note's fields sent change of the card, as Markdown; fields not
/// sent are left, and so is one sent as the card shows it: read back from
/// that, its Markdown could be other than what was written.
pub(super) fn edit(ctx: &Ctx<'_>, card: &CardView, sent: &Value) -> Result<CardEdit, String> {
    let (_, shown) = shown_as(card);
    let as_shown =
        |name: &str, html: &str| shown.iter().any(|(field, now)| *field == name && now == html.trim_end());
    let html = |name: &str| sent.get(name).and_then(Value::as_str).filter(|html| !as_shown(name, html));
    let to = |name: &str| html(name).map(|html| markdown(ctx, html, &card.deck_path)).transpose();
    if card.kind == CardKind::Picture {
        let mut parts = Parts::read(&card.front);
        if let Some(shapes) = html("Occlusion") {
            parts.boxes = occlusion::boxes(shapes).ok_or(SHAPES)?;
        }
        if let Some(picture) = to("Image")? {
            parts.picture = one_picture(picture)?;
        }
        if let Some(question) = to("Header")? {
            parts.question = question;
        }
        let changed = ["Occlusion", "Image", "Header"].iter().any(|name| html(name).is_some());
        let front = changed.then(|| parts.front());
        return Ok(CardEdit { front, extra: to("Back Extra")?, ..CardEdit::default() });
    }
    Ok(if card.kind == CardKind::Cloze {
        CardEdit { front: to("Text")?, extra: to("Back Extra")?, ..CardEdit::default() }
    } else {
        CardEdit { front: to("Front")?, back: to("Back")?, ..CardEdit::default() }
    })
}

fn one_picture(markdown: String) -> Result<String, String> {
    if occlusion::is_picture(&markdown) { Ok(markdown) } else { Err(ONE_PICTURE.into()) }
}

/// A new note's front, back and extra, from its fields' HTML.
fn sides(
    ctx: &Ctx<'_>,
    kind: CardKind,
    fields: &HashMap<String, String>,
    deck: &str,
) -> Result<[String; 3], String> {
    let html = |name: &str| fields.get(name).map_or("", String::as_str);
    let to = |name: &str| markdown(ctx, html(name), deck);
    let sides = match kind {
        CardKind::Cloze => [to("Text")?, String::new(), to("Back Extra")?],
        CardKind::Picture => {
            if html("Occlusion").trim().is_empty() {
                return Err(EMPTY.into());
            }
            let boxes = occlusion::boxes(html("Occlusion")).ok_or(SHAPES)?;
            let parts = Parts { question: to("Header")?, picture: one_picture(to("Image")?)?, boxes };
            [parts.front(), String::new(), to("Back Extra")?]
        }
        _ => [to("Front")?, to("Back")?, String::new()],
    };
    if sides[0].is_empty() || (kind == CardKind::Cloze && !sides[0].contains("{{c")) {
        return Err(EMPTY.into());
    }
    Ok(sides)
}

/// Where a note's duplicates are looked for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Scope {
    /// `None` for the whole library.
    deck: Option<String>,
    children: bool,
}

impl Scope {
    /// Whether a card in the deck whose `deck_key` is `key` is one this
    /// scope looks at.
    fn holds(&self, key: &str) -> bool {
        let Some(deck) = &self.deck else { return true };
        let deck = deck_key(deck);
        key == deck || (self.children && key.strip_prefix(&deck).is_some_and(|rest| rest.starts_with("::")))
    }
}

/// A deck's path as the door matches it: its parts, each ignoring case
/// (each on its own, so a part's last letter lowercases as a last letter).
pub(super) fn deck_key(path: &str) -> String {
    parts(path).iter().map(|part| part.to_lowercase()).collect::<Vec<_>>().join("::")
}

/// A note made ready to add: its deck's path, the card, and the checks.
pub(super) struct Ready {
    deck: String,
    card: CardInput,
    scope: Scope,
    check: bool,
}

/// The decks as they stand, by path ignoring case.
pub(super) struct Decks(HashMap<String, (String, String)>);

impl Decks {
    pub(super) fn read(ctx: &Ctx<'_>) -> Result<Self, String> {
        let Response::Decks(lines) = ctx.call(Request::Decks)? else {
            return Err("Kata gave an answer it shouldn't have.".into());
        };
        // Two decks can share a path; the first, in tree order, is the one
        // cards are added to and moved into, so it is the one named.
        let mut decks = HashMap::new();
        for d in lines {
            decks.entry(deck_key(&d.path)).or_insert((d.path, d.id));
        }
        Ok(Self(decks))
    }

    /// The deck's path as Kata writes it, and its id.
    pub(super) fn get(&self, path: &str) -> Option<&(String, String)> {
        self.0.get(&deck_key(path))
    }
}

/// A field's text, whether sent as text, a number, or not at all.
fn field<'a>(fields: &'a Value, name: &str) -> &'a str {
    fields.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// Converts a field's HTML as an import does, storing images written into
/// it and pointing named ones at those stored under that name.
pub(super) fn markdown(ctx: &Ctx<'_>, html: &str, deck: &str) -> Result<String, String> {
    let names = ctx.door.names().links.clone();
    let known: BTreeSet<String> = names.keys().cloned().collect();
    let deck_parts: Vec<String> = parts(deck).into_iter().map(str::to_owned).collect();
    let options =
        ConvertOptions { media: &known, code_field: false, language_hint: language_from_deck(&deck_parts) };
    let mut inline = Vec::new();
    let (mut markdown, _) = to_markdown_after(html, &options, &mut inline);
    let mut stored = Vec::with_capacity(inline.len());
    for bytes in inline {
        stored.push(if is_kept(&bytes) {
            match ctx.call(Request::AddMedia { name: "inline".into(), bytes })? {
                Response::Media { link } => Some(link),
                _ => None,
            }
        } else {
            None
        });
    }
    link_images(&mut markdown, &names, &stored);
    Ok(markdown.trim().to_owned())
}

/// Images a note lists to add (`picture`), each appended to its fields.
fn with_pictures(ctx: &Ctx<'_>, note: &Value, fields: &mut HashMap<String, String>) -> Result<(), String> {
    for picture in note.get("picture").and_then(Value::as_array).into_iter().flatten() {
        let stored = super::media::store(ctx, picture)?;
        let name = stored.as_str().unwrap_or_default();
        for target in picture.get("fields").and_then(Value::as_array).into_iter().flatten() {
            if let Some(target) = target.as_str()
                && let Some(html) = fields.get_mut(target)
            {
                html.push_str("<img src=\"");
                html.push_str(&name.replace('"', "&quot;"));
                html.push_str("\">");
            }
        }
    }
    Ok(())
}

/// `note` made ready, or why AnkiConnect would refuse it.
pub(super) fn ready(ctx: &Ctx<'_>, decks: &Decks, note: &Value) -> Result<Ready, String> {
    let (names, kind) = model(note.get("modelName").and_then(Value::as_str).unwrap_or_default())?;
    let deck = note.get("deckName").and_then(Value::as_str).unwrap_or_default();
    let (deck, _) = decks.get(deck).ok_or_else(|| {
        let shown: String = deck.chars().take(120).collect();
        format!("deck was not found: {shown}")
    })?;
    let sent = note.get("fields").cloned().unwrap_or_else(|| json!({}));
    let mut html: HashMap<String, String> =
        names.iter().map(|&n| (n.to_owned(), field(&sent, n).to_owned())).collect();
    with_pictures(ctx, note, &mut html)?;
    let [front, back, extra] = sides(ctx, kind, &html, deck)?;
    let tags = match note.get("tags") {
        Some(Value::Array(tags)) => tags.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Some(Value::String(tags)) => tags.split_whitespace().map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let options = note.get("options").cloned().unwrap_or_else(|| json!({}));
    let scope_options = options.get("duplicateScopeOptions").cloned().unwrap_or_else(|| json!({}));
    let in_deck = options.get("duplicateScope").and_then(Value::as_str) == Some("deck");
    // Spelt as Kata does, so scopes named differently but meaning one deck
    // are checked as one. A scope naming no deck holds no duplicate, as in
    // AnkiConnect.
    let scope_named = scope_options.get("deckName").and_then(Value::as_str);
    let scope_deck =
        scope_named.map_or(Some(deck.clone()), |given| decks.get(given).map(|(path, _)| path.clone()));
    let nowhere = in_deck && scope_deck.is_none();
    let scope_deck = scope_deck.unwrap_or_default();
    let scope = Scope {
        deck: in_deck.then_some(scope_deck),
        // Across the whole library, children mean nothing (as in the core).
        children: in_deck && scope_options.get("checkChildren").and_then(Value::as_bool).unwrap_or(false),
    };
    let check = !nowhere && !options.get("allowDuplicate").and_then(Value::as_bool).unwrap_or(false);
    let card = CardInput { kind, front, back, extra, choices: Vec::new(), tags };
    // Checked here, before any note is written, so a batch is all or none.
    crate::checks::check(&card).map_err(|e| crate::ApiError::from(e).to_string())?;
    if let Some(why) = crate::checks::unasked(card.kind, &card.front, None) {
        return Err(why);
    }
    if let Some(tag) = crate::checks::bad_tag(&card.tags) {
        return Err(format!(
            "a tag is one word of at most 120 characters: `{}` isn't",
            crate::ops::shown(tag)
        ));
    }
    Ok(Ready { deck: deck.clone(), card, scope, check })
}

/// Whether notes in one request are checked against each other as well as
/// the library: adding them is, asking about them (as Yomitan does, often
/// listing one word several times) isn't, as in AnkiConnect.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Among {
    Library,
    LibraryAndEachOther,
}

/// Each note's answer to "may it be added?": `Ok` or why not. Duplicates
/// are looked for once per scope.
pub(super) fn checked(
    ctx: &Ctx<'_>,
    notes: &[Value],
    among: Among,
) -> Result<Vec<Result<Ready, String>>, String> {
    let decks = Decks::read(ctx)?;
    let mut out: Vec<Result<Ready, String>> = notes.iter().map(|note| ready(ctx, &decks, note)).collect();
    let mut scopes: HashMap<Scope, Vec<usize>> = HashMap::new();
    for (i, note) in out.iter().enumerate() {
        if let Ok(note) = note
            && note.check
        {
            scopes.entry(note.scope.clone()).or_default().push(i);
        }
    }
    for (scope, at) in scopes {
        let fronts: Vec<String> =
            at.iter().filter_map(|&i| out[i].as_ref().ok()).map(|n| n.card.front.clone()).collect();
        let Response::Flags(taken) =
            ctx.call(Request::Duplicates { fronts, deck: scope.deck, children: scope.children })?
        else {
            return Err("Kata gave an answer it shouldn't have.".into());
        };
        for (&i, taken) in at.iter().zip(taken) {
            if taken {
                out[i] = Err(DUPLICATE.into());
            }
        }
    }
    if among == Among::LibraryAndEachOther {
        // Added in turn, so each note sees those before it that its scope
        // holds, whatever scope they were checked in.
        // Each front's earlier decks, by `deck_key`.
        let mut earlier: HashMap<String, HashSet<String>> = HashMap::new();
        for slot in &mut out {
            let Ok(note) = slot else { continue };
            if note.check
                && let Some(decks) = earlier.get(&note.card.front)
            {
                let seen = match &note.scope.deck {
                    None => !decks.is_empty(),
                    Some(deck) if !note.scope.children => decks.contains(&deck_key(deck)),
                    Some(_) => decks.iter().any(|d| note.scope.holds(d)),
                };
                if seen {
                    *slot = Err(DUPLICATE.into());
                    continue;
                }
            }
            earlier.entry(note.card.front.clone()).or_default().insert(deck_key(&note.deck));
        }
    }
    Ok(out)
}

/// Adds the notes, all or none, giving each one's number.
pub(super) fn add(ctx: &Ctx<'_>, notes: &[Value]) -> Result<Vec<i64>, String> {
    if notes.len() > crate::MAX_CARDS {
        return Err(format!("at most {} notes in one addNotes; send the rest in another", crate::MAX_CARDS));
    }
    let _turn = ctx.door.adding.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let checked = checked(ctx, notes, Among::LibraryAndEachOther)?;
    let refused: Vec<&str> = checked.iter().filter_map(|n| n.as_ref().err()).map(String::as_str).collect();
    if !refused.is_empty() {
        return Err(refused.join("; "));
    }
    let ready: Vec<Ready> = checked.into_iter().filter_map(Result::ok).collect();
    let mut ids = vec![0; ready.len()];
    // One add for each deck, in the order the notes came.
    let mut by_deck: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, note) in ready.iter().enumerate() {
        match by_deck.iter_mut().find(|(deck, _)| *deck == note.deck) {
            Some((_, at)) => at.push(i),
            None => by_deck.push((note.deck.clone(), vec![i])),
        }
    }
    let mut ready: Vec<Option<Ready>> = ready.into_iter().map(Some).collect();
    for (deck, at) in by_deck {
        let cards = at.iter().filter_map(|&i| ready[i].take()).map(|n| n.card).collect();
        let Response::Ids(made) = ctx.call(Request::AddCards { deck, cards, draft: None })? else {
            return Err("Kata gave an answer it shouldn't have.".into());
        };
        for (&i, id) in at.iter().zip(made) {
            ids[i] = number(&id).unwrap_or_default();
        }
    }
    Ok(ids)
}
