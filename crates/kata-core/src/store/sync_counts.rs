// SPDX-License-Identifier: AGPL-3.0-or-later
//! Counts sync keeps between sessions, such as the rounds spent waiting for
//! a file to download, so a wait adds up however short each session is.
//! They belong to this device alone: no events, never synced or exported.

use std::collections::HashMap;

use rusqlite::{TransactionBehavior, params};

use super::Library;
use crate::error::Result;

impl Library {
    /// The counts last set, by key.
    ///
    /// # Errors
    /// Database errors.
    pub fn sync_counts(&self) -> Result<HashMap<String, u32>> {
        let mut stmt = self.conn.prepare_cached("SELECT key, count FROM sync_counts")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Set the counts in `changed` and remove those named in `removed`, in
    /// one transaction, leaving the rest as they are, so a save need not
    /// rewrite counts that didn't change.
    ///
    /// # Errors
    /// Database errors.
    pub fn update_sync_counts(&mut self, changed: &HashMap<String, u32>, removed: &[String]) -> Result<()> {
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut delete = tx.prepare_cached("DELETE FROM sync_counts WHERE key = ?1")?;
            for key in removed {
                delete.execute([key])?;
            }
            let mut upsert = tx.prepare_cached(
                "INSERT INTO sync_counts (key, count) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET count = excluded.count",
            )?;
            for (key, count) in changed {
                upsert.execute(params![key, count])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
