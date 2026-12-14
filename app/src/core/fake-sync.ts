// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Sync's state in words, as the app's `sync::status::line` gives them, so
 * the made-up library shows each state as the app would.
 */
import type { SyncState } from "./api";

const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

function ago(then: number, now: number): string {
  const gone = Math.max(0, now - then);
  const count = (n: number, unit: string) => (n === 1 ? `1 ${unit} ago` : `${String(n)} ${unit}s ago`);
  if (gone < MINUTE_MS) return "just now";
  if (gone < HOUR_MS) return count(Math.floor(gone / MINUTE_MS), "minute");
  if (gone < DAY_MS) return count(Math.floor(gone / HOUR_MS), "hour");
  return count(Math.floor(gone / DAY_MS), "day");
}

export function syncLine(state: SyncState, lastOkMs: number | null, now: number): string {
  switch (state.kind) {
    case "off":
      return "Not syncing. This library is on this device only.";
    case "starting":
      return "Starting sync";
    case "waitingForIcloud":
      return "Waiting for iCloud";
    case "syncing":
      return state.claimed > 0 ? `Syncing: ${String(state.applied)} of ${String(state.claimed)} changes` : "Syncing";
    case "synced":
      return lastOkMs === null ? "Synced" : `Synced ${ago(lastOkMs, now)}`;
    case "waiting":
      return "Waiting for changes from your other devices to arrive";
    case "newerKata":
      return "Kata on another device is newer. Update Kata to keep syncing.";
    case "damaged":
      return `The sync folder's ${state.file} can't be read, so this device takes changes in but sends none. Your other devices may still read it.`;
    case "notDownloaded":
      return `The sync folder's ${state.file} hasn't downloaded to this device. Download it (in Finder, Download Now) to keep syncing.`;
    case "folderGone":
      return "The sync folder is missing, or looks new. Choose Use this folder to start it again, or choose another.";
    case "diskFull":
      return "This device is out of space, so sync is paused. Every change is kept here and syncs once there's room.";
    case "failed":
      return "Sync stopped for now and tries again shortly. Every change is kept here.";
  }
}
