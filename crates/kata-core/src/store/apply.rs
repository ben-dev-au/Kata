// SPDX-License-Identifier: AGPL-3.0-or-later
//! Applying one event to the projection (the typed tables).
//!
//! Local commands and remote events take this same path. Every rule here is
//! independent of the order events arrive in, which is what makes devices converge.

use rusqlite::types::Value;
use rusqlite::{Connection, params};
use uuid::Uuid;

use super::codec::{card_field_value, collection_field_value, deck_field_value, hlc_key};
use crate::error::{CoreError, Result};
use crate::event::{EntityRef, Event, Op};

/// SQL for "deck `d` is live": its own state, or any live card still in it.
/// A card added on another device to a deck deleted here brings the deck back.
pub(crate) const DECK_IS_LIVE: &str =
    "(d.live = 1 OR EXISTS (SELECT 1 FROM cards c WHERE c.deck = d.id AND c.live = 1))";

/// The tables that hold entities.
#[derive(Clone, Copy)]
pub(crate) enum Table {
    Collections,
    Decks,
    Cards,
}

impl Table {
    pub(crate) const fn of(target: EntityRef) -> (Self, Uuid) {
        match target {
            EntityRef::Collection(id) => (Self::Collections, id.as_uuid()),
            EntityRef::Deck(id) => (Self::Decks, id.as_uuid()),
            EntityRef::Card(id) => (Self::Cards, id.as_uuid()),
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Decks => "decks",
            Self::Cards => "cards",
        }
    }
}

pub(crate) fn apply_event(conn: &Connection, event: &Event) -> Result<()> {
    let hlc = hlc_key(&event.hlc);
    match &event.op {
        Op::SetCollection { id, fields } => {
            let id = id.as_uuid();
            touch(conn, Table::Collections, id, &hlc)?;
            for field in fields {
                set_field(conn, Table::Collections, id, field.name(), &collection_field_value(field), &hlc)?;
            }
            refresh_live(conn, Table::Collections, id)
        }
        Op::SetDeck { id, fields } => {
            let id = id.as_uuid();
            touch(conn, Table::Decks, id, &hlc)?;
            for field in fields {
                set_field(conn, Table::Decks, id, field.name(), &deck_field_value(field), &hlc)?;
            }
            refresh_live(conn, Table::Decks, id)
        }
        Op::SetCard { id, fields } => {
            let id = id.as_uuid();
            touch(conn, Table::Cards, id, &hlc)?;
            for field in fields {
                set_field(conn, Table::Cards, id, field.name(), &card_field_value(field)?, &hlc)?;
            }
            refresh_live(conn, Table::Cards, id)
        }
        Op::Delete { target } => {
            let (table, id) = Table::of(*target);
            mark_deleted(conn, table, id, &hlc)?;
            refresh_live(conn, table, id)
        }
        Op::Review(_) => Err(CoreError::InvalidInput("this kind of event is not supported yet".into())),
    }
}

/// Makes sure the row exists and raises its latest-activity clock.
fn touch(conn: &Connection, table: Table, id: Uuid, hlc: &[u8]) -> Result<()> {
    let sql = format!(
        "INSERT INTO {t} (id, touch) VALUES (?1, ?2)
         ON CONFLICT (id) DO UPDATE SET touch = excluded.touch
         WHERE {t}.touch IS NULL OR excluded.touch > {t}.touch",
        t = table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id, hlc])?;
    Ok(())
}

/// Makes sure the row exists and raises its latest-delete clock.
fn mark_deleted(conn: &Connection, table: Table, id: Uuid, hlc: &[u8]) -> Result<()> {
    let sql = format!(
        "INSERT INTO {t} (id, deleted) VALUES (?1, ?2)
         ON CONFLICT (id) DO UPDATE SET deleted = excluded.deleted
         WHERE {t}.deleted IS NULL OR excluded.deleted > {t}.deleted",
        t = table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id, hlc])?;
    Ok(())
}

/// Last write wins: writes the value only if this clock beats the field's clock.
fn set_field(
    conn: &Connection,
    table: Table,
    id: Uuid,
    field: &'static str,
    value: &Value,
    hlc: &[u8],
) -> Result<()> {
    let claimed = conn
        .prepare_cached(
            "INSERT INTO field_clocks (entity, field, hlc) VALUES (?1, ?2, ?3)
             ON CONFLICT (entity, field) DO UPDATE SET hlc = excluded.hlc
             WHERE excluded.hlc > field_clocks.hlc",
        )?
        .execute(params![id, field, hlc])?;
    if claimed == 1 {
        // `field` is one of the fixed names from the field enums, never user input.
        let sql = format!("UPDATE {} SET {field} = ?2 WHERE id = ?1", table.name());
        conn.prepare_cached(&sql)?.execute(params![id, value])?;
    }
    Ok(())
}

/// Live when there has been activity and no delete since. For decks this is
/// only the deck's own state; [`DECK_IS_LIVE`] adds the rule about live cards.
fn refresh_live(conn: &Connection, table: Table, id: Uuid) -> Result<()> {
    let sql = format!(
        "UPDATE {} SET live = (touch IS NOT NULL AND (deleted IS NULL OR touch > deleted)) WHERE id = ?1",
        table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id])?;
    Ok(())
}
