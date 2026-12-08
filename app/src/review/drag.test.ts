// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { FAR, MAX_SWAY, feel, release, speed, tilt } from "./drag";

test("tint_grows_then_goes_full_at_70", () => {
  expect(FAR).toBe(70);
  expect(feel(0, true)).toEqual({ side: 0, strength: 0, far: false });
  expect(feel(4, true).side).toBe(0);
  expect(feel(35, true)).toEqual({ side: 1, strength: 0.25, far: false });
  expect(feel(-35, true)).toEqual({ side: -1, strength: 0.25, far: false });
  expect(feel(70, true)).toEqual({ side: 1, strength: 0.5, far: false });
  expect(feel(71, true)).toEqual({ side: 1, strength: 1, far: true });
  expect(feel(-200, true)).toEqual({ side: -1, strength: 1, far: true });
});

test("no_grade_before_the_answer_shows", () => {
  expect(feel(200, false)).toEqual({ side: 0, strength: 0, far: false });
  expect(release(200, false)).toBeNull();
  expect(release(-200, false)).toBeNull();
  expect(release(70, true)).toBeNull();
  expect(release(71, true)).toBe("good");
  expect(release(-71, true)).toBe("again");
});

test("tilt_follows_speed_within_six_degrees", () => {
  expect(MAX_SWAY).toBe(6);
  expect(tilt(0, 0)).toBe(0);
  expect(tilt(0, 5)).toBeCloseTo(4);
  expect(tilt(0, 500)).toBe(6);
  expect(tilt(0, -500)).toBe(-6);
  // Distance leans it a little more, as a hand would.
  expect(tilt(100, 0)).toBeCloseTo(4);
  // Speed is smoothed, so one jumpy event doesn't jerk the card.
  expect(speed(0, 10)).toBeCloseTo(3);
  expect(speed(3, 10)).toBeCloseTo(5.1);
});
