// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { SPRING_EASING, spring, springSamples } from "./spring";

test("the spring starts at 0, ends at 1, and overshoots by under 1%", () => {
  const samples = springSamples();
  expect(samples[0]).toBe(0);
  expect(samples.at(-1)).toBe(1);
  expect(Math.max(...samples)).toBeLessThan(1.01);
  expect(spring(0)).toBe(0);
  expect(spring(1)).toBe(1);
  expect(spring(0.5)).toBeGreaterThan(0.9);
  expect(spring(-1)).toBe(0);
  expect(spring(2)).toBe(1);
});

test("the CSS easing has every sample", () => {
  expect(SPRING_EASING.startsWith("linear(0.000,")).toBe(true);
  expect(SPRING_EASING.split(",").length).toBe(springSamples().length);
});
