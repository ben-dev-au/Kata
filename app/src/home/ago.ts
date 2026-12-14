// SPDX-License-Identifier: AGPL-3.0-or-later
// How long ago something happened, in the device's calendar days.

const DAY_MS = 86_400_000;
const n = (count: number) => count.toLocaleString("en-AU");

/** Local midnight before `at`. */
function midnight(at: number): number {
  const d = new Date(at);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Calendar days from `at` to `now`: 0 on the same day. A day of 23 or 25 hours counts as one. */
export function daysAgo(at: number, now: number): number {
  return Math.max(0, Math.round((midnight(now) - midnight(at)) / DAY_MS));
}

/** "Today", "Yesterday", "3 days ago" or, for never, "Never". */
export function agoWords(at: number | null, now: number): string {
  if (at === null) return "Never";
  const days = daysAgo(at, now);
  return days === 0 ? "Today" : days === 1 ? "Yesterday" : `${n(days)} days ago`;
}
