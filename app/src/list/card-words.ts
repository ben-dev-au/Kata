// SPDX-License-Identifier: AGPL-3.0-or-later
// A list's columns in words.
import type { BrowseRow } from "../core/api";
import { daysAgo } from "../home/ago";

const n = (count: number) => count.toLocaleString("en-AU");

/** When a card is next asked, in the device's calendar days: "Today" for one due already. One in an archived deck isn't. */
export function dueWords({ due, suspended }: Pick<BrowseRow, "due" | "suspended">, now: number, archived = false): string {
  if (suspended) return "Suspended";
  if (archived) return "Archived";
  if (due === null) return "Not yet";
  const days = daysAgo(now, due);
  return days === 0 ? "Today" : days === 1 ? "Tomorrow" : `In ${n(days)} days`;
}

/** How long a card would be remembered for: "Not yet" when never studied. */
export function knownWords(days: number | null): string {
  if (days === null) return "Not yet";
  if (days < 1) return "Under a day";
  if (days < 60) return days === 1 ? "1 day" : `${String(days)} days`;
  const months = Math.floor(days / 30);
  return days < 730 ? `${String(months)} months` : `${n(Math.floor(days / 365))} years`;
}
