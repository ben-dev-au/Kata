// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { columnsFor, NAME_REM, WIDTH_REM } from "./columns";

// A table's width in rem: a phone's, a narrow window's beside the sidebar, and a full one's.
const PHONE = 22;
const NARROW = 26;
const WIDE = 60;

test("a_wide_table_shows_every_usual_column", () => {
  expect(columnsFor({ key: "due", dated: true, width: WIDE })).toEqual(["due", "new", "mastered", "learnBy"]);
  expect(columnsFor({ key: "studied", dated: true, width: WIDE })).toEqual(["due", "new", "mastered", "learnBy", "studied"]);
});

test("learn_by_shows_only_with_a_date_even_when_sorted_by", () => {
  expect(columnsFor({ key: "due", dated: false, width: WIDE })).toEqual(["due", "new", "mastered"]);
  expect(columnsFor({ key: "learnBy", dated: false, width: WIDE })).toEqual(["due", "new", "mastered"]);
  expect(columnsFor({ key: "learnBy", dated: false, width: PHONE })).toEqual(["due", "new"]);
});

test("a_phone_shows_due_and_new_or_the_sorted_one", () => {
  expect(columnsFor({ key: "name", dated: true, width: PHONE })).toEqual(["due", "new"]);
  for (const key of ["cards", "mastered", "studied", "changed", "learnBy"] as const) {
    expect(columnsFor({ key, dated: true, width: PHONE })).toEqual(["due", key]);
  }
});

test("names_keep_their_room_whatever_is_sorted_by", () => {
  for (const width of [PHONE, NARROW, 30, 36, WIDE]) {
    for (const key of ["due", "new", "cards", "mastered", "studied", "changed", "learnBy", "name"] as const) {
      const taken = columnsFor({ key, dated: true, width }).reduce((sum, column) => sum + WIDTH_REM[column], 0);
      expect(width - taken, `${key} at ${String(width)}`).toBeGreaterThanOrEqual(NAME_REM);
    }
  }
});

test("with_hardly_any_room_the_sorted_column_still_shows", () => {
  expect(columnsFor({ key: "due", dated: true, width: 10 })).toEqual(["due"]);
  expect(columnsFor({ key: "mastered", dated: true, width: 10 })).toEqual(["mastered"]);
});
