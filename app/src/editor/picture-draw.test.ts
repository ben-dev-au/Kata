// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, it } from "vitest";
import { between, middleOf, movedBy, sizedBy } from "./picture-draw";

const box = { left: 0.4, top: 0.4, width: 0.2, height: 0.1, turn: 0 };
const near = (is: object, should: object) => {
  for (const [key, value] of Object.entries(should)) {
    expect((is as Record<string, number>)[key], key).toBeCloseTo(value as number, 6);
  }
};

it("draws from any corner to any other, and never off the picture", () => {
  near(between({ x: 0.6, y: 0.7 }, { x: 0.2, y: 0.5 }), { left: 0.2, top: 0.5, width: 0.4, height: 0.2 });
  near(between({ x: 0.5, y: 0.5 }, { x: 1.4, y: -0.2 }), { left: 0.5, top: 0, width: 0.5, height: 0.5 });
});

it("moves a box whole, stopping at the picture's edge", () => {
  near(movedBy(box, 0.1, -0.1), { left: 0.5, top: 0.3, width: 0.2, height: 0.1 });
  near(movedBy(box, 5, -5), { left: 0.8, top: 0, width: 0.2, height: 0.1 });
});

it("leaves one that already hangs over the edge no further over", () => {
  near(movedBy({ ...box, left: 0.95 }, 0.1, 0), { left: 0.95 });
  near(movedBy({ ...box, left: 0.95 }, -0.05, 0), { left: 0.9 });
});

it("sizes from the corner, never to nothing or off the picture", () => {
  near(sizedBy(box, 0.1, 0.1, 1), { left: 0.4, top: 0.4, width: 0.3, height: 0.2 });
  near(sizedBy(box, -5, -5, 1), { width: 0.015, height: 0.015 });
  near(sizedBy(box, 5, 5, 1), { width: 0.6, height: 0.6 });
});

it("sizes a turned box along its own sides, in the picture's shape", () => {
  // A quarter turn clockwise on a picture twice as wide as high: its width runs down, its height to the left.
  near(sizedBy({ ...box, turn: 90 }, 0, 0.1, 2), { width: 0.25, height: 0.1 });
  near(sizedBy({ ...box, turn: 90 }, -0.1, 0, 2), { width: 0.2, height: 0.3 });
});

it("puts a new box in the middle of what is seen", () => {
  near(middleOf({ z: 1, x: 0, y: 0 }), { left: 0.4, top: 0.45, width: 0.2, height: 0.1 });
  near(middleOf({ z: 2, x: -1, y: 0 }), { left: 0.7, top: 0.225, width: 0.1, height: 0.05 });
});
