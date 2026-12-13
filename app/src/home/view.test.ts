// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { HomeView } from "./view.svelte";

function memory(): Storage {
  const kept = new Map<string, string>();
  return {
    get length() {
      return kept.size;
    },
    clear: () => kept.clear(),
    getItem: (key) => kept.get(key) ?? null,
    key: (i) => [...kept.keys()][i] ?? null,
    removeItem: (key) => kept.delete(key),
    setItem: (key, value) => kept.set(key, value),
  };
}

test("home_starts_with_cards_and_the_most_due_first", () => {
  const view = new HomeView(memory());
  expect(view.main).toBe("cards");
  expect(view.sort).toEqual({ key: "due", way: "usual" });
});

test("the_main_number_and_sort_stay_after_a_restart", () => {
  const storage = memory();
  const before = new HomeView(storage);
  before.main = "minutes";
  before.sort = { key: "learnBy", way: "reversed" };
  const after = new HomeView(storage);
  expect(after.main).toBe("minutes");
  expect(after.sort).toEqual({ key: "learnBy", way: "reversed" });
});
