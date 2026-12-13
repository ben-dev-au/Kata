// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { deletedWhen, holds } from "./kept";

test("a_kept_thing_says_what_it_holds", () => {
  expect(holds({ kind: "deck", id: "d" }, 4, 120)).toBe("3 decks inside, 120 cards");
  expect(holds({ kind: "deck", id: "d" }, 1, 1)).toBe("1 card");
  expect(holds({ kind: "collection", id: "c" }, 1, 0)).toBe("1 deck inside, 0 cards");
  expect(holds({ kind: "card", id: "k" }, 0, 1)).toBe("A card");
});

test("a_delete_says_when_and_how_long_it_stays", () => {
  const now = new Date(2026, 11, 14, 9, 0).getTime();
  expect(deletedWhen(now - 60_000, now, 30)).toBe("Deleted today, kept 30 more days");
  expect(deletedWhen(new Date(2026, 11, 13, 22, 0).getTime(), now, 30)).toBe("Deleted yesterday, kept 30 more days");
  expect(deletedWhen(new Date(2026, 10, 15, 8, 0).getTime(), now, 30)).toBe("Deleted 29 days ago, kept 1 more day");
});
