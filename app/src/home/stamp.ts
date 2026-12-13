// SPDX-License-Identifier: AGPL-3.0-or-later
// The date as a rubber stamp shows it, and as a screen reader says it.

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

function dayName(date: Date): string {
  return DAYS[date.getDay()] ?? "";
}

function monthName(date: Date): string {
  return MONTHS[date.getMonth()] ?? "";
}

/** `THU 3 DEC`. */
export function stampText(date: Date): string {
  return `${dayName(date).slice(0, 3)} ${String(date.getDate())} ${monthName(date).slice(0, 3)}`.toUpperCase();
}

/** `3 DEC`: a `YYYY-MM-DD` day as a small stamp, without its weekday. */
export function dayStamp(day: string): string {
  const [, month = 1, date = 1] = day.split("-").map(Number);
  return `${String(date)} ${(MONTHS[month - 1] ?? "").slice(0, 3)}`.toUpperCase();
}

/** `Thursday 3 December`. */
export function spokenDate(date: Date): string {
  return `${dayName(date)} ${String(date.getDate())} ${monthName(date)}`;
}
