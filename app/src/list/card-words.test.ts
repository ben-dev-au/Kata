// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { dueWords, knownWords } from "./card-words";

const now = new Date(2026, 11, 14, 9, 0).getTime();
const on = (day: number, hour = 12) => new Date(2026, 11, day, hour).getTime();

test("due_says_the_day_it_comes_round", () => {
  const due = (at: number | null, suspended = false) => dueWords({ due: at, suspended }, now);
  expect(due(null)).toBe("Not yet");
  expect(due(on(9)), "overdue is due today").toBe("Today");
  expect(due(on(14, 23))).toBe("Today");
  expect(due(on(15, 0))).toBe("Tomorrow");
  expect(due(on(18))).toBe("In 4 days");
  expect(due(null, true)).toBe("Suspended");
  expect(dueWords({ due: null, suspended: false }, now, true)).toBe("Archived");
});

test("how_well_known_says_how_long_it_would_be_remembered", () => {
  expect(knownWords(null)).toBe("Not yet");
  expect(knownWords(0)).toBe("Under a day");
  expect(knownWords(1)).toBe("1 day");
  expect(knownWords(45)).toBe("45 days");
  expect(knownWords(90)).toBe("3 months");
  expect(knownWords(725)).toBe("24 months");
  expect(knownWords(730)).toBe("2 years");
  expect(knownWords(800)).toBe("2 years");
});
