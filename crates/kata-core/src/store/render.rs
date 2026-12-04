// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rendered cache: each card's fields as safe HTML, stored beside it.
//!
//! The cache is device-local. It derives entirely from the card's fields and
//! the renderer version, so it is never shared or compared between devices.

use std::collections::BTreeSet;

use kata_render::{RENDER_VERSION, Renderer};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::codec::{kind_from_text, list_from_json};
use crate::error::Result;
use crate::event::{CardField, Event, Op};
use crate::model::CardKind;

/// A card's fields as HTML.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct CardHtml {
    pub front: String,
    pub back: String,
    pub extra: String,
    pub choices: Vec<String>,
    /// Cloze numbers on the front that sit where they can't be hidden.
    pub unhideable: Vec<u16>,
}

/// A card's stored fields, as the renderer needs them.
pub(crate) struct CardText<'a> {
    pub kind: CardKind,
    pub front: &'a str,
    pub back: &'a str,
    pub extra: &'a str,
    pub choices: &'a [String],
}

/// Render a card's fields. Turn clozes on for the front of a cloze card only,
/// since prompts come from the front alone.
pub(crate) fn render(renderer: &Renderer, card: &CardText<'_>) -> CardHtml {
    let front = renderer.render_field(card.front, card.kind == CardKind::Cloze);
    CardHtml {
        front: front.html,
        back: renderer.render(card.back, false),
        extra: renderer.render(card.extra, false),
        choices: card.choices.iter().map(|c| renderer.render(c, false)).collect(),
        unhideable: front.unhideable.into_iter().map(std::num::NonZero::get).collect(),
    }
}

/// Return the card's HTML: the stored copy when it is from this renderer
/// version, else a fresh render that is not stored (reads never write).
pub(crate) fn load(
    conn: &Connection,
    renderer: &Renderer,
    id: Uuid,
    card: &CardText<'_>,
) -> Result<CardHtml> {
    let row: Option<(String, String, String, String, String)> = conn
        .prepare_cached(
            "SELECT front, back, extra, choices, unhideable FROM rendered WHERE card = ?1 AND version = ?2",
        )?
        .query_row(params![id, RENDER_VERSION], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()?;
    match row {
        Some((front, back, extra, choices, unhideable)) => Ok(CardHtml {
            front,
            back,
            extra,
            choices: list_from_json(&choices)?,
            unhideable: serde_json::from_str(&unhideable)?,
        }),
        None => Ok(render(renderer, card)),
    }
}

/// Collect the cards whose rendered fields these events may change: those
/// with a new kind, front, back, extra or choices.
pub(crate) fn cards_to_render<'e>(events: impl IntoIterator<Item = &'e Event>) -> BTreeSet<Uuid> {
    events
        .into_iter()
        .filter_map(|event| match &event.op {
            Op::SetCard { id, fields } if fields.iter().any(changes_html) => Some(id.as_uuid()),
            _ => None,
        })
        .collect()
}

const fn changes_html(field: &CardField) -> bool {
    matches!(
        field,
        CardField::Kind(_)
            | CardField::Front(_)
            | CardField::Back(_)
            | CardField::Extra(_)
            | CardField::Choices(_)
    )
}

/// Render each card and store the result. Skip a card whose kind isn't
/// known yet (only an edit has arrived); its creating event renders it.
pub(crate) fn refresh(
    conn: &Connection,
    renderer: &Renderer,
    cards: impl IntoIterator<Item = Uuid>,
) -> Result<()> {
    for id in cards {
        let row: Option<(Option<String>, String, String, String, String)> = conn
            .prepare_cached("SELECT kind, front, back, extra, choices FROM cards WHERE id = ?1")?
            .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .optional()?;
        let Some((Some(kind), front, back, extra, choices)) = row else { continue };
        let choices = list_from_json(&choices)?;
        let html = render(
            renderer,
            &CardText {
                kind: kind_from_text(&kind)?,
                front: &front,
                back: &back,
                extra: &extra,
                choices: &choices,
            },
        );
        store(conn, id, &html)?;
    }
    Ok(())
}

fn store(conn: &Connection, id: Uuid, html: &CardHtml) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO rendered (card, version, front, back, extra, choices, unhideable)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (card) DO UPDATE SET
           version = excluded.version, front = excluded.front, back = excluded.back,
           extra = excluded.extra, choices = excluded.choices, unhideable = excluded.unhideable",
    )?
    .execute(params![
        id,
        RENDER_VERSION,
        html.front,
        html.back,
        html.extra,
        serde_json::to_string(&html.choices)?,
        serde_json::to_string(&html.unhideable)?,
    ])?;
    Ok(())
}

/// SQL for live cards with no stored render from this renderer version.
const STALE: &str = "FROM cards c LEFT JOIN rendered r ON r.card = c.id
     WHERE c.live = 1 AND (r.card IS NULL OR r.version <> ?1)";

/// Count live cards whose stored render is missing or from another version.
pub(crate) fn stale_count(conn: &Connection) -> Result<u32> {
    Ok(conn
        .prepare_cached(&format!("SELECT COUNT(*) {STALE}"))?
        .query_row(params![RENDER_VERSION], |r| r.get(0))?)
}

/// Re-render up to `limit` stale cards and return how many.
pub(crate) fn rerender_stale(conn: &Connection, renderer: &Renderer, limit: u32) -> Result<u32> {
    let ids: Vec<Uuid> = conn
        .prepare_cached(&format!("SELECT c.id {STALE} ORDER BY c.id LIMIT ?2"))?
        .query_map(params![RENDER_VERSION, limit], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let count = u32::try_from(ids.len()).unwrap_or(u32::MAX);
    refresh(conn, renderer, ids)?;
    Ok(count)
}

/// Render every complete card: after a rebuild, all of them.
pub(crate) fn refresh_all(conn: &Connection, renderer: &Renderer) -> Result<()> {
    let ids: Vec<Uuid> = conn
        .prepare("SELECT id FROM cards WHERE kind IS NOT NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    refresh(conn, renderer, ids)
}
