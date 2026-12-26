// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { askedSort, CARD_ORDERS, readCardSort, risingNow, writeCardSort, type CardOrder } from "./card-sort";

test("deck_order_is_the_usual_one_and_asks_for_no_sort", () => {
  expect(readCardSort(null)).toEqual({ key: "order", way: "usual" });
  expect(askedSort({ key: "order", way: "usual" })).toBeNull();
});

test("each_key_asks_its_usual_way_round_first", () => {
  expect(askedSort({ key: "added", way: "usual" })).toEqual({ key: "added", reversed: false });
  expect(askedSort({ key: "due", way: "usual" })).toEqual({ key: "due", reversed: false });
  expect(askedSort({ key: "known", way: "reversed" })).toEqual({ key: "known", reversed: true });
  expect(askedSort({ key: "question", way: "usual" })).toEqual({ key: "question", reversed: false });
  // Newest first, as Home has it.
  expect(askedSort({ key: "studied", way: "usual" })).toEqual({ key: "studied", reversed: true });
  expect(askedSort({ key: "studied", way: "reversed" })).toEqual({ key: "studied", reversed: false });
});

test("the_arrow_points_up_when_the_least_comes_first", () => {
  expect(risingNow({ key: "due", way: "usual" })).toBe(true);
  expect(risingNow({ key: "studied", way: "usual" })).toBe(false);
  expect(risingNow({ key: "studied", way: "reversed" })).toBe(true);
});

test("a_choice_is_kept_as_text_and_read_back", () => {
  for (const key of Object.keys(CARD_ORDERS) as CardOrder["key"][]) {
    expect(readCardSort(writeCardSort({ key, way: "usual" }))).toEqual({ key, way: "usual" });
  }
  expect(readCardSort(writeCardSort({ key: "studied", way: "reversed" }))).toEqual({ key: "studied", way: "reversed" });
  expect(readCardSort("order reversed"), "deck order has one way round").toEqual({ key: "order", way: "usual" });
  expect(readCardSort("nonsense")).toEqual({ key: "order", way: "usual" });
  expect(readCardSort("constructor")).toEqual({ key: "order", way: "usual" });
});
