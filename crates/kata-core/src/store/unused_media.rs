// SPDX-License-Identifier: AGPL-3.0-or-later
//! Stored files no card names (decision 72): listed with their size, and
//! removed here only when asked, each still unused at that moment. A card
//! deleted in the last 30 days still names its files, since restoring it
//! would want them back; and a file kept or kept again in the last day is
//! left alone, since a card being written may be about to name it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;

use rusqlite::params;

use super::Library;
use super::media::named_media;
use super::organise::KEPT_DAYS;
use crate::Result;
use crate::error::CoreError;
use crate::scheduler::DAY_MS;

/// A stored file no card names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnusedMedia {
    /// The file's name, `<sha-256>.<extension>`.
    pub name: String,
    /// Its size on disk.
    pub bytes: u64,
}

impl UnusedMedia {
    /// Whether it is an image, not a long field kept beside a card.
    #[must_use]
    pub fn is_image(&self) -> bool {
        super::media::is_image_name(&self.name)
    }
}

/// The first 8 bytes of a clock key at `wall_ms`: a stored key sorts at or
/// after it exactly when its reading is at or after `wall_ms`.
fn key_from(wall_ms: i64) -> [u8; 8] {
    (wall_ms.cast_unsigned() ^ (1 << 63)).to_be_bytes()
}

