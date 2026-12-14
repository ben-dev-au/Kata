// SPDX-License-Identifier: AGPL-3.0-or-later
import { afterEach, expect, test } from "vitest";
import { agoWords } from "./ago";

const zone = process.env["TZ"];
afterEach(() => {
  if (zone === undefined) delete process.env["TZ"];
  else process.env["TZ"] = zone;
});

test("ago_counts_calendar_days", () => {
  const now = new Date(2026, 11, 14, 9, 0).getTime();
  expect(agoWords(null, now)).toBe("Never");
  expect(agoWords(now - 60_000, now)).toBe("Today");
  expect(agoWords(new Date(2026, 11, 13, 0, 30).getTime(), now)).toBe("Yesterday");
  expect(agoWords(new Date(2026, 11, 11, 23, 0).getTime(), now)).toBe("3 days ago");
});

test("ago_counts_a_day_of_25_hours_as_one", () => {
  // Sydney's clocks went back an hour early on 5 April 2026.
  process.env["TZ"] = "Australia/Sydney";
  const now = new Date(2026, 3, 6, 12, 0).getTime();
  expect(agoWords(new Date(2026, 3, 5, 0, 30).getTime(), now)).toBe("Yesterday");
  expect(agoWords(new Date(2026, 3, 4, 23, 30).getTime(), now)).toBe("2 days ago");
});

test("ago_counts_a_day_of_23_hours_as_one", () => {
  // And forward an hour early on 4 October 2026.
  process.env["TZ"] = "Australia/Sydney";
  const now = new Date(2026, 9, 5, 0, 30).getTime();
  expect(agoWords(new Date(2026, 9, 4, 0, 10).getTime(), now)).toBe("Yesterday");
  // 23 hours and 10 minutes before the day began, but two days ago.
  expect(agoWords(new Date(2026, 9, 3, 23, 50).getTime(), now)).toBe("2 days ago");
});
