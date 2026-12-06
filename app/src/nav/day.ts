// SPDX-License-Identifier: AGPL-3.0-or-later
// The user's day, in their own time zone.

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
