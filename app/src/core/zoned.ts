// SPDX-License-Identifier: AGPL-3.0-or-later
// Local days in a named time zone, from the browser's copy of the official
// time zone database (`Intl`), as the core works them out from its own: the
// made-up library counts days with these, and the app knows when its day
// turns. Never by adding 24 hours, which is an hour out across a clock change.

const DAY_MS = 86_400_000;
/** Further from UTC than any zone: a midnight is searched for within this of the UTC one. */
const REACH_MS = 27 * 3_600_000;

/** A date formatter for each zone asked about, or `null` for a name `Intl` doesn't know. */
const formats = new Map<string, Intl.DateTimeFormat | null>();

function formatIn(zone: string): Intl.DateTimeFormat | null {
  let format = formats.get(zone);
  if (format === undefined) {
    try {
      format = new Intl.DateTimeFormat("en-US", { timeZone: zone, year: "numeric", month: "numeric", day: "numeric" });
    } catch {
      format = null;
    }
    formats.set(zone, format);
  }
  return format;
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

/** The local date of the instant `ms` in `zone`, as days since 1970-01-01. */
export function localDay(zone: string, ms: number): number {
  const format = formatIn(zone);
  if (format === null) {
    throw new RangeError(`no time zone is named ${JSON.stringify(zone)}`);
  }
  const part = (type: string) => Number(format.formatToParts(ms).find((p) => p.type === type)?.value);
  // Set on a date of its own, as `Date.UTC` reads years 0 to 99 as 1900 to 1999.
  const date = new Date(0);
  date.setUTCFullYear(part("year"), part("month") - 1, part("day"));
  return Math.round(date.getTime() / DAY_MS);
}

/**
 * The first moment of local day `day` (days since 1970) in `zone`, in ms:
 * its midnight, or where a clock change skips midnight, the moment after
 * the gap (01:00, say). A midnight that comes twice is the first.
 */
export function startOfDay(zone: string, day: number): number {
  // The first instant whose local date is `day` or later.
  let before = day * DAY_MS - REACH_MS;
  let from = day * DAY_MS + REACH_MS;
  while (from - before > 1) {
    const mid = Math.floor((before + from) / 2);
    if (localDay(zone, mid) >= day) {
      from = mid;
    } else {
      before = mid;
    }
  }
  return from;
}

/** A local day: its zone, its date (days since 1970), and its first moment and the next day's, in ms. */
export interface ZonedDay {
  zone: string;
  localDay: number;
  start: number;
  end: number;
}

/** The day holding the instant `now` in `zone`. */
export function dayIn(zone: string, now: number): ZonedDay {
  const day = localDay(zone, now);
  return { zone, localDay: day, start: startOfDay(zone, day), end: startOfDay(zone, day + 1) };
}
