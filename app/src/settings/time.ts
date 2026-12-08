// SPDX-License-Identifier: AGPL-3.0-or-later
// Your time's choices, and its dates in words.
import type { FinalCards, Holiday } from "../core/api";

export { DAILY_MINUTES } from "../core/api";

/** The weekdays as the core numbers them (1 Monday to 7 Sunday): short and full names. */
export const WEEKDAYS: readonly (readonly [number, string, string])[] = [
  [1, "Mon", "Monday"],
  [2, "Tue", "Tuesday"],
  [3, "Wed", "Wednesday"],
  [4, "Thu", "Thursday"],
  [5, "Fri", "Friday"],
  [6, "Sat", "Saturday"],
  [7, "Sun", "Sunday"],
];

/** A choice for a study setting that is a whole number: its value and its words. */
export type NumberChoice = readonly [number, string];

function days(n: number): string {
  return n === 1 ? "1 day" : `${n} days`;
}

/** New cards a day, with no daily time. */
export const NEW_PER_DAY: readonly NumberChoice[] = [5, 10, 20, 30, 50, 100].map((n) => [n, String(n)] as const);
/** Days before a holiday its cards are offered early. */
export const EARLY_DAYS: readonly NumberChoice[] = [[0, "Off"], ...[1, 2, 3, 7].map((n) => [n, days(n)] as const)];
/** Current topics' share of the daily time, in percent. */
export const CURRENT_SHARE: readonly NumberChoice[] = [25, 50, 75].map((n) => [n, `${n}%`] as const);
/** Days a card counts as current once added. */
export const CURRENT_DAYS: readonly NumberChoice[] = [7, 14, 30].map((n) => [n, days(n)] as const);
/** Days before an assessment its deck comes first. */
export const NEAR_DAYS: readonly NumberChoice[] = [3, 5, 7, 10].map((n) => [n, `${days(n)} before`] as const);
/** The last days before an assessment, kept for review (decision 96). */
export const FINAL_DAYS: readonly NumberChoice[] = [[0, "None"], ...[1, 2, 3, 5].map((n) => [n, days(n)] as const)];
/** What those last days offer besides what's due. */
export const FINAL_CARDS: readonly (readonly [FinalCards, string])[] = [
  ["likely_forget", "Cards you'd likely forget"],
  ["every_card", "Every card"],
];

const DAY_MONTH = new Intl.DateTimeFormat("en-AU", { day: "numeric", month: "long", timeZone: "UTC" });
const FULL = new Intl.DateTimeFormat("en-AU", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });

function dateOf(text: string): Date {
  return new Date(`${text}T00:00:00Z`);
}

/** `YYYY-MM-DD` as "1 February 2027". */
export function longDate(text: string): string {
  return FULL.format(dateOf(text));
}

/** A holiday's days: "4 January to 8 January 2027", the year once when it's the same. */
export function holidayDates(holiday: Holiday): string {
  if (holiday.from === holiday.to) {
    return longDate(holiday.from);
  }
  const sameYear = holiday.from.slice(0, 4) === holiday.to.slice(0, 4);
  const start = sameYear ? DAY_MONTH.format(dateOf(holiday.from)) : longDate(holiday.from);
  return `${start} to ${longDate(holiday.to)}`;
}
