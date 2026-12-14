// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { bars, dayWords, steps } from "./svg";

test("bars_stand_on_the_baseline_scaled_to_the_tallest", () => {
  const drawn = bars([0, 5, 10], { width: 32, height: 100, gap: 1 });
  expect(drawn.map((b) => b.x)).toEqual([0, 11, 22]);
  expect(drawn.map((b) => b.width)).toEqual([10, 10, 10]);
  expect(drawn.map((b) => b.height)).toEqual([0, 50, 100]);
  expect(drawn.map((b) => b.y)).toEqual([100, 50, 0]);
});

test("bars_scale_to_a_top_above_them_when_given_one", () => {
  // The next week scales to the daily time when every day is under it.
  expect(bars([5], { width: 10, height: 100, gap: 0, top: 20 }).map((b) => b.height)).toEqual([25]);
});

test("no_bars_tall_draws_nothing_tall", () => {
  expect(bars([0, 0], { width: 10, height: 100, gap: 0 }).map((b) => b.height)).toEqual([0, 0]);
});

test("mastered_steps_hold_each_count_until_it_changes_then_run_to_today", () => {
  // Day 10 to the end of today (day 14): five days across 50; counts up to 4 in 40 high.
  const drawn = steps(
    [
      [10, 2],
      [12, 4],
    ],
    { today: 14, width: 50, height: 40 },
  );
  expect(drawn.line).toBe("M0 20H20V0H50");
  expect(drawn.area).toBe("M0 20H20V0H50V40H0Z");
});

test("one_count_draws_a_level_line", () => {
  expect(steps([[14, 3]], { today: 14, width: 50, height: 40 }).line).toBe("M0 0H50");
});

test("days_are_today_yesterday_a_weekday_or_a_date", () => {
  // 20801 is Monday 14 December 2026.
  expect(dayWords(20801, 20801)).toBe("Today");
  expect(dayWords(20800, 20801)).toBe("Yesterday");
  expect(dayWords(20802, 20801)).toBe("Tomorrow");
  expect(dayWords(20804, 20801)).toBe("Thu");
  expect(dayWords(20790, 20801)).toBe("3 Dec");
});
