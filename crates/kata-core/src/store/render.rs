// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rendered cache: each card's fields as safe HTML, stored beside it.
//!
//! The cache is device-local. It derives entirely from the card's fields and
//! the renderer version, so it is never shared or compared between devices.

use std::collections::{BTreeSet, HashSet};
use std::num::NonZeroU16;

use kata_render::{RENDER_VERSION, Renderer};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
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
    pub unhideable: Vec<NonZeroU16>,
}

/// A card's stored fields, as the renderer needs them.
pub(crate) struct CardText<'a> {
    pub kind: CardKind,
    pub front: &'a str,
    pub back: &'a str,
    pub extra: &'a str,
    pub choices: &'a [String],
}

/// Render a card's fields, sharing one highlighting allowance. Turn clozes
/// on for the front of a cloze card only, since prompts come from the front
/// alone.
pub(crate) fn render(renderer: &Renderer, card: &CardText<'_>) -> CardHtml {
    let fields = renderer.card();
    let front = fields.render_field(card.front, card.kind == CardKind::Cloze);
    CardHtml {
        front: front.html,
        back: fields.render(card.back, false),
        extra: fields.render(card.extra, false),
        choices: card.choices.iter().map(|c| fields.render(c, false)).collect(),
        unhideable: front.unhideable.into_iter().collect(),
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
    // The cache is derived data: a row that doesn't decode renders afresh.
    let stored = row.and_then(|(front, back, extra, choices, unhideable)| {
        Some(CardHtml {
            front,
            back,
            extra,
            choices: list_from_json(&choices).ok()?,
            unhideable: serde_json::from_str(&unhideable).ok()?,
        })
    });
    Ok(stored.unwrap_or_else(|| render(renderer, card)))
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

/// Delete the stored renders of these cards. Run inside the transaction that
/// changes them, so a stale render is never read; `fill` renders them after.
pub(crate) fn invalidate(conn: &Connection, cards: &BTreeSet<Uuid>) -> Result<()> {
    let mut stmt = conn.prepare_cached("DELETE FROM rendered WHERE card = ?1")?;
    for id in cards {
        stmt.execute(params![id])?;
    }
    Ok(())
}

/// Cards rendered between two short write transactions.
const FILL_BATCH: usize = 64;

/// A card's fields as read before rendering, kept to check at store time
/// that the card hasn't changed since.
struct Read {
    id: Uuid,
    kind: String,
    front: String,
    back: String,
    extra: String,
    choices: String,
}

/// Render these cards and store the HTML, returning the cards that won't
/// decode (damaged, or from a newer Kata): those stay stale until they
/// change. Every other card not stored is gone, has newer HTML already, or
/// changed while it rendered and is the changing writer's to render.
///
/// Render outside any transaction, so another program writing the same file
/// is never held up by rendering; then store each batch in one short write
/// transaction. Store a card only if its fields still match what was
/// rendered: a card changed in between was invalidated by that change, and
/// the writer that changed it renders it. Skip a card whose kind isn't known
/// yet (only an edit has arrived); its creating event renders it.
pub(crate) fn fill(conn: &mut Connection, renderer: &Renderer, ids: &[Uuid]) -> Result<Vec<Uuid>> {
    let mut undecodable = Vec::new();
    for batch in ids.chunks(FILL_BATCH) {
        let done = render_batch(conn, renderer, batch, &mut undecodable)?;
        store_batch(conn, &done)?;
    }
    Ok(undecodable)
}

/// Read and render cards, with no transaction held, adding the cards that
/// won't decode to `undecodable`.
fn render_batch(
    conn: &Connection,
    renderer: &Renderer,
    ids: &[Uuid],
    undecodable: &mut Vec<Uuid>,
) -> Result<Vec<(Read, CardHtml)>> {
    let mut done = Vec::with_capacity(ids.len());
    for &id in ids {
        let Some(card) = read(conn, id)? else { continue };
        // A card that won't decode (damaged, or from a newer Kata) can't be
        // rendered here; leave it stale and render the rest of the batch.
        let (Ok(kind), Ok(choices)) = (kind_from_text(&card.kind), list_from_json(&card.choices)) else {
            undecodable.push(id);
            continue;
        };
        let html = render(
            renderer,
            &CardText { kind, front: &card.front, back: &card.back, extra: &card.extra, choices: &choices },
        );
        done.push((card, html));
    }
    Ok(done)
}

/// Store rendered cards in one short write transaction, skipping any whose
/// fields changed after they were read. Return the cards stored.
fn store_batch(conn: &mut Connection, rendered: &[(Read, CardHtml)]) -> Result<Vec<Uuid>> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut stored = Vec::with_capacity(rendered.len());
    for (card, html) in rendered {
        if unchanged(&tx, card)? && store(&tx, card.id, html)? {
            stored.push(card.id);
        }
    }
    tx.commit()?;
    Ok(stored)
}

fn read(conn: &Connection, id: Uuid) -> Result<Option<Read>> {
    Ok(conn
        .prepare_cached(
            "SELECT kind, front, back, extra, choices FROM cards WHERE id = ?1 AND kind IS NOT NULL",
        )?
        .query_row(params![id], |r| {
            Ok(Read {
                id,
                kind: r.get(0)?,
                front: r.get(1)?,
                back: r.get(2)?,
                extra: r.get(3)?,
                choices: r.get(4)?,
            })
        })
        .optional()?)
}

/// Whether the card's fields still match what was read before rendering.
fn unchanged(conn: &Connection, card: &Read) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT 1 FROM cards
             WHERE id = ?1 AND kind = ?2 AND front = ?3 AND back = ?4 AND extra = ?5 AND choices = ?6",
        )?
        .exists(params![card.id, card.kind, card.front, card.back, card.extra, card.choices])?)
}

