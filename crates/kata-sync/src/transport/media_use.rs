// SPDX-License-Identifier: AGPL-3.0-or-later
//! Images no card uses, through the folder (decision 72). Once a day each
//! install writes `media-use/<install>-<yyyy-mm-dd>.json`, the names its
//! cards use, and removes its older ones. Pressing Remove on a device writes
//! `media-remove/<install>-<ms>.json`, each name removed there with the day
//! it was first unused. A name leaves the folder's `media/` only once it is
//! in such a mark, has been unused 30 days, and no use file of the last 30
//! days names it: a device gone longer holds nothing, and nothing goes
//! without someone asking.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;

use kata_core::store::media::MEDIA_DIR;
use kata_core::store::{KEPT_DAYS, Library};
use serde::{Deserialize, Serialize};

use super::{FolderTransport, SyncError, SyncReport, count_wait, failed, is_passing};
use crate::backup::{Day, day_of};
use crate::folder::{Folder, Listed};
use crate::format::{MAX_FILE, is_copy_mark};

/// Where each device notes the names its cards use.
pub const USE_DIR: &str = "media-use";
/// Where each Remove press is marked.
pub const REMOVE_DIR: &str = "media-remove";

/// One device's note of the names its cards use, on a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaUse {
    /// The day it was written.
    pub day: Day,
    /// The stored files' names its cards used then.
    pub names: Vec<String>,
}

/// Of the names `marked` removed, each with the day it was first unused,
/// those that may leave the folder `today`: unused 30 days or more, and
/// named by no use file of the last 30 days (one from a clock ahead counts).
#[must_use]
pub fn removable<S: BuildHasher>(
    uses: &[MediaUse],
    today: Day,
    marked: &HashMap<String, Day, S>,
) -> Vec<String> {
    let held: HashSet<&str> = uses
        .iter()
        .filter(|u| today.since(u.day) < KEPT_DAYS)
        .flat_map(|u| u.names.iter().map(String::as_str))
        .collect();
    let mut names: Vec<String> = marked
        .iter()
        .filter(|&(name, &since)| today.since(since) >= KEPT_DAYS && !held.contains(name.as_str()))
        .map(|(name, _)| name.clone())
        .collect();
    names.sort_unstable();
    names
}

#[derive(Serialize, Deserialize)]
struct UseFile {
    names: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct RemoveFile {
    /// Each name removed, with the day (`yyyy-mm-dd`) it was first unused.
    names: BTreeMap<String, String>,
}

/// The day a use file's name is for, a provider's copy mark aside. One
/// whose day can't be read counts as today's: it holds what it names.
fn use_day(name: &str, today: Day) -> Day {
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let stem = match stem.split_once(' ') {
        Some((main, mark)) if is_copy_mark(mark) => main,
        _ => stem,
    };
    stem.len().checked_sub(10).and_then(|at| stem.get(at..)).and_then(Day::parse).unwrap_or(today)
}

/// What a round could read of the folder's notes.
enum Read<T> {
    All(Vec<T>),
    /// Some file isn't readable yet: nothing is removed this round.
    Waiting,
}

impl<F: Folder> FolderTransport<F> {
    /// Mark what was removed here, and once a day note the names this
    /// library's cards use and remove from the folder what may go.
    ///
    /// # Errors
    /// Only a full folder, as for any write.
    pub(super) fn media_use(
        &mut self,
        library: &mut Library,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let me = self.note_writer(library);
        let now = self.wall.now_ms();
        let today = day_of(now);
        self.mark_removed(&me, library, now, report)?;
        let listed = match self.folder.list(USE_DIR) {
            Ok(listed) => listed,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                count_wait(is_passing(&e), report);
                return Ok(());
            }
        };
        let own = format!("{me}-");
        let file = format!("{own}{today}.json");
        if listed.iter().any(|l| l.name == file) {
            return Ok(());
        }
        let Ok(used) = library.media_in_use() else {
            report.skipped += 1;
            return Ok(());
        };
        let mut names: Vec<String> = used.into_iter().collect();
        names.sort_unstable();
        let bytes = serde_json::to_vec(&UseFile { names: names.clone() }).map_err(std::io::Error::other)?;
        match self.folder.create(&format!("{USE_DIR}/{file}"), &bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return failed(e, report),
        }
        for old in listed.iter().filter(|l| l.name.starts_with(&own)) {
            // Gone already, or failing for a moment: tried again tomorrow.
            let _ = self.folder.remove(&format!("{USE_DIR}/{}", old.name));
        }
        // Another install's note past its 30 days holds nothing, so it isn't
        // read; one twice that old is from an install long gone, and goes.
        let (others, past): (Vec<&Listed>, Vec<&Listed>) = listed
            .iter()
            .filter(|l| !l.name.starts_with(&own))
            .partition(|l| today.since(use_day(&l.name, today)) < KEPT_DAYS);
        for old in past.iter().filter(|l| today.since(use_day(&l.name, today)) >= 2 * KEPT_DAYS) {
            let _ = self.folder.remove(&format!("{USE_DIR}/{}", old.name));
        }
        self.clean_folder(&me, today, MediaUse { day: today, names }, &others, report);
        Ok(())
    }

