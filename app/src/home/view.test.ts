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

test("stacks_or_table_and_what_is_expanded_stay_after_a_restart", () => {
  const storage = memory();
  const before = new HomeView(storage);
  expect(before.layout).toBe("stacks");
  before.layout = "table";
  before.toggle("a");
  before.toggle("b");
  before.toggle("a");
  before.reveal(["c", "d"], "e");
  expect([...before.revealed]).toEqual(["c", "d", "e"]);
  const after = new HomeView(storage);
  expect(after.layout).toBe("table");
  expect(["a", "b", "c", "d"].filter((id) => after.isExpanded(id))).toEqual(["b", "c", "d"]);
  after.forgetAllBut(new Set(["c"]));
  expect(["b", "c", "d"].filter((id) => new HomeView(storage).isExpanded(id))).toEqual(["c"]);
});

test("collections_start_open_and_stay_folded_after_a_restart", () => {
  const storage = memory();
  const before = new HomeView(storage);
  expect(before.isFolded("c")).toBe(false);
  before.fold("c");
  before.fold("d");
  before.fold("d");
  const after = new HomeView(storage);
  expect(["c", "d"].filter((id) => after.isFolded(id))).toEqual(["c"]);
  // A deck moved into a folded collection is shown there.
  after.reveal([], "e", "c");
  expect(new HomeView(storage).isFolded("c")).toBe(false);
});

test("an_unreadable_expanded_list_starts_folded", () => {
  const storage = memory();
  storage.setItem("kata.home.expanded", "{not json");
  expect(new HomeView(storage).isExpanded("a")).toBe(false);
});
