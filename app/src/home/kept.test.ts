// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { deletedWhat, deletedWhen, holds } from "./kept";

test("a_kept_thing_says_what_it_holds", () => {
  expect(holds({ kind: "deck", id: "d" }, 4, 120)).toBe("3 decks inside, 120 cards");
  expect(holds({ kind: "deck", id: "d" }, 1, 1)).toBe("1 card");
  expect(holds({ kind: "collection", id: "c" }, 1, 0)).toBe("1 deck inside, 0 cards");
  expect(holds({ kind: "card", id: "k" }, 0, 1)).toBe("A card");
});

test("a_delete_says_what_it_took_and_where_a_card_was", () => {
  const card = { at: 0, what: { kind: "card" as const, id: "k" }, name: "[…]", decks: 0, cards: 1 };
  expect(deletedWhat({ ...card, deck: "Anatomy" })).toBe("Card in \u2068Anatomy\u2069");
  expect(deletedWhat({ ...card, deck: null })).toBe("Card");
  // Deleted together, from one deck and from several.
  expect(deletedWhat({ ...card, cards: 1200, deck: "Anatomy" })).toBe("1,200 cards in \u2068Anatomy\u2069");
  expect(deletedWhat({ ...card, cards: 30, deck: null })).toBe("30 cards");
  expect(deletedWhat({ at: 0, what: { kind: "deck", id: "d" }, name: "D", deck: null, decks: 3, cards: 150 })).toBe("Deck. 2 decks inside, 150 cards");
});

test("a_delete_says_when_and_how_long_it_stays", () => {
  const now = new Date(2026, 11, 14, 9, 0).getTime();
  expect(deletedWhen(now - 60_000, now, 30)).toBe("Deleted today, kept 30 more days");
  expect(deletedWhen(new Date(2026, 11, 13, 22, 0).getTime(), now, 30)).toBe("Deleted yesterday, kept 30 more days");
  expect(deletedWhen(new Date(2026, 10, 15, 8, 0).getTime(), now, 30)).toBe("Deleted 29 days ago, kept 1 more day");
});
