// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { columnsFor, NAME_LEAST_REM, NAME_REM, WIDTH_REM } from "./columns";

/** Every phone's table in rem, at its usual text size: 17 px on an iPhone, 16 elsewhere. */
const PHONES = [17, 16].flatMap((root) => [360, 375, 390, 393, 402, 412, 430, 440].map((px) => ({ px, root, width: px / root - 2.25 })));
/** A narrow window's, beside the sidebar, and a full one's. */
const NARROW = 26;
const WIDE = 60;

test("a_wide_table_shows_every_usual_column", () => {
  expect(columnsFor({ key: "due", dated: true, width: WIDE })).toEqual(["due", "new", "mastered", "learnBy"]);
  expect(columnsFor({ key: "studied", dated: true, width: WIDE })).toEqual(["due", "new", "mastered", "learnBy", "studied"]);
});

test("learn_by_shows_only_with_a_date_even_when_sorted_by", () => {
  expect(columnsFor({ key: "due", dated: false, width: WIDE })).toEqual(["due", "new", "mastered"]);
  expect(columnsFor({ key: "learnBy", dated: false, width: WIDE })).toEqual(["due", "new", "mastered"]);
  for (const { width } of PHONES) expect(columnsFor({ key: "learnBy", dated: false, width })).toEqual(["due", "new"]);
});

test("every_phone_shows_due_and_new_or_due_and_the_sorted_one", () => {
  for (const { px, root, width } of PHONES) {
    const at = `${String(px)} px at ${String(root)}`;
    for (const key of ["due", "new", "name"] as const) expect(columnsFor({ key, dated: true, width }), `${key}, ${at}`).toEqual(["due", "new"]);
    for (const key of ["cards", "mastered", "studied", "changed", "learnBy"] as const) {
      const shown = columnsFor({ key, dated: true, width });
      expect(shown, `${key}, ${at}`).toContain("due");
      expect(shown, `${key}, ${at}`).toContain(key);
    }
  }
});

test("names_keep_their_room_whatever_is_sorted_by", () => {
  for (const width of [...PHONES.map((phone) => phone.width), NARROW, 30, 36, WIDE]) {
    for (const key of ["due", "new", "cards", "mastered", "studied", "changed", "learnBy", "name"] as const) {
      const shown = columnsFor({ key, dated: true, width });
      const left = width - shown.reduce((sum, column) => sum + WIDTH_REM[column], 0);
      // Due and the sorted column may press names closer than any other does.
      const least = shown.every((column) => column === "due" || column === key) ? NAME_LEAST_REM : NAME_REM;
      expect(left, `${key} at ${String(width)}`).toBeGreaterThanOrEqual(least);
    }
  }
});

test("with_hardly_any_room_the_sorted_column_still_shows", () => {
  expect(columnsFor({ key: "due", dated: true, width: 10 })).toEqual(["due"]);
  expect(columnsFor({ key: "mastered", dated: true, width: 10 })).toEqual(["mastered"]);
});
