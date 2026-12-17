// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each AnkiConnect method Kata answers (decisions 65 and 137). Anything
//! else is `unsupported action`, which is how Yomitan finds its fallbacks.

use serde_json::{Map, Value, json};

use super::envelope::Ctx;
use super::ids::{card_ids, cards, number, numbers};
use super::notes::{self, Decks, MODELS};
use crate::checks::CardEdit;
use crate::request::{Request, Response};

/// AnkiConnect's version, which tools check.
const VERSION: i64 = 6;

pub(super) fn run(ctx: &Ctx<'_>, action: &str, params: &Value) -> Result<Value, String> {
    match action {
        "version" => Ok(json!(VERSION)),
        "requestPermission" => {
            Ok(json!({ "permission": "granted", "requireApikey": !ctx.listed, "version": VERSION }))
        }
        "multi" => {
            let actions =
                params.get("actions").and_then(Value::as_array).ok_or("`actions` must be a list.")?;
            Ok(Value::Array(actions.iter().map(|a| ctx.one(a)).collect()))
        }
        "deckNames" => Ok(json!(deck_lines(ctx)?.into_iter().map(|(path, _)| path).collect::<Vec<_>>())),
        "deckNamesAndIds" => {
            Ok(Value::Object(deck_lines(ctx)?.into_iter().map(|(p, n)| (p, json!(n))).collect()))
        }
        "createDeck" => create_deck(ctx, text(params, "deck")?),
        "modelNames" => Ok(json!(MODELS.iter().map(|(name, ..)| *name).collect::<Vec<_>>())),
        "modelFieldNames" => Ok(json!(notes::model(text(params, "modelName")?)?.0)),
        "addNote" => {
            let note = params.get("note").ok_or("addNote needs a `note`.")?;
            Ok(json!(notes::add(ctx, std::slice::from_ref(note))?[0]))
        }
        "addNotes" => Ok(json!(notes::add(ctx, list(params, "notes")?)?)),
        "canAddNotes" => {
            let checked = notes::checked(ctx, list(params, "notes")?, notes::Among::Library)?;
            Ok(json!(checked.iter().map(Result::is_ok).collect::<Vec<_>>()))
        }
        "canAddNotesWithErrorDetail" => {
            let checked = notes::checked(ctx, list(params, "notes")?, notes::Among::Library)?;
            Ok(Value::Array(
                checked
                    .iter()
                    .map(|n| match n {
                        Ok(_) => json!({ "canAdd": true }),
                        Err(error) => json!({ "canAdd": false, "error": error }),
                    })
                    .collect(),
            ))
        }
        "findNotes" => Ok(json!(find(ctx, text(params, "query")?)?)),
        "notesInfo" => notes_info(ctx, params),
        "updateNoteFields" => update_fields(ctx, params),
        "getTags" => match ctx.call(Request::Tags)? {
            Response::Tags(tags) => Ok(json!(tags)),
            _ => Err(odd()),
        },
        "addTags" | "removeTags" => {
            let ids = card_ids(ctx, &numbers(params, "notes")?)?;
            let tags: Vec<String> = text(params, "tags")?.split_whitespace().map(str::to_owned).collect();
            let (add, remove) = if action == "addTags" { (tags, Vec::new()) } else { (Vec::new(), tags) };
            if !ids.is_empty() {
                ctx.call(Request::SetTags { ids, add, remove })?;
            }
            Ok(Value::Null)
        }
        "changeDeck" => change_deck(ctx, params),
        "deleteNotes" => {
            let ids = card_ids(ctx, &numbers(params, "notes")?)?;
            if !ids.is_empty() {
                ctx.call(Request::DeleteCards { ids })?;
            }
            Ok(Value::Null)
        }
        "storeMediaFile" => super::media::store(ctx, params),
        "guiBrowse" => {
            let query = text(params, "query")?;
            let found = find(ctx, query)?;
            // Kata's own search reads plain words, not `nid:` or `deck:`:
            // the one card found is shown, or else the words are searched.
            let card = match found.as_slice() {
                [one] => super::ids::card_ids(ctx, &[*one])?.pop(),
                _ => None,
            };
            let query = if card.is_some() {
                String::new()
            } else if found.is_empty() {
                // As asked: it finds nothing in Browse too, as it found
                // nothing here, rather than cards a word of it matches.
                query.to_owned()
            } else {
                crate::search::plain_words(query).join(" ")
            };
            ctx.call(Request::Browse { query, card })?;
            Ok(json!(found))
        }
        _ => Err("unsupported action".into()),
    }
}

fn odd() -> String {
    "Kata gave an answer it shouldn't have.".into()
}

fn text<'a>(params: &'a Value, name: &str) -> Result<&'a str, String> {
    params.get(name).and_then(Value::as_str).ok_or_else(|| format!("`{name}` must be text."))
}

fn list<'a>(params: &'a Value, name: &str) -> Result<&'a [Value], String> {
    params
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("`{name}` must be a list."))
}

