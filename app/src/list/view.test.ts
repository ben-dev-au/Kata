// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { USUAL_COLUMNS } from "./card-columns";
import { DECK_ORDER } from "./card-sort";
import { CARD_COLUMNS_KEY, CARD_SORT_KEY, CardListView } from "./view.svelte";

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

test("lists_start_in_deck_order_with_the_usual_columns", () => {
  const view = new CardListView(memory());
  expect(view.sort).toEqual(DECK_ORDER);
  expect(view.columns).toEqual(USUAL_COLUMNS);
});

test("the_sort_and_columns_stay_after_a_restart", () => {
  const storage = memory();
  const before = new CardListView(storage);
  before.sort = { key: "due", way: "reversed" };
  before.columns = [];
  const after = new CardListView(storage);
  expect(after.sort).toEqual({ key: "due", way: "reversed" });
  expect(after.columns).toEqual([]);
});

test("settings_that_cannot_be_read_are_the_usual_ones", () => {
  const storage = memory();
  storage.setItem(CARD_SORT_KEY, "{nonsense");
  storage.setItem(CARD_COLUMNS_KEY, "{nonsense");
  const view = new CardListView(storage);
  expect(view.sort).toEqual(DECK_ORDER);
});
