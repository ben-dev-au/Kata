// SPDX-License-Identifier: AGPL-3.0-or-later
//! A complete, ordered copy of a library's state, for comparing devices.

use rusqlite::types::ValueRef;
use serde::Serialize;

use super::Library;
use crate::error::Result;

/// Every stored event and every projection row, including deleted entities,
/// field clocks and prompt schedules. Rows are sorted by key, so two devices
/// holding the same state produce equal snapshots. Device-local settings
/// (this device's id and clock) are left out.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct LibrarySnapshot {
    pub tables: Vec<TableSnapshot>,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct TableSnapshot {
    pub name: &'static str,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// One stored value.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub enum Cell {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

/// The shared tables and the key each is sorted by.
pub(crate) const SHARED_TABLES: [(&str, &str); 9] = [
    ("events", "device, seq"),
    ("collections", "id"),
    ("decks", "id"),
    ("cards", "id"),
    ("field_clocks", "entity, field"),
    ("reviews", "device, seq"),
    ("retracted", "device, seq"),
    ("prompts", "card, key"),
    ("settings", "name"),
];

impl Library {
    /// # Errors
    /// Database errors.
    pub fn snapshot(&self) -> Result<LibrarySnapshot> {
        let mut tables = Vec::with_capacity(SHARED_TABLES.len());
        for (name, key) in SHARED_TABLES {
            let mut stmt = self.conn.prepare(&format!("SELECT * FROM {name} ORDER BY {key}"))?;
            let columns: Vec<String> = stmt.column_names().map(String::from).collect();
            let width = columns.len();
            let rows = stmt.query_map([], |r| (0..width).map(|i| r.get_ref(i).map(cell)).collect())?;
            tables.push(TableSnapshot { name, columns, rows: rows.collect::<rusqlite::Result<_>>()? });
        }
        Ok(LibrarySnapshot { tables })
    }
}

fn cell(value: ValueRef<'_>) -> Cell {
    match value {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(i) => Cell::Integer(i),
        ValueRef::Real(f) => Cell::Real(f),
        ValueRef::Text(t) => Cell::Text(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Cell::Blob(b.to_vec()),
    }
}
