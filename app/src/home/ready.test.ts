// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { allSuspended, deckLine, readyAll, readyIn, reviewDueLine } from "./ready";

const deck = (dueCards: number, newCards: number, newLeft: number, more: Partial<DeckSummary> = {}): DeckSummary => ({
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
  startedCards: 0,
  newTaken: 0,
  codeLanguage: "",
  assessments: [],
  nice: false,
  ...more,
});

test("a card begun today asks its new side without a slot", () => {
  expect(readyIn(deck(1, 5, 20, { startedCards: 2 }))).toBe(8);
  expect(readyIn(deck(0, 0, 0, { startedCards: 2, new: 5 }))).toBe(2);
});

test("Review all asks each deck's share of the day's slots, not each deck's own", () => {
  expect(readyAll([deck(3, 15, 20, { newTaken: 15 }), deck(0, 15, 20, { newTaken: 5 })])).toEqual({ cards: 23, prompts: 23, from: 2 });
  // The slots went to older cards: the second deck has new cards but none are asked.
  expect(readyAll([deck(0, 20, 20, { newTaken: 20 }), deck(0, 5, 20)])).toEqual({ cards: 20, prompts: 20, from: 1 });
  expect(readyAll([deck(0, 15, 0), deck(2, 0, 0, { startedCards: 1 })])).toEqual({ cards: 3, prompts: 3, from: 1 });
  expect(readyAll([])).toEqual({ cards: 0, prompts: 0, from: 0 });
});

test("a deck rests only when Review due would ask nothing", () => {
  expect(deckLine(deck(0, 0, 20, { total: 60, mastered: 60 }))).toBe("60 of 60 mastered. Resting.");
  expect(deckLine(deck(0, 5, 20, { mastered: 2, total: 7 }))).toBe("2 of 7 mastered");
  expect(deckLine(deck(0, 0, 20, { startedCards: 1, total: 3 }))).toBe("0 of 3 mastered");
  expect(deckLine(deck(2, 0, 20, { total: 1_500 }))).toBe("0 of 1,500 mastered");
  // New cards, but none may be begun today.
  expect(deckLine(deck(0, 0, 0, { new: 5, total: 5 }))).toBe("0 of 5 mastered. Resting.");
  expect(deckLine(deck(0, 0, 0, { total: 0 }))).toBe("No cards yet");
});

test("Review due on a deck names its due cards, then the new ones, a card begun today among them", () => {
  expect(reviewDueLine(deck(3, 0, 20))).toBe("3 cards, about 1 min");
  expect(reviewDueLine(deck(0, 1, 20))).toBe("1 new card, about 1 min");
  expect(reviewDueLine(deck(0, 0, 20, { startedCards: 1 }))).toBe("1 new card, about 1 min");
  expect(reviewDueLine(deck(2, 4, 20, { startedCards: 1, due: 4 }))).toBe("2 cards due and 5 new, about 3 min");
  expect(reviewDueLine(deck(0, 20, 20, { startedCards: 1 }))).toBe("21 new cards, about 7 min");
});

test("a deck is all suspended only when it has cards and none counts", () => {
  expect(allSuspended(deck(0, 0, 20, { total: 3 }))).toBe(true);
  expect(allSuspended(deck(0, 0, 20))).toBe(false);
  expect(allSuspended(deck(0, 0, 20, { total: 3, mastered: 1 }))).toBe(false);
  expect(allSuspended(deck(1, 0, 20, { total: 3 }))).toBe(false);
});
