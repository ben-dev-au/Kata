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
use crate::event::{Event, Op};

/// The tables that hold entities.
#[derive(Clone, Copy)]
pub(crate) enum Table {
    Collections,
    Decks,
    Cards,
}

impl Table {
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
                set_field(
                    conn,
                    Table::Collections,
                    id,
                    field.name(),
                    &collection_field_value(field),
                    &hlc,
                )?;
            }
            refresh_live(conn, Table::Collections, id)
        }
        Op::SetDeck { id, fields } => {
            let id = id.as_uuid();
            touch(conn, Table::Decks, id, &hlc)?;
            for field in fields {
                set_field(
                    conn,
                    Table::Decks,
                    id,
                    field.name(),
                    &deck_field_value(field),
                    &hlc,
                )?;
            }
            refresh_live(conn, Table::Decks, id)
        }
        Op::SetCard { id, fields } => {
            let id = id.as_uuid();
            touch(conn, Table::Cards, id, &hlc)?;
            for field in fields {
                set_field(
                    conn,
                    Table::Cards,
                    id,
                    field.name(),
                    &card_field_value(field)?,
                    &hlc,
                )?;
            }
            refresh_live(conn, Table::Cards, id)
        }
        Op::Delete { .. } | Op::Review(_) => Err(CoreError::InvalidInput(
            "this kind of event is not supported yet".into(),
        )),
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

/// Live when there has been activity and no delete since.
pub(crate) fn refresh_live(conn: &Connection, table: Table, id: Uuid) -> Result<()> {
    let sql = format!(
        "UPDATE {} SET live = (touch IS NOT NULL AND (deleted IS NULL OR touch > deleted)) WHERE id = ?1",
        table.name()
    );
    conn.prepare_cached(&sql)?.execute(params![id])?;
    Ok(())
}
