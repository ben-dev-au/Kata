// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { ringArcs, ringParts } from "./ring";

const C = 100;
const GAP = 2;

test("the_ring_goes_done_new_due_clockwise", () => {
  expect(ringParts(2, 1, 1)).toEqual({ done: 0.5, fresh: 0.25, due: 0.25 });
  const arcs = ringArcs(ringParts(2, 1, 1), C, GAP);
  expect(arcs.map((a) => a.kind)).toEqual(["done", "fresh", "due"]);
  // Each starts where the one before began plus its share; a gap trails each.
  expect(arcs.map((a) => a.start)).toEqual([0, 50, 75]);
  expect(arcs.map((a) => a.length)).toEqual([48, 23, 23]);
});

test("a_part_with_nothing_in_it_leaves_no_arc", () => {
  const arcs = ringArcs(ringParts(0, 3, 1), C, GAP);
  expect(arcs.map((a) => [a.kind, a.start, a.length])).toEqual([
    ["fresh", 0, 73],
    ["due", 75, 23],
  ]);
});

test("a_finished_deck_is_a_closed_green_ring", () => {
  expect(ringParts(5, 0, 0)).toEqual({ done: 1, fresh: 0, due: 0 });
  // One part: no gap, so the ring closes.
  expect(ringArcs(ringParts(5, 0, 0), C, GAP)).toEqual([{ kind: "done", start: 0, length: C }]);
});

test("a_resting_deck_is_a_faint_track_and_0", () => {
  expect(ringParts(0, 0, 0)).toEqual({ done: 0, fresh: 0, due: 0 });
  expect(ringArcs(ringParts(0, 0, 0), C, GAP)).toEqual([]);
});

test("a_sliver_still_shows", () => {
  const arcs = ringArcs(ringParts(1_000, 0, 1), C, GAP);
  expect(arcs.at(-1)?.kind).toBe("due");
  expect(arcs.at(-1)?.length).toBeGreaterThan(0);
});
