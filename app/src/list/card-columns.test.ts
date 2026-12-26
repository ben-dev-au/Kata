// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { cardColumns, COLUMN_REM, FRONT_REM, readColumns, USUAL_COLUMNS, writeColumns, type CardColumn } from "./card-columns";

const WIDE = 38;

test("a_wide_list_shows_the_columns_chosen_and_the_one_sorted_by", () => {
  expect(cardColumns({ chosen: USUAL_COLUMNS, key: "order", width: WIDE })).toEqual(["due", "studied"]);
  expect(cardColumns({ chosen: USUAL_COLUMNS, key: "added", width: WIDE })).toEqual(["due", "studied", "added"]);
  expect(cardColumns({ chosen: [], key: "question", width: WIDE })).toEqual([]);
  expect(cardColumns({ chosen: ["kind", "due"], key: "due", width: WIDE })).toEqual(["due", "kind"]);
});

/** Every phone's list in rem, at its usual text size: 17 px on an iPhone, 16 elsewhere. */
const PHONES = [...[375, 390, 393, 402, 430, 440].map((px) => px / 17 - 2.25), ...[360, 412, 440].map((px) => px / 16 - 2.25)];

test("every_phone_shows_only_the_one_sorted_by", () => {
  for (const width of PHONES) {
    for (const key of ["due", "studied", "added", "known"] as const) expect(cardColumns({ chosen: USUAL_COLUMNS, key, width }), `${key} in ${String(width)}`).toEqual([key]);
    expect(cardColumns({ chosen: USUAL_COLUMNS, key: "order", width })).toEqual([]);
  }
});

test("the_question_keeps_its_room_and_the_sorted_column_goes_last", () => {
  const every: CardColumn[] = ["due", "studied", "added", "known", "kind"];
  for (let width = 5; width <= 70; width += 1) {
    const shown = cardColumns({ chosen: every, key: "known", width });
    const left = width - shown.reduce((sum, c) => sum + COLUMN_REM[c], 0);
    if (shown.length > 0) {
      expect(shown, String(width)).toContain("known");
      expect(left, String(width)).toBeGreaterThanOrEqual(FRONT_REM);
    }
  }
});

test("the_columns_chosen_are_kept_in_their_own_order", () => {
  expect(readColumns(null)).toEqual(USUAL_COLUMNS);
  expect(readColumns(writeColumns(["kind", "due"]))).toEqual(["due", "kind"]);
  expect(readColumns(writeColumns([])), "none is a choice too").toEqual([]);
  expect(readColumns("due nonsense due")).toEqual(["due"]);
});
