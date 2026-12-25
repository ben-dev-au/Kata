// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { nameOf } from "./page-names";

const LIBRARY = {
  deck: (id: string) => (id === "d1" ? { name: "Anatomy" } : undefined),
  collection: (id: string) => (id === "c1" ? { name: "Medicine" } : undefined),
};
const named = (page: Parameters<typeof nameOf>[0]["page"], params: Record<string, string> = {}) => nameOf({ page, params }, LIBRARY);

test("places and settings pages go by the name in their list", () => {
  expect(named("home")).toBe("Home");
  expect(named("browse")).toBe("Browse");
  expect(named("settings")).toBe("Settings");
  expect(named("daily-time")).toBe("Daily time");
  expect(named("deleted")).toBe("Recently deleted");
});

test("a deck and a collection go by their own names", () => {
  expect(named("deck", { id: "d1" })).toBe("Anatomy");
  expect(named("collection", { id: "c1" })).toBe("Medicine");
  expect(named("collection", { id: "none" })).toBe("Not in a collection");
});

test("one deleted since goes by what it was", () => {
  expect(named("deck", { id: "gone" })).toBe("Deck");
  expect(named("collection", { id: "gone" })).toBe("Collection");
});

test("the rest say what they are", () => {
  expect(named("card")).toBe("Card");
  expect(named("deck-settings")).toBe("Deck settings");
  expect(named("editor", { deck: "d1" })).toBe("New card");
  expect(named("editor", { id: "k1" })).toBe("Edit card");
});
