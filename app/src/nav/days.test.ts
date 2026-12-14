// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { clockWords, dateWords, dayWords } from "./days";

test("days_are_today_yesterday_a_weekday_or_a_date", () => {
  // 20801 is Monday 14 December 2026.
  expect(dayWords(20801, 20801)).toBe("Today");
  expect(dayWords(20800, 20801)).toBe("Yesterday");
  expect(dayWords(20802, 20801)).toBe("Tomorrow");
  expect(dayWords(20804, 20801)).toBe("Thu");
  expect(dayWords(20790, 20801)).toBe("3 Dec");
});

test("clock_words_use_the_24_hour_clock", () => {
  expect(clockWords(new Date(2026, 11, 14, 10, 0).getTime())).toBe("10:00");
  expect(clockWords(new Date(2026, 11, 14, 0, 5).getTime())).toBe("00:05");
  expect(clockWords(new Date(2026, 11, 14, 23, 0).getTime())).toBe("23:00");
});

test("a_utc_date_reads_day_month_year", () => {
  expect(dateWords("2026-12-14")).toBe("14 Dec 2026");
  expect(dateWords("2027-01-05")).toBe("5 Jan 2027");
  expect(dateWords("not a date")).toBe("not a date");
});
