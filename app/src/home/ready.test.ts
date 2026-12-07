// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { newOffered, readyAll } from "./ready";

const deck = (dueCards: number, newCards: number, newLeft: number): DeckSummary => ({
  id: "d",
  name: "D",
  collection: null,
  due: dueCards,
  dueCards,
  new: newCards,
  total: dueCards + newCards,
  mastered: 0,
  learning: dueCards,
  unreviewed: newCards,
  reviewedToday: 0,
  newCards,
  newLeft,
});

test("new cards are capped by what the library may still begin today", () => {
  expect(newOffered(deck(0, 25, 20))).toBe(20);
  expect(newOffered(deck(0, 5, 20))).toBe(5);
  expect(newOffered(deck(0, 25, 0))).toBe(0);
});

test("the library's cap is shared, not given to each deck", () => {
  expect(readyAll([deck(3, 15, 20), deck(0, 15, 20)])).toEqual({ cards: 23, prompts: 23, from: 2 });
  expect(readyAll([deck(0, 15, 0), deck(2, 0, 0)])).toEqual({ cards: 2, prompts: 2, from: 1 });
  expect(readyAll([])).toEqual({ cards: 0, prompts: 0, from: 0 });
});
