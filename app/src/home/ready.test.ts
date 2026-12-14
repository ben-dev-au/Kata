// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import type { Today } from "../core/api";
import { allSuspended, catchingUpLine, catchingUpRoom, deckLine, holidayLine, niceLine, readyAll, readyIn, reviewDueLine, todayMinutes, todayReady } from "./ready";

const deck = (dueCards: number, newCards: number, newLeft: number, more: Partial<DeckSummary> = {}): DeckSummary => ({
  id: "d",
  name: "D",
  collection: null,
  parent: null,
  archived: false,
  hidden: false,
  lastStudied: null,
  changed: 0,
  nextDue: null,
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
  treeNewCards: newCards,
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

const DAY = 20_445; // Tuesday 23 December 2025

const day = (more: Partial<Today> = {}): Today => ({
  day: { localDay: DAY, startMs: DAY * 86_400_000, endMs: (DAY + 1) * 86_400_000 },
  budgetMs: 900_000,
  usedMs: 0,
  offered: [],
  byDeck: [],
  offeredNewCards: 0,
  minutesLeft: 15,
  dueLeftOut: false,
  niceWaiting: 0,
  holidayUntil: null,
  early: [],
  plans: [],
  ...more,
});

test("a holiday says the day it ends, by name within the week", () => {
  expect(holidayLine(DAY, DAY)).toBe("On holiday today");
  expect(holidayLine(DAY + 3, DAY)).toBe("On holiday until Friday");
  expect(holidayLine(DAY + 6, DAY)).toBe("On holiday until Monday");
  expect(holidayLine(DAY + 7, DAY)).toBe("On holiday until 30 December");
});

test("catching up says the days and the daily time", () => {
  expect(catchingUpLine(4, day())).toBe("Catching up on what's waiting: about 4 days at 15 minutes");
  expect(catchingUpLine(1, day({ budgetMs: 300_000 }))).toBe("Catching up on what's waiting: about 1 day at 5 minutes");
});

test("the room kept for the catching-up line fits the longest it can be", () => {
  const longest = catchingUpRoom(day());
  for (const days of [1, 9, 99, 365, 366]) expect(catchingUpLine(days, day()).length).toBeLessThanOrEqual(longest.length);
});

test("catching up past a year says more than a year", () => {
  expect(catchingUpLine(365, day())).toBe("Catching up on what's waiting: about 365 days at 15 minutes");
  expect(catchingUpLine(366, day())).toBe("Catching up on what's waiting: more than a year at 15 minutes");
});

test("nice-to-learn cards waiting are counted plainly", () => {
  expect(niceLine(12)).toBe("12 nice-to-learn cards are waiting");
  expect(niceLine(1)).toBe("1 nice-to-learn card is waiting");
  expect(niceLine(0)).toBeNull();
});

test("today's cards are counted once each, from each deck", () => {
  const offered = [
    { card: "a", key: "front" },
    { card: "a", key: "back" },
    { card: "b", key: "front" },
  ];
  expect(todayReady(day({ offered, byDeck: [["d1", 2], ["d2", 1]] }))).toEqual({ cards: 2, prompts: 3, from: 2 });
});

test("today's time is the offer's, never more than is left", () => {
  const offered = Array.from({ length: 90 }, (_, i) => ({ card: String(i), key: "front" }));
  expect(todayMinutes(day({ offered }))).toBe(15);
  expect(todayMinutes(day({ offered: offered.slice(0, 12) }))).toBe(4);
  expect(todayMinutes(day({ offered: offered.slice(0, 1) }))).toBe(1);
});