/// Every deck's path and number, by path.
fn deck_lines(ctx: &Ctx<'_>) -> Result<Vec<(String, i64)>, String> {
    let Response::Decks(lines) = ctx.call(Request::Decks)? else { return Err(odd()) };
    let mut lines: Vec<(String, i64)> = lines.into_iter().map(|d| (d.path, d.api_id)).collect();
    // Stable, so of decks sharing a path, ignoring case as the door finds
    // them, the first (the one cards go to) stays first and alone.
    lines.sort_by_cached_key(|(path, _)| notes::deck_key(path));
    lines.dedup_by(|later, first| notes::deck_key(&later.0) == notes::deck_key(&first.0));
    Ok(lines)
}

/// The deck's number, made first if need be, as AnkiConnect does.
fn create_deck(ctx: &Ctx<'_>, path: &str) -> Result<Value, String> {
    if let Some((_, id)) = Decks::read(ctx)?.get(path) {
        return Ok(json!(number(id)));
    }
    let Response::Ids(made) = ctx.call(Request::CreateDeck { path: path.to_owned() })? else {
        return Err(odd());
    };
    Ok(json!(made.first().and_then(|id| number(id))))
}

fn find(ctx: &Ctx<'_>, query: &str) -> Result<Vec<i64>, String> {
    match ctx.call(Request::FindIds { query: query.to_owned() })? {
        Response::ApiIds(ids) => Ok(ids),
        _ => Err(odd()),
    }
}

/// Each note asked for (by `notes`, or found by `query`), `{}` for one not
/// there.
fn notes_info(ctx: &Ctx<'_>, params: &Value) -> Result<Value, String> {
    let ids = match params.get("query").and_then(Value::as_str) {
        Some(query) => find(ctx, query)?,
        None => numbers(params, "notes")?,
    };
    let found = cards(ctx, &ids)?;
    Ok(Value::Array(
        ids.iter()
            .map(|&id| {
                found.iter().find(|c| c.api_id == id).map_or_else(
                    || json!({}),
                    |card| {
                        let (model, fields) = notes::shown_as(card);
                        let fields: Map<String, Value> = fields
                            .iter()
                            .enumerate()
                            .map(|(order, (name, html))| {
                                ((*name).to_owned(), json!({ "value": html.trim_end(), "order": order }))
                            })
                            .collect();
                        json!({
                            "noteId": id,
                            "modelName": model,
                            "tags": card.tags,
                            "fields": fields,
                            "cards": [id],
                        })
                    },
                )
            })
            .collect(),
    ))
}

/// The note's fields sent replace its own; fields its type lacks are left.
fn update_fields(ctx: &Ctx<'_>, params: &Value) -> Result<Value, String> {
    let note = params.get("note").ok_or("updateNoteFields needs a `note`.")?;
    if note.get("picture").is_some_and(|p| !p.is_null() && p.as_array().is_none_or(|list| !list.is_empty())) {
        return Err("updateNoteFields doesn't keep a `picture`; store the image with storeMediaFile and put <img src=\"its name\"> in the field.".into());
    }
    let id = note.get("id").and_then(Value::as_i64).ok_or("The note needs its `id`.")?;
    let found = cards(ctx, &[id])?;
    let Some(card) = found.first() else { return Err(format!("Note was not found: {id}")) };
    let sent = note.get("fields").cloned().unwrap_or_else(|| json!({}));
    let (_, [(first, _), (second, _)]) = notes::shown_as(card);
    let mut edit = CardEdit::default();
    let html = |name: &str| sent.get(name).and_then(Value::as_str);
    if let Some(html) = html(first) {
        edit.front = Some(notes::markdown(ctx, html, &card.deck_path)?);
    }
    if let Some(html) = html(second) {
        let markdown = notes::markdown(ctx, html, &card.deck_path)?;
        if first == "Text" {
            edit.extra = Some(markdown);
        } else {
            edit.back = Some(markdown);
        }
    }
    for card in &found {
        ctx.call(Request::EditCard { id: card.id.clone(), edit: edit.clone(), suggest: None })?;
    }
    Ok(Value::Null)
}

/// Moves the cards, making the deck first if it isn't there.
fn change_deck(ctx: &Ctx<'_>, params: &Value) -> Result<Value, String> {
    let asked = numbers(params, "cards")?;
    let deck = text(params, "deck")?;
    let ids = card_ids(ctx, &asked)?;
    if ids.is_empty() {
        return Err(format!(
            "No card has the id {}; findNotes lists ids.",
            asked.first().copied().unwrap_or_default()
        ));
    }
    if Decks::read(ctx)?.get(deck).is_none() {
        ctx.call(Request::CreateDeck { path: deck.to_owned() })?;
    }
    ctx.call(Request::MoveCards { ids, deck: deck.to_owned() })?;
    Ok(Value::Null)
}
