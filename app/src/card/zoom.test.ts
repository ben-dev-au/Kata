// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, it } from "vitest";
import { MOST, moved, onPart, WHOLE, zoomed } from "./zoom";

it("keeps the point under the fingers where it is", () => {
  const view = zoomed(WHOLE, 2, 0.25, 0.75);
  expect(view).toEqual({ z: 2, x: -0.25, y: -0.75 });
  // The picture's own quarter point still shows a quarter of the way across.
  expect(view.x + 0.25 * view.z).toBeCloseTo(0.25);
  expect(zoomed(view, 0.5, 0.25, 0.75)).toEqual(WHOLE);
});

it("never zooms out past the whole picture, nor in past the most", () => {
  expect(zoomed(WHOLE, 0.2, 0.5, 0.5)).toEqual(WHOLE);
  expect(zoomed(WHOLE, 100, 0.5, 0.5).z).toBe(MOST);
});

it("never shows past the picture's edge", () => {
  const view = zoomed(WHOLE, 2, 0.5, 0.5);
  expect(moved(view, 5, 5)).toEqual({ z: 2, x: 0, y: 0 });
  expect(moved(view, -5, -5)).toEqual({ z: 2, x: -1, y: -1 });
  expect(moved(WHOLE, 0.3, 0.3)).toEqual(WHOLE);
});

it("goes to a part, kept in the middle where the edge allows", () => {
  expect(onPart(0.5, 0.5)).toEqual({ z: 2, x: -0.5, y: -0.5 });
  expect(onPart(0, 1)).toEqual({ z: 2, x: 0, y: -1 });
});
