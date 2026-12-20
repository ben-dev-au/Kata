// SPDX-License-Identifier: AGPL-3.0-or-later
//! How sync is going, as the page shows it: a state, and its line in words.
//! Only folder-relative file names and the folder's display name reach the
//! page; any other error's text, which can hold a path, goes to the log.

use serde::Serialize;

/// Where sync stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum SyncState {
    /// No folder chosen, or this device only.
    Off,
    /// The first round since opening hasn't finished.
    Starting,
    /// The folder isn't reachable yet while iCloud starts.
    WaitingForIcloud,
    /// A round is taking in changes: so far, of what the folder holds.
    Syncing { applied: u64, claimed: u64 },
    /// The last round finished.
    Synced,
    /// Files are downloading, or another device is asked for changes.
    Waiting,
    /// A newer Kata wrote the folder.
    NewerKata,
    /// A file sync can't do without is damaged: its folder-relative name.
    Damaged { file: String },
    /// A file sync can't do without hasn't downloaded: its name.
    NotDownloaded { file: String },
    /// The folder is gone, or one used before looks new.
    FolderGone,
    /// This device is out of space.
    DiskFull,
    /// Any other failure; tried again at the next round.
    Failed,
}

/// Decision 97: the newest change from another device dated more than a
/// day after this device's clock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockAhead {
    /// The name that device gives itself, or "another device".
    pub device: String,
    pub ahead_ms: i64,
}

/// What the page is told about sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    /// The folder's display name, never its path.
    pub folder: Option<String>,
    pub state: SyncState,
    /// The state in words, as of when it was asked for.
    pub line: String,
    pub last_ok_ms: Option<i64>,
    /// When a round last brought changes in, since sync started.
    pub brought_ms: Option<i64>,
    pub waiting: u32,
    pub asking: u32,
    /// The last round couldn't read all of the folder, so it may hold more
    /// than has come in.
    pub unread: bool,
    /// A backup's date that says some device's clock looks wrong.
    pub clock_doubt: Option<String>,
    /// Changes from before the last rewind arrived after it (decision
    /// 92): rewinding again would set them back too.
    pub offline_note: bool,
    pub clock_ahead: Option<ClockAhead>,
}

impl SyncStatus {
    /// Sync off: no folder chosen, or this device only.
    #[must_use]
    pub fn off() -> SyncStatus {
        SyncStatus {
            folder: None,
            line: line(&SyncState::Off, None, 0),
            state: SyncState::Off,
            last_ok_ms: None,
            brought_ms: None,
            waiting: 0,
            asking: 0,
            unread: false,
            clock_doubt: None,
            offline_note: false,
            clock_ahead: None,
        }
    }
}

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

/// How long ago `then` was, in words: "just now", "2 minutes ago".
fn ago(then: i64, now: i64) -> String {
    let gone = (now - then).max(0);
    let count =
        |n: i64, unit: &str| if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") };
    if gone < MINUTE_MS {
        "just now".into()
    } else if gone < HOUR_MS {
        count(gone / MINUTE_MS, "minute")
    } else if gone < DAY_MS {
        count(gone / HOUR_MS, "hour")
    } else {
        count(gone / DAY_MS, "day")
    }
}

/// The state's line, with the last good round's time for `Synced`.
#[must_use]
pub fn line(state: &SyncState, last_ok_ms: Option<i64>, now_ms: i64) -> String {
    match state {
        SyncState::Off => "Not syncing. This library is on this device only.".into(),
        SyncState::Starting => "Starting sync".into(),
        SyncState::WaitingForIcloud => "Waiting for iCloud".into(),
        SyncState::Syncing { applied, claimed } if *claimed > 0 => {
            format!("Syncing: {applied} of {claimed} changes")
        }
        SyncState::Syncing { .. } => "Syncing".into(),
        SyncState::Synced => match last_ok_ms {
            Some(at) => format!("Synced {}", ago(at, now_ms)),
            None => "Synced".into(),
        },
        SyncState::Waiting => "Waiting for changes from your other devices to arrive".into(),
        SyncState::NewerKata => "Kata on another device is newer. Update Kata to keep syncing.".into(),
        SyncState::Damaged { file } => {
            format!(
                "The sync folder's {file} can't be read, so this device takes changes in but sends none. Your other devices may still read it."
            )
        }
        SyncState::NotDownloaded { file } => format!(
            "The sync folder's {file} hasn't downloaded to this device. Download it (in Finder, Download Now) to keep syncing."
        ),
        SyncState::FolderGone => {
            "The sync folder is missing, or looks new. Choose Use this folder to start it again, or choose another.".into()
        }
        SyncState::DiskFull => {
            "This device is out of space, so sync is paused. Every change is kept here and syncs once there's room."
                .into()
        }
        SyncState::Failed => "Sync stopped for now and tries again shortly. Every change is kept here.".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn every_state() -> Vec<SyncState> {
        vec![
            SyncState::Off,
            SyncState::Starting,
            SyncState::WaitingForIcloud,
            SyncState::Syncing { applied: 3, claimed: 10 },
            SyncState::Synced,
            SyncState::Waiting,
            SyncState::NewerKata,
            SyncState::Damaged { file: "format.json".into() },
            SyncState::NotDownloaded { file: "format.json".into() },
            SyncState::FolderGone,
            SyncState::DiskFull,
            SyncState::Failed,
        ]
    }

    #[test]
    fn each_sync_error_has_its_line() {
        let lines: Vec<String> =
            every_state().iter().map(|s| line(s, Some(NOW - 2 * MINUTE_MS), NOW)).collect();
        assert_eq!(lines.iter().collect::<HashSet<_>>().len(), lines.len(), "{lines:?}");
        assert_eq!(lines[2], "Waiting for iCloud");
        assert_eq!(lines[3], "Syncing: 3 of 10 changes");
        assert_eq!(lines[4], "Synced 2 minutes ago");
        assert_eq!(lines[6], "Kata on another device is newer. Update Kata to keep syncing.");
        assert!(lines[7].contains("format.json"));
        assert!(!lines[7].contains("Delete"), "never advise deleting what other devices rely on");
        assert_eq!(line(&SyncState::Synced, Some(NOW - MINUTE_MS), NOW), "Synced 1 minute ago");
        for l in &lines {
            assert!(!l.contains('\u{2014}') && !l.contains('\u{2013}'), "{l}");
        }
    }

    #[test]
    fn synced_says_how_long_ago() {
        let synced = |gone| line(&SyncState::Synced, Some(NOW - gone), NOW);
        assert_eq!(synced(10_000), "Synced just now");
        assert_eq!(synced(MINUTE_MS), "Synced 1 minute ago");
        assert_eq!(synced(3 * HOUR_MS), "Synced 3 hours ago");
        assert_eq!(synced(DAY_MS), "Synced 1 day ago");
        assert_eq!(line(&SyncState::Synced, None, NOW), "Synced");
    }
}
