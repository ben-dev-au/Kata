// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { clockWords, dayWords } from "./days";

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
