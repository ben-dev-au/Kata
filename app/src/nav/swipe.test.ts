// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { isBackSwipe } from "./swipe";

test("a swipe from the left edge, mostly sideways, goes back", () => {
  expect(isBackSwipe({ x: 4, y: 300 }, { x: 140, y: 320 })).toBe(true);
});

test("a swipe from inside the page, too short, or mostly up and down does not", () => {
  expect(isBackSwipe({ x: 60, y: 300 }, { x: 200, y: 300 })).toBe(false);
  expect(isBackSwipe({ x: 4, y: 300 }, { x: 40, y: 300 })).toBe(false);
  expect(isBackSwipe({ x: 4, y: 300 }, { x: 120, y: 500 })).toBe(false);
  expect(isBackSwipe({ x: 4, y: 300 }, { x: -100, y: 300 })).toBe(false);
});
