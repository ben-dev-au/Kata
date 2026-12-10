// SPDX-License-Identifier: AGPL-3.0-or-later
// Local days in a named time zone, from the browser's copy of the official
// time zone database (`Intl`), as the core works them out from its own: the
// made-up library counts days with these. The app itself takes every day
// from the core it asks. Never by adding 24 hours, which is an hour out
// across a clock change.

import type { CountedDay } from "./api";

const DAY_MS = 86_400_000;
/** Further from UTC than any zone: a midnight is searched for within this of the UTC one. */
const REACH_MS = 27 * 3_600_000;

/** A clock formatter for each zone asked about, or `null` for a name `Intl` doesn't know. */
const formats = new Map<string, Intl.DateTimeFormat | null>();

function formatIn(zone: string): Intl.DateTimeFormat | null {
  let format = formats.get(zone);
  if (format === undefined) {
    try {
      format = new Intl.DateTimeFormat("en-US", {
        timeZone: zone,
        year: "numeric",
        month: "numeric",
        day: "numeric",
        hour: "numeric",
        minute: "numeric",
        second: "numeric",
        hourCycle: "h23",
      });
    } catch {
      format = null;
    }
    formats.set(zone, format);
  }
  return format;
}

function formatOrThrow(zone: string): Intl.DateTimeFormat {
  const format = formatIn(zone);
  if (format === null) {
    throw new RangeError(`no time zone is named ${JSON.stringify(zone)}`);
  }
  return format;
}

/** What the clock in `format`'s zone reads at the instant `ms`, to the second, as ms on a UTC clock. */
function wallClock(format: Intl.DateTimeFormat, ms: number): number {
  const parts = format.formatToParts(ms);
  const part = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  // Set on a date of its own, as `Date.UTC` reads years 0 to 99 as 1900 to 1999.
  const clock = new Date(0);
  clock.setUTCFullYear(part("year"), part("month") - 1, part("day"));
  clock.setUTCHours(part("hour"), part("minute"), part("second"), 0);
  return clock.getTime();
}

/** The zone's offset from UTC at the instant `ms`, in ms. */
function offsetAt(format: Intl.DateTimeFormat, ms: number): number {
  return wallClock(format, ms) - Math.floor(ms / 1000) * 1000;
}

/**
 * Whether `zone` names a time zone in the database. `Etc/Unknown`, which a
 * device gives when it can't tell, doesn't; nor does a bare offset such as
 * `+10:00`, which newer browsers take but the database never names.
 */
export function isZone(zone: string): boolean {
  return zone.toLowerCase() !== "etc/unknown" && !/^[+-]/.test(zone) && formatIn(zone) !== null;
}

/** The time zone this device is set to, by its IANA name. */
export function deviceZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

/** The local date of the instant `ms` in `zone`, as days since 1970-01-01: what the clock reads. */
export function localDay(zone: string, ms: number): number {
  return Math.floor(wallClock(formatOrThrow(zone), ms) / DAY_MS);
}

/** Each zone's day starts found so far, by zone and day. */
const starts = new Map<string, number>();

/**
 * The first moment of local day `day` (days since 1970) in `zone`, in ms:
 * the first moment the clock reads that date or later. That is its
 * midnight, or the first of two where a clock goes back across midnight,
 * or where a clock change skips midnight, the moment after the gap (01:00,
 * say).
 */
export function startOfDay(zone: string, day: number): number {
  const key = `${zone}\n${String(day)}`;
  let start = starts.get(key);
  if (start === undefined) {
    start = firstReaching(formatOrThrow(zone), day);
    starts.set(key, start);
  }
  return start;
}

/** How often the offset is looked at around a midnight: no zone changes its clock twice within it. */
const LOOK_MS = 3 * 3_600_000;

function firstReaching(format: Intl.DateTimeFormat, day: number): number {
  const midnight = day * DAY_MS;
  const looked: [number, number][] = [];
  for (let at = midnight - REACH_MS; at <= midnight + REACH_MS; at += LOOK_MS) {
    looked.push([at, offsetAt(format, at)]);
  }
  const found: number[] = [];
  // A midnight the clock reads: at some offset the zone keeps there.
  for (const offset of new Set(looked.map(([, o]) => o))) {
    if (offsetAt(format, midnight - offset) === offset) found.push(midnight - offset);
  }
  // A clock change that jumps over midnight: the first moment after it.
  for (const [n, [from, offset]] of looked.entries()) {
    const next = looked[n + 1];
    if (next === undefined || next[1] === offset) continue;
    let before = from;
    let after = next[0];
    while (after - before > 1) {
      const mid = Math.floor((before + after) / 2);
      if (offsetAt(format, mid) === offset) before = mid;
      else after = mid;
    }
    const day1 = Math.floor(wallClock(format, before) / DAY_MS);
    const day2 = Math.floor(wallClock(format, after) / DAY_MS);
    if (day1 < day && day <= day2) found.push(after);
  }
  return Math.min(...found);
}

/** A local day: its zone, its date (days since 1970), and its first moment and the next day's, in ms. */
export interface ZonedDay {
  zone: string;
  localDay: number;
  start: number;
  end: number;
}

/** `day` as the core tells it to the app. */
export function counted(day: ZonedDay): CountedDay {
  return { localDay: day.localDay, startMs: day.start, endMs: day.end };
}

/**
 * The day holding the instant `now` in `zone`: the latest whose first
 * moment has come. That is the clock's date, except where a clock goes
 * back across midnight: the repeated time after it belongs to the day the
 * clock reached first, so every instant lies in its day and days follow on.
 */
export function dayIn(zone: string, now: number): ZonedDay {
  let day = localDay(zone, now);
  while (startOfDay(zone, day + 1) <= now) day += 1;
  return { zone, localDay: day, start: startOfDay(zone, day), end: startOfDay(zone, day + 1) };
}
