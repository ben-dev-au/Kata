// SPDX-License-Identifier: AGPL-3.0-or-later
// Sync and backups in words: how far a clock is ahead, a file's size, what
// a rewind would change, and which sync states need something done.
import type { RewindPreview, SyncState } from "../core/api";

const DAY_MS = 86_400_000;

const counted = (n: number, one: string, many: string = `${one}s`) => `${String(n)} ${n === 1 ? one : many}`;

/** Decision 97: how far a device's clock is ahead, roughly ("3 days", "1 year"). */
export function aheadWords(ms: number): string {
  const days = ms / DAY_MS;
  if (days < 14) return counted(Math.max(1, Math.round(days)), "day");
  if (days < 60) return counted(Math.round(days / 7), "week");
  if (days < 365) return counted(Math.round(days / 30.44), "month");
  return counted(Math.round(days / 365.25), "year");
}

/** A size in bytes, in the decimal units Finder shows ("2.5 MB"). */
export function sizeWords(bytes: number): string {
  if (bytes < 1000) return counted(bytes, "byte");
  const units = ["KB", "MB", "GB", "TB"] as const;
  let size = bytes / 1000;
  let unit = 0;
  while (size >= 999.95 && unit < units.length - 1) {
    size /= 1000;
    unit += 1;
  }
  const shown = size >= 100 ? Math.round(size).toString() : String(Number(size.toFixed(1)));
  return `${shown} ${units[unit] ?? "TB"}`;
}

/** What rewinding to a point would change, a line for each kind it touches. */
export function previewLines(p: RewindPreview): string[] {
  const lines = [
    p.answers > 0 && `Undoes ${counted(p.answers, "answer")}.`,
    p.restoredAnswers > 0 && `Gives back ${counted(p.restoredAnswers, "answer")} undone since.`,
    p.edits > 0 && `Sets back ${counted(p.edits, "change")} to cards, decks or collections.`,
    p.added > 0 && `Removes ${counted(p.added, "card, deck or collection", "cards, decks or collections")} made since.`,
    p.deleted > 0 && `Brings back ${counted(p.deleted, "card, deck or collection", "cards, decks or collections")} deleted since.`,
    p.settings > 0 && `Sets back ${counted(p.settings, "setting")}.`,
    p.missingImages > 0 &&
      `Can't bring back ${counted(p.missingImages, "image")}: ${p.missingImages === 1 ? "it's" : "they're"} no longer on this device.`,
  ].filter((line): line is string => line !== false);
  return lines.length > 0 ? lines : ["Nothing has changed since then."];
}

const TROUBLE: ReadonlySet<SyncState["kind"]> = new Set(["newerKata", "damaged", "notDownloaded", "folderGone", "diskFull", "failed"]);

/** The states that need something done, on this device or another. */
export function isTrouble(kind: SyncState["kind"]): boolean {
  return TROUBLE.has(kind);
}

/**
 * A sync folder no cards have come in from: it holds none yet, or some of it
 * couldn't be read. Its name is isolated, so one in a right-to-left script
 * doesn't reorder the words around it.
 */
export function noCardsLine(folder: string, unread: boolean): string {
  return `Connected to \u2068${folder}\u2069. ${unread ? "Kata couldn't read everything there, so some cards may be missing." : "No cards there yet."}`;
}
