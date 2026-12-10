// SPDX-License-Identifier: AGPL-3.0-or-later
// The user's day as the app asks the core about it: a time zone and an
// instant. The core works out the day's date and edges and says them back;
// the app never works a day out for itself.
import type { Day } from "../core/api";
import { deviceZone } from "../core/zoned";

const DAY_MS = 86_400_000;

/**
 * The time zone days are counted in: the device's, or UTC while the core
 * doesn't know the device's zone (`refused`, as it named it). Only the
 * core judges a zone; the browser only names it.
 */
export function zoneInUse(refused: string | null): string {
  const zone = deviceZone();
  return zone === refused ? "UTC" : zone;
}

/** Today as the clock says now, in `zone`. */
export function dayNow(zone: string): Day {
  return { zone, now: Date.now() };
}

/** Today in the device's time zone, as the clock says now. */
export function todayHere(): Day {
  return dayNow(deviceZone());
}

/** The local date `day` (days since 1970), as a `Date` at noon on it here, for words that name it. */
export function calendarDate(day: number): Date {
  const utc = new Date(day * DAY_MS);
  return new Date(utc.getUTCFullYear(), utc.getUTCMonth(), utc.getUTCDate(), 12);
}

/**
 * What the app says while the core doesn't know the device's time zone,
 * `zone`, as it named it: none, or `Etc/Unknown`, means the device can't tell.
 */
export function unknownZoneWords(zone: string): string {
  const untold = zone.trim() === "" || zone.toLowerCase() === "etc/unknown";
  const which = untold ? "Kata can't tell this device's time zone" : `Kata doesn't know this device's time zone, ${zone}`;
  return `${which}, so your days run from midnight UTC. Check the time zone in the device's settings, or update Kata.`;
}
