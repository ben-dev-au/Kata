// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, it } from "vitest";
import { bring, keyed, MOST, moved, onPart, pinched, WHOLE, within, zoomed } from "./zoom";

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

it("moves with the fingers as it zooms, stopping at the edge only once both are done", () => {
  const view = pinched({ z: 2, x: 0, y: 0 }, 0.75, { x: 0.4, y: 0 }, { x: 0.2, y: 0 });
  expect(view.z).toBe(1.5);
  expect(view.x).toBeCloseTo(-0.1);
  expect(pinched(WHOLE, 2, { x: 0.25, y: 0.75 }, { x: 0.25, y: 0.75 })).toEqual(zoomed(WHOLE, 2, 0.25, 0.75));
});

it("shows more of a very wide picture as it is enlarged, up to the room there is", () => {
  const room = { x: 1, y: 10 };
  // Its height fits the frame until it is ten times as high.
  expect(zoomed(WHOLE, 4, 0.5, 0.5, room)).toEqual({ z: 4, x: -1.5, y: 0 });
  expect(onPart(0.5, 0.5, room)).toEqual({ z: MOST, x: 0.5 - MOST / 2, y: 0 });
});

it("goes to a box out of sight, and stays for one in it", () => {
  const view = { z: 4, x: 0, y: 0 };
  const box = (left: number) => ({ left, top: 0.1, width: 0.05, height: 0.05 });
  expect(bring(view, box(0.1))).toEqual(view);
  expect(bring(view, box(0.8)).x).toBeCloseTo(-2.8);
  expect(bring(WHOLE, box(0.8))).toEqual(WHOLE);
});

it("is moved and zoomed by keys", () => {
  const view = { z: 2, x: -0.5, y: -0.5 };
  expect(keyed(view, "ArrowRight")?.x).toBeCloseTo(-0.7);
  expect(keyed(view, "ArrowUp")?.y).toBeCloseTo(-0.3);
  expect(keyed(view, "+")?.z).toBe(3);
  expect(keyed(view, "-")?.z).toBeCloseTo(4 / 3);
  // Whole, there is nowhere to go: the key is the page's.
  expect(keyed(WHOLE, "ArrowRight")).toBeNull();
  expect(keyed(view, "a")).toBeNull();
});

it("leaves no gap when the frame's room changes, and moves nothing that fits", () => {
  const view = { z: 2, x: -0.5, y: -0.5 };
  expect(within(view, { x: 1, y: 2 })).toEqual({ z: 2, x: -0.5, y: 0 });
  expect(within(view, { x: 1, y: 1 })).toEqual(view);
});
