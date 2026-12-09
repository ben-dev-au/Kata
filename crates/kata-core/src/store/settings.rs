// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading and setting the settings that sync.

use rusqlite::{Connection, OptionalExtension, params};

use super::Library;
use crate::error::Result;
use crate::event::Op;
use crate::settings::{Setting, Workload, normalised};

impl Library {
    /// What the workload settings say, each its default until set.
    ///
    /// # Errors
    /// Database errors.
    pub fn workload(&self) -> Result<Workload> {
        workload_of(&self.conn)
    }

    /// Sets `setting` to `value`, JSON text, kept in one form; a value it
    /// already holds writes nothing.
    ///
    /// # Errors
    /// `InvalidInput` for a value the setting can't hold; database errors.
    pub fn set_setting(&mut self, setting: Setting, value: &str) -> Result<()> {
        let value = normalised(setting, value)?;
        let stored: Option<String> = self
            .conn
            .prepare_cached("SELECT value FROM settings WHERE name = ?1")?
            .query_row(params![setting.name()], |r| r.get(0))
            .optional()?;
        if stored.as_deref() == Some(value.as_str()) {
            return Ok(());
        }
        self.commit(vec![Op::Setting { name: setting.name().into(), value }]).map(drop)
    }
}

/// What the workload settings say, read through `conn`.
pub(super) fn workload_of(conn: &Connection) -> Result<Workload> {
    let mut stmt = conn.prepare_cached("SELECT name, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Workload::from_stored(rows))
}
