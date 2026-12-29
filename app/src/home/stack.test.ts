// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { roomFor, stackOf } from "./stack";

const ID = "00000000-0000-4000-8000-000000000001";

test("sheets follow what is due, one to four", () => {
  const sheets = [0, 1, 4, 5, 8, 9, 16, 40, 5_000].map((due) => stackOf(ID, { due, mastered: 0, total: 100 }).sheets.length);
  expect(sheets).toEqual([0, 1, 1, 2, 2, 3, 4, 4, 4]);
});

test("a stack thickens with what is due, up to a limit", () => {
  const pad = (due: number) => stackOf(ID, { due, mastered: 0, total: 100 }).pad;
  expect(pad(0)).toBe(0);
  expect(pad(1)).toBeLessThan(pad(9));
  expect(pad(9)).toBeLessThan(pad(40));
  expect(pad(100_000)).toBe(18);
});

test("the same deck stacks the same way every time", () => {
  const counts = { due: 12, mastered: 3, total: 40 };
  expect(stackOf(ID, counts)).toEqual(stackOf(ID, counts));
  expect(stackOf(ID, counts)).not.toEqual(stackOf(ID.replace(/1$/, "2"), counts));
});

test("a mastered deck stacks neatly, an unmastered one loosely", () => {
  const spread = (mastered: number) => {
    const stack = stackOf(ID, { due: 16, mastered, total: 40 });
    return Math.max(...stack.sheets.map((s) => Math.abs(s.x) + Math.abs(s.lift)), Math.abs(stack.tilt));
  };
  expect(spread(40)).toBe(0);
  expect(spread(0)).toBeGreaterThan(spread(30));
});

test("offsets stay small enough not to cover a neighbour", () => {
  for (let n = 0; n < 200; n += 1) {
    const stack = stackOf(`deck-${String(n)}`, { due: 40, mastered: 0, total: 40 });
    for (const sheet of stack.sheets) {
      expect(Math.abs(sheet.x)).toBeLessThanOrEqual(8);
      expect(Math.abs(sheet.lift)).toBeLessThanOrEqual(9);
      expect(sheet.y).toBeLessThanOrEqual(stack.pad);
    }
    expect(Math.abs(stack.tilt)).toBeLessThanOrEqual(3.5);
  }
});

test("a pile's room holds its furthest corner each way", () => {
  expect(roomFor({ sheets: [], pad: 0, tilt: 0 })).toBe("0.0px 0 calc(0.0px + var(--space-head))");
  expect(roomFor({ sheets: [{ x: 0, y: 6, lift: -8 }, { x: 0, y: 3, lift: 4 }], pad: 6, tilt: 1 })).toBe("2.0px 0 calc(14.0px + var(--space-head))");
  expect(roomFor({ sheets: [{ x: 0, y: 6, lift: 1 }], pad: 6, tilt: -3 })).toBe("3.0px 0 calc(7.0px + var(--space-head))");
});