    /// The name this device's notes and marks go by: its install's, which
    /// outlives each opening, else this opening's writer.
    fn note_writer(&self, library: &Library) -> String {
        self.install.clone().unwrap_or_else(|| library.device().to_string())
    }

    /// Write a mark for what was removed here since the last round.
    fn mark_removed(
        &self,
        me: &str,
        library: &mut Library,
        now: i64,
        report: &mut SyncReport,
    ) -> Result<(), SyncError> {
        let Ok(removed) = library.removed_media() else {
            report.skipped += 1;
            return Ok(());
        };
        if removed.is_empty() {
            return Ok(());
        }
        let names: BTreeMap<String, String> =
            removed.iter().map(|(name, &day)| (name.clone(), Day::from_number(day).to_string())).collect();
        let bytes = serde_json::to_vec(&RemoveFile { names }).map_err(std::io::Error::other)?;
        match self.folder.create(&format!("{REMOVE_DIR}/{me}-{now}.json"), &bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return failed(e, report),
        }
        let names: Vec<String> = removed.into_keys().collect();
        if library.forget_removed_media(&names).is_err() {
            report.skipped += 1;
        }
        Ok(())
    }

    /// Remove from the folder what may go, and this device's marks whose
    /// names are all gone. Anything unreadable leaves everything in place.
    fn clean_folder(
        &self,
        me: &str,
        today: Day,
        mine: MediaUse,
        others: &[&Listed],
        report: &mut SyncReport,
    ) {
        let Ok(marks) = self.folder.list(REMOVE_DIR) else { return };
        if marks.is_empty() {
            return;
        }
        let Read::All(read) = self.read_all(REMOVE_DIR, &marks.iter().collect::<Vec<_>>(), report) else {
            return;
        };
        let mut marked: HashMap<String, Day> = HashMap::new();
        let mut own_marks: Vec<(&str, Vec<String>)> = Vec::new();
        for (listed, bytes) in &read {
            let Ok(mark) = serde_json::from_slice::<RemoveFile>(bytes) else { continue };
            for (name, day) in &mark.names {
                // The latest day any device first saw it unused.
                let day = Day::parse(day).unwrap_or(today);
                marked.entry(name.clone()).and_modify(|d| *d = (*d).max(day)).or_insert(day);
            }
            if listed.starts_with(&format!("{me}-")) {
                own_marks.push((listed, mark.names.into_keys().collect()));
            }
        }
        let Read::All(read) = self.read_all(USE_DIR, others, report) else { return };
        let mut uses = vec![mine];
        for (name, bytes) in &read {
            // An unreadable note can't be trusted to hold nothing.
            let Ok(file) = serde_json::from_slice::<UseFile>(bytes) else { return };
            uses.push(MediaUse { day: use_day(name, today), names: file.names });
        }
        let Ok(there) = self.folder.list(MEDIA_DIR) else { return };
        let mut there: HashSet<String> = there.into_iter().map(|l| l.name).collect();
        for name in removable(&uses, today, &marked) {
            if there.contains(&name) && self.folder.remove(&format!("{MEDIA_DIR}/{name}")).is_ok() {
                there.remove(&name);
            }
        }
        for (file, names) in own_marks {
            if names.iter().all(|name| !there.contains(name)) {
                let _ = self.folder.remove(&format!("{REMOVE_DIR}/{file}"));
            }
        }
    }

    /// Every listed file under `dir`, read whole, or `Waiting` if any isn't
    /// readable yet.
    fn read_all(&self, dir: &str, listed: &[&Listed], report: &mut SyncReport) -> Read<(String, Vec<u8>)> {
        let mut read = Vec::with_capacity(listed.len());
        for entry in listed {
            let path = format!("{dir}/{}", entry.name);
            if !entry.ready {
                let _ = self.folder.request(&path);
                count_wait(true, report);
                return Read::Waiting;
            }
            match self.folder.read(&path, MAX_FILE) {
                Ok(bytes) => read.push((entry.name.clone(), bytes)),
                Err(e) => {
                    count_wait(is_passing(&e), report);
                    return Read::Waiting;
                }
            }
        }
        Read::All(read)
    }
}