/// Store a card's HTML unless a newer Kata has stored its own; return
/// whether it was stored.
fn store(conn: &Connection, id: Uuid, html: &CardHtml) -> Result<bool> {
    let written = conn
        .prepare_cached(
            "INSERT INTO rendered (card, version, front, back, extra, choices, unhideable)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (card) DO UPDATE SET
           version = excluded.version, front = excluded.front, back = excluded.back,
           extra = excluded.extra, choices = excluded.choices, unhideable = excluded.unhideable
         WHERE excluded.version >= rendered.version",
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
    Ok(written > 0)
}

/// SQL for live cards with no stored render, or one from an older renderer.
/// A newer render is left alone: an older build reads that card on the fly
/// rather than storing older HTML over it.
macro_rules! stale {
    () => {
        "FROM cards c LEFT JOIN rendered r ON r.card = c.id
         WHERE c.live = 1 AND (r.card IS NULL OR r.version < ?1)"
    };
}

const STALE_COUNT: &str = concat!("SELECT COUNT(*) ", stale!());

/// Stale cards in id order after a bookmark (`after_bookmark`).
const STALE_IDS: &str = concat!("SELECT c.id ", stale!(), " AND c.id > ?2 ORDER BY c.id LIMIT ?3");

/// The bookmark as the value `STALE_IDS` compares ids with. Ids are 16-byte
/// blobs, and an empty blob sorts before every one, so no bookmark means
/// from the start. A plain comparison lets SQLite seek straight to it.
fn after_bookmark(after: Option<Uuid>) -> Vec<u8> {
    after.map_or_else(Vec::new, |id| id.as_bytes().to_vec())
}

/// Count live cards whose stored render is missing or from an older version.
pub(crate) fn stale_count(conn: &Connection) -> Result<u32> {
    Ok(conn.prepare_cached(STALE_COUNT)?.query_row(params![RENDER_VERSION], |r| r.get(0))?)
}

/// Whether any live card is stale besides those in `skipped`. Reads at most
/// as many cards as `skipped` holds.
pub(crate) fn stale_besides(conn: &Connection, skipped: &HashSet<Uuid>) -> Result<bool> {
    let count = stale_count(conn)?;
    let Ok(within) = u32::try_from(skipped.len()) else { return Ok(true) };
    if count > within {
        return Ok(true);
    }
    Ok(stale_ids(conn, None, count)?.iter().any(|id| !skipped.contains(id)))
}

/// Up to `limit` live cards with a missing or stale render, in id order,
/// after `after` when given.
pub(crate) fn stale_ids(conn: &Connection, after: Option<Uuid>, limit: u32) -> Result<Vec<Uuid>> {
    Ok(conn
        .prepare_cached(STALE_IDS)?
        .query_map(params![RENDER_VERSION, after_bookmark(after), limit], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card edited between rendering and storing keeps no stale HTML: the
    /// edit's own writer renders it.
    #[test]
    fn a_card_changed_after_rendering_is_not_stored() {
        let mut conn = Connection::open_in_memory().unwrap();
        super::super::schema::prepare(&mut conn).unwrap();
        let id = Uuid::from_u128(1);
        conn.execute("INSERT INTO cards (id, kind, front) VALUES (?1, 'basic', 'old')", params![id]).unwrap();
        let rendered = render_batch(&conn, &Renderer::new(), &[id], &mut Vec::new()).unwrap();
        conn.execute("UPDATE cards SET front = 'new' WHERE id = ?1", params![id]).unwrap();
        assert_eq!(store_batch(&mut conn, &rendered).unwrap(), Vec::<Uuid>::new());
        let rows: u32 = conn.query_row("SELECT COUNT(*) FROM rendered", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0);
        // Unchanged, it is stored.
        let rendered = render_batch(&conn, &Renderer::new(), &[id], &mut Vec::new()).unwrap();
        assert_eq!(store_batch(&mut conn, &rendered).unwrap(), [id]);
    }

    fn library_with(cards: &[(u128, &str)]) -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        super::super::schema::prepare(&mut conn).unwrap();
        for &(n, choices) in cards {
            conn.execute(
                "INSERT INTO cards (id, kind, front, choices, live) VALUES (?1, 'basic', 'x', ?2, 1)",
                params![Uuid::from_u128(n), choices],
            )
            .unwrap();
        }
        conn
    }

    /// `fill` names only the cards that won't decode. A card it didn't store
    /// for another reason (newer HTML there already, or changed while it
    /// rendered) must not be skipped for the rest of the pass.
    #[test]
    fn fill_names_only_cards_that_wont_decode() {
        let mut conn = library_with(&[(1, "not a list"), (2, "[]")]);
        conn.execute(
            "INSERT INTO rendered (card, version, front, back, extra, choices, unhideable)
             VALUES (?1, ?2, 'newer', '', '', '[]', '[]')",
            params![Uuid::from_u128(2), RENDER_VERSION + 1],
        )
        .unwrap();
        let ids = [Uuid::from_u128(1), Uuid::from_u128(2)];
        assert_eq!(fill(&mut conn, &Renderer::new(), &ids).unwrap(), [Uuid::from_u128(1)]);
    }

    /// An older build racing a newer one never stores its HTML over the
    /// newer build's.
    #[test]
    fn a_newer_render_is_never_overwritten() {
        let mut conn = library_with(&[(1, "[]")]);
        let id = Uuid::from_u128(1);
        let rendered = render_batch(&conn, &Renderer::new(), &[id], &mut Vec::new()).unwrap();
        conn.execute(
            "INSERT INTO rendered (card, version, front, back, extra, choices, unhideable)
             VALUES (?1, ?2, 'newer', '', '', '[]', '[]')",
            params![id, RENDER_VERSION + 1],
        )
        .unwrap();
        assert_eq!(store_batch(&mut conn, &rendered).unwrap(), Vec::<Uuid>::new());
        let front: String = conn.query_row("SELECT front FROM rendered", [], |r| r.get(0)).unwrap();
        assert_eq!(front, "newer");
    }

    /// One card that won't decode doesn't stop the others in its batch.
    #[test]
    fn a_card_that_wont_decode_is_skipped() {
        let mut conn = library_with(&[(1, "[]"), (2, "not json"), (3, "[]")]);
        let ids = [1, 2, 3].map(Uuid::from_u128);
        assert_eq!(fill(&mut conn, &Renderer::new(), &ids).unwrap(), [ids[1]]);
    }

    /// From a bookmark, the catch-up query jumps to it rather than scanning
    /// every card before it.
    #[test]
    fn catching_up_seeks_to_the_bookmark() {
        let conn = library_with(&[]);
        let plan: Vec<String> = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {STALE_IDS}"))
            .unwrap()
            .query_map(params![RENDER_VERSION, after_bookmark(Some(Uuid::from_u128(1))), 64], |r| r.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.contains("SEARCH c") && step.contains("id>?")), "{plan:?}");
    }
}
