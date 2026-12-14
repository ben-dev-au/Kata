// SPDX-License-Identifier: AGPL-3.0-or-later
// Days and hours said as people say them, for Stats and Rewind.

const DAY_MS = 86_400_000;

/** `day` (days since 1970) said from `today`: "Today", "Yesterday", "Tomorrow", a weekday within the week, else the date ("3 Dec"). */
export function dayWords(day: number, today: number): string {
  const away = day - today;
  if (away === 0) return "Today";
  if (away === -1) return "Yesterday";
  if (away === 1) return "Tomorrow";
  const date = new Date(day * DAY_MS);
  if (Math.abs(away) < 7) return date.toLocaleDateString("en-AU", { weekday: "short", timeZone: "UTC" });
  return date.toLocaleDateString("en-AU", { day: "numeric", month: "short", timeZone: "UTC" });
}

/** The local time `ms` falls at, as a 24-hour clock shows it ("10:00"). */
export function clockWords(ms: number): string {
  return new Date(ms).toLocaleTimeString("en-AU", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
}