impl Library {
    /// The stored files no card names, live or deleted in the last 30 days,
    /// and not kept in the last day, sorted by name. Notes the day each was first seen unused here, and
    /// forgets it once a card names it again.
    ///
    /// # Errors
    /// Database errors, or `Io` if the files can't be read.
    pub fn unused_media(&self) -> Result<Vec<UnusedMedia>> {
        let unused = self.unused_names()?;
        let today = self.wall.now_ms().div_euclid(DAY_MS);
        let tx = self.conn.unchecked_transaction()?;
        {
            let noted: Vec<String> = tx
                .prepare_cached("SELECT name FROM media_unused_since WHERE removed = 0")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut forget = tx.prepare_cached("DELETE FROM media_unused_since WHERE name = ?1")?;
            for name in noted.iter().filter(|name| !unused.contains(name.as_str())) {
                forget.execute(params![name])?;
            }
            let mut note =
                tx.prepare_cached("INSERT OR IGNORE INTO media_unused_since (name, day) VALUES (?1, ?2)")?;
            for name in &unused {
                note.execute(params![name, today])?;
            }
        }
        tx.commit()?;
        let mut found = Vec::with_capacity(unused.len());
        for name in unused {
            let Some(path) = self.media_file(&name) else { continue };
            match fs::metadata(path) {
                Ok(meta) => found.push(UnusedMedia { name, bytes: meta.len() }),
                // Gone since the names were read: nothing to list.
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        found.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    /// The day (days since 1970, UTC) each stored file was first seen
    /// unused here, as [`Library::unused_media`] last noted.
    ///
    /// # Errors
    /// Database errors.
    pub fn media_unused_since(&self) -> Result<HashMap<String, i64>> {
        self.unused_days(false)
    }

    /// Each stored file removed here that sync has yet to mark in the
    /// folder, with the day it was first seen unused here.
    ///
    /// # Errors
    /// Database errors.
    pub fn removed_media(&self) -> Result<HashMap<String, i64>> {
        self.unused_days(true)
    }

    /// Forgets `names` as removed here, once sync has marked them.
    ///
    /// # Errors
    /// Database errors.
    pub fn forget_removed_media(&mut self, names: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut forget =
                tx.prepare_cached("DELETE FROM media_unused_since WHERE name = ?1 AND removed = 1")?;
            for name in names {
                forget.execute(params![name])?;
            }
        }
        Ok(tx.commit()?)
    }

    fn unused_days(&self, removed: bool) -> Result<HashMap<String, i64>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT name, day FROM media_unused_since WHERE removed = ?1")?;
        let rows = stmt.query_map(params![removed], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Removes each of `names` from this device's files if it is a stored
    /// file no card names at this moment, not kept in the last day;
    /// anything else is left alone.
    /// Returns the bytes freed. Done holding the write lock, so no card
    /// naming a file can arrive between the check and the delete; each
    /// removal is recorded before its file goes, and kept if a later one
    /// fails, so sync always learns of what was removed.
    ///
    /// # Errors
    /// Database errors, or `Io` if a file can't be removed.
    pub fn remove_media(&mut self, names: &[String]) -> Result<u64> {
        // Each file gone so far, in case the whole write is lost.
        let mut gone: Vec<&String> = Vec::new();
        let written = self.in_write(|lib| {
            let unused = lib.unused_names()?;
            let today = lib.wall.now_ms().div_euclid(DAY_MS);
            let mut freed = 0;
            for name in names.iter().filter(|name| unused.contains(name.as_str())) {
                let Some(path) = lib.media_file(name) else { continue };
                let bytes = match fs::metadata(&path) {
                    Ok(meta) => meta.len(),
                    // Gone meanwhile, by other means: nothing to remove.
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    Err(e) => return Ok((freed, Some(CoreError::from(e)))),
                };
                lib.conn.execute_batch("SAVEPOINT remove_one")?;
                let removed = (|| -> Result<()> {
                    lib.mark_removed(name, today)?;
                    Ok(fs::remove_file(&path)?)
                })();
                // A file that went keeps its record, whatever failed: a
                // removal that succeeded counts even if the check after it
                // can't read the folder.
                let went = removed.is_ok() || matches!(path.try_exists(), Ok(false));
                let end =
                    if went { "RELEASE remove_one" } else { "ROLLBACK TO remove_one; RELEASE remove_one" };
                if went {
                    gone.push(name);
                }
                lib.conn.execute_batch(end)?;
                if let Err(e) = removed {
                    // Those removed so far stay recorded.
                    return Ok((freed, Some(e)));
                }
                freed += bytes;
            }
            Ok((freed, None))
        });
        let (freed, failed) = match written {
            Ok(done) => done,
            Err(e) => {
                // A failure that ended the whole write (a full disk, or the
                // commit itself) lost the records of files already gone:
                // written again on their own, so sync still learns of them.
                if !gone.is_empty() {
                    let today = self.wall.now_ms().div_euclid(DAY_MS);
                    let _ = self.in_write(|lib| {
                        for name in &gone {
                            lib.mark_removed(name, today)?;
                        }
                        Ok(())
                    });
                }
                return Err(e);
            }
        };
        failed.map_or(Ok(freed), Err)
    }

    /// The stored files' names cards name now: live ones, and those
    /// deleted under 30 days ago (deleting a deck deletes each of its cards,
    /// so a card's own delete is enough). A name here may have no file.
    ///
    /// # Errors
    /// Database errors.
    pub fn media_in_use(&self) -> Result<HashSet<String>> {
        let recent = key_from(self.wall.now_ms() - KEPT_DAYS * DAY_MS + 1);
        let mut stmt = self.conn.prepare_cached(
            "SELECT front, back, extra, choices FROM cards WHERE live = 1 OR deleted >= ?1",
        )?;
        let mut used: HashSet<String> = HashSet::new();
        let mut rows = stmt.query(params![&recent[..]])?;
        while let Some(row) = rows.next()? {
            for column in 0..4 {
                let text: String = row.get(column)?;
                used.extend(named_media(&text).map(str::to_owned));
            }
        }
        Ok(used)
    }

    /// Records `name` as removed here, kept with the day it was first seen
    /// unused (`today` if it wasn't), so sync tells the folder.
    fn mark_removed(&self, name: &str, today: i64) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO media_unused_since (name, day, removed) VALUES (?1, ?2, 1)
                 ON CONFLICT (name) DO UPDATE SET removed = 1",
            )?
            .execute(params![name, today])?;
        Ok(())
    }

    /// The stored files' names that no card names now, leaving out any kept or kept again
    /// in the last day: a card being written elsewhere may name it any
    /// moment (decision 156).
    fn unused_names(&self) -> Result<HashSet<String>> {
        let used = self.media_in_use()?;
        let since = self.wall.now_ms() - DAY_MS;
        Ok(self
            .media_names()?
            .into_iter()
            .filter(|name| !used.contains(name) && !self.kept_after(name, since))
            .collect())
    }

    /// Whether the stored file `name` was kept, or kept again, after
    /// `since` (ms), as `keep` stamps it.
    fn kept_after(&self, name: &str, since: i64) -> bool {
        self.media_file(name)
            .and_then(|path| fs::metadata(path).ok())
            .and_then(|meta| meta.modified().ok())
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .is_some_and(|at| i64::try_from(at.as_millis()).unwrap_or(i64::MAX) > since)
    }
}
