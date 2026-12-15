// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers AnkiConnect tools know cards and decks by: a note's id and
//! its one card's id are both the card's number.

use serde_json::Value;
use uuid::Uuid;

use super::envelope::Ctx;
use crate::request::{CardView, Request, Response};

/// The number for a card or deck id as Kata's operations give it.
pub(super) fn number(id: &str) -> Option<i64> {
    id.parse::<Uuid>().ok().map(|uuid| kata_core::ids::api_id(&uuid))
}

/// The list of numbers `params[name]` holds; numbers sent as text are read
/// too.
pub(super) fn numbers(params: &Value, name: &str) -> Result<Vec<i64>, String> {
    let list = params
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("`{name}` must be a list of ids."))?;
    list.iter()
        .map(|n| {
            n.as_i64()
                .or_else(|| n.as_str().and_then(|s| s.trim().parse().ok()))
                .ok_or_else(|| format!("`{n}` isn't an id; findNotes lists them."))
        })
        .collect()
}

/// The live cards with these numbers, in the order asked.
pub(super) fn cards(ctx: &Ctx<'_>, ids: &[i64]) -> Result<Vec<CardView>, String> {
    match ctx.call(Request::CardsByApiId { ids: ids.to_vec() })? {
        Response::Cards(cards) => Ok(cards),
        _ => Err("Kata gave an answer it shouldn't have.".into()),
    }
}

/// The ids of the live cards with these numbers, for Kata's operations.
pub(super) fn card_ids(ctx: &Ctx<'_>, ids: &[i64]) -> Result<Vec<String>, String> {
    Ok(cards(ctx, ids)?.into_iter().map(|c| c.id).collect())
}
