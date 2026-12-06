// SPDX-License-Identifier: AGPL-3.0-or-later
// Back by swiping from the left edge, as on the phone's own apps.

export interface Point {
  readonly x: number;
  readonly y: number;
}

/** How close to the left edge a swipe must start. */
const EDGE = 24;
/** How far right it must travel. */
const DISTANCE = 80;

export function isBackSwipe(start: Point, end: Point): boolean {
  const across = end.x - start.x;
  return start.x <= EDGE && across >= DISTANCE && Math.abs(end.y - start.y) < across / 2;
}

/** Call `back` on each back swipe over `element`; returns the undo. */
export function onBackSwipe(element: HTMLElement, back: () => void): () => void {
  // Only the first finger down is followed, until it lifts: others touching
  // meanwhile neither start a swipe nor end it.
  let start: (Point & { readonly id: number }) | null = null;
  const down = (event: PointerEvent) => {
    if (start === null && event.pointerType === "touch") {
      start = { id: event.pointerId, x: event.clientX, y: event.clientY };
    }
  };
  const up = (event: PointerEvent) => {
    if (start?.id !== event.pointerId) {
      return;
    }
    if (isBackSwipe(start, { x: event.clientX, y: event.clientY })) {
      back();
    }
    start = null;
  };
  const cancel = (event: PointerEvent) => {
    if (start?.id === event.pointerId) {
      start = null;
    }
  };
  element.addEventListener("pointerdown", down);
  element.addEventListener("pointerup", up);
  element.addEventListener("pointercancel", cancel);
  return () => {
    element.removeEventListener("pointerdown", down);
    element.removeEventListener("pointerup", up);
    element.removeEventListener("pointercancel", cancel);
  };
}
