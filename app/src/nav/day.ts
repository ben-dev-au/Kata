// SPDX-License-Identifier: AGPL-3.0-or-later
// The user's day, in their own time zone.
import type { DayInfo } from "../core/api";

/** The local midnight that starts `now`'s day. */
export function startOfDay(now: Date): Date {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate());
}

/** The local midnight that starts today. */
export function today(): Date {
  return startOfDay(new Date(Date.now()));
}

/** Milliseconds from now to the next local midnight (a short or long day included). */
export function untilMidnight(): number {
  const now = new Date(Date.now());
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime();
}

/** `now`'s day as the core takes it: its start, the next day's start and its date. */
export function dayInfo(now: Date): DayInfo {
  const start = startOfDay(now);
  const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return {
    dayStart: start.getTime(),
    nextDayStart: next.getTime(),
    localDay: Math.round(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / 86_400_000),
  };
}

/** Today, as the core takes it. */
export function todayInfo(): DayInfo {
  return dayInfo(new Date(Date.now()));
}
