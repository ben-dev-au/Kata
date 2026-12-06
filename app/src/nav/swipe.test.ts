// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { isBackSwipe, onBackSwipe } from "./swipe";

test("a swipe from the left edge, mostly sideways, goes back", () => {
  expect(isBackSwipe({ x: 4, y: 300 }, { x: 140, y: 320 })).toBe(true);
});

test("a swipe from inside the page, too short, or mostly up and down does not", () => {
  expect(isBackSwipe({ x: 60, y: 300 }, { x: 200, y: 300 })).toBe(false);
  expect(isBackSwipe({ x: 4, y: 300 }, { x: 40, y: 300 })).toBe(false);
  expect(isBackSwipe({ x: 4, y: 300 }, { x: 120, y: 500 })).toBe(false);
  expect(isBackSwipe({ x: 4, y: 300 }, { x: -100, y: 300 })).toBe(false);
});

function pointer(type: string, pointerId: number, x: number, y = 300): Event {
  return Object.assign(new Event(type), { pointerId, pointerType: "touch", clientX: x, clientY: y });
}

test("a second finger neither starts a swipe nor ends the first finger's", () => {
  const element = document.createElement("div");
  let backs = 0;
  const undo = onBackSwipe(element, () => (backs += 1));
  // The first finger starts mid-page; a second touches the edge; the first
  // lifts far to the right. Nothing swiped from the edge.
  element.dispatchEvent(pointer("pointerdown", 1, 150));
  element.dispatchEvent(pointer("pointerdown", 2, 4));
  element.dispatchEvent(pointer("pointerup", 1, 260));
  expect(backs).toBe(0);
  // A finger that starts at the edge swipes back, whatever another does.
  element.dispatchEvent(pointer("pointerup", 2, 4));
  element.dispatchEvent(pointer("pointerdown", 3, 4));
  element.dispatchEvent(pointer("pointerdown", 4, 200));
  element.dispatchEvent(pointer("pointerup", 4, 200));
  element.dispatchEvent(pointer("pointerup", 3, 140));
  expect(backs).toBe(1);
  undo();
});
