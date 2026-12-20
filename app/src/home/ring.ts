// SPDX-License-Identifier: AGPL-3.0-or-later
// The day's ring (decisions 129, 131 and 170): done today grey, then new blue,
// then due red, clockwise from the top, each its share of the whole.

export type RingKind = "done" | "fresh" | "due";

/** Each part's share of the ring; all 0 when there is nothing at all. */
export interface RingParts {
  done: number;
  fresh: number;
  due: number;
}

/** One arc, measured along the ring from the top: where it starts and how long it is. */
export interface RingArc {
  kind: RingKind;
  start: number;
  length: number;
}

/** The smallest arc drawn, so a part that is there never vanishes. */
const SLIVER = 0.1;

/** `done` today, `fresh` new and `due` cards as shares of the ring. */
export function ringParts(done: number, fresh: number, due: number): RingParts {
  const whole = done + fresh + due;
  if (whole <= 0) return { done: 0, fresh: 0, due: 0 };
  return { done: done / whole, fresh: fresh / whole, due: due / whole };
}

/** The arcs of a ring `circumference` round, in clockwise order, each with `gap` left after it when there is more than one. */
export function ringArcs(parts: RingParts, circumference: number, gap: number): RingArc[] {
  const order: RingKind[] = ["done", "fresh", "due"];
  const present = order.filter((kind) => parts[kind] > 0);
  const space = present.length > 1 ? gap : 0;
  let at = 0;
  return present.map((kind) => {
    const share = parts[kind] * circumference;
    const arc = { kind, start: at, length: Math.max(SLIVER, share - space) };
    at += share;
    return arc;
  });
}
