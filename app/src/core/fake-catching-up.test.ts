// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up library's catching-up estimate, on the same cases as the
// core's unit tests in `store/catching_up.rs`.
import { expect, test } from "vitest";
import { catchingUp, type Start } from "./fake-catching-up";
import { dayIn } from "./zoned";

const DAY_MS = 86_400_000;
const NOW = Date.UTC(2025, 11, 3, 1);
/** Current's due prompts' key: group 63, due. */
const CURRENT_DUE = 63 * 2;

/** An estimate's start: `n` current due prompts waiting after today, each day's time from `budget`, every answer at `ms`. */
function start(n: number, budget: (day: number) => number, ms: number, due: Start["due"] = []): Start {
  const costs = { seen: ms, again: ms, new: 25_000 };
  return {
    left: new Map([[CURRENT_DUE, n]]),
    read: [],
    offered: [],
    due,
    later: [],
    day: dayIn("UTC", NOW),
    dueBy: NOW,
    budget,
    costs,
    costsOf: () => costs,
    newWaiting: new Map(),
    ownShare: 50,
    ageing: [[], []],
    arrive: () => undefined,
    nearEnds: new Map(),
  };
}

test("a part prompt that fits is taken whole", () => {
  // 30 due prompts in four parts of 7.5, at 10 s: a day of 300 s holds them all, as one of 305 s does.
  const due = Array.from({ length: 30 }, (_, i) => ({ due: NOW - DAY_MS, last: NOW - 4 * DAY_MS, reps: 1, card: `c${String(i).padStart(2, "0")}`, ord: 0, deck: "d" }));
  expect(catchingUp(start(30, () => 305_000, 10_000, due))).toBe(catchingUp(start(30, () => 300_000, 10_000, due)));
});

test("a week too short for any prompt takes one on each day with time", () => {
  // Each prompt is dearer than a week's time: one a day with time, as the offer offers one. 35 are 31 by day 31,
  // three in the week from day 32 (four of its days are a holiday), and the last in the week after: past 39 days, today counting.
  const days = catchingUp(start(35, (n) => (n >= 33 && n <= 36 ? 0 : 60_000), 600_000));
  expect(days).toBeGreaterThan(39);
});

test("work done within a week ends on the day its share of the week's time is reached", () => {
  // One prompt, nothing but a holiday until day 38's ten minutes: answered on day 38, the 39th, today counting.
  expect(catchingUp(start(1, (n) => (n < 38 ? 0 : 600_000), 10_000))).toBe(39);
});
