// SPDX-License-Identifier: AGPL-3.0-or-later
// Many cards: rows pasted from a spreadsheet, and what each row still needs.
import { expect, test } from "vitest";
import { EMPTY } from "./draft";
import { missing, parseRows, rowsFrom } from "./rows";

test("tab_separated_rows_split_into_cells", () => {
  expect(parseRows("Canberra\tAustralia\nWellington\tNew Zealand\r\n")).toEqual([
    ["Canberra", "Australia"],
    ["Wellington", "New Zealand"],
  ]);
  // Blank rows are skipped; empty cells stay.
  expect(parseRows("a\t\tc\n\n\t\n")).toEqual([["a", "", "c"]]);
});

test("quoted_cells_keep_their_newlines", () => {
  expect(parseRows('"two\nlines"\t"say ""hi"""\nplain\t"tab\there"')).toEqual([
    ["two\nlines", 'say "hi"'],
    ["plain", "tab\there"],
  ]);
  // A quote that doesn't open a cell is just a character.
  expect(parseRows('5" screen\tsmall')).toEqual([['5" screen', "small"]]);
});

test("a_row_missing_an_answer_is_not_ready", () => {
  const [row] = rowsFrom([["Capital of Peru?"]], "basic");
  expect(row && missing(row)).toEqual(["Back"]);
  expect(row && missing({ ...row, back: "Lima" })).toEqual([]);
  expect(missing({ ...EMPTY, kind: "typed", back: "x" })).toEqual(["Question"]);
  expect(missing({ ...EMPTY, kind: "cloze", front: "no cloze here" })).toEqual(["a cloze"]);
  // A cloze card's Back is optional.
  expect(missing({ ...EMPTY, kind: "cloze", front: "{{c1::x}}" })).toEqual([]);
  expect(missing({ ...EMPTY, kind: "basic" })).toEqual(["Front", "Back"]);
});

test("cells_fill_the_fields_in_order", () => {
  expect(rowsFrom([[" Q ", "A", "more"]], "basic")).toEqual([{ ...EMPTY, kind: "basic", front: "Q", back: "A", extra: "more" }]);
  // Multiple choice: the cells after the answer are its wrong options.
  expect(rowsFrom([["Q", "A", "w1", "w2"]], "multiple_choice")).toEqual([{ ...EMPTY, kind: "multiple_choice", front: "Q", back: "A", choices: "w1\nw2" }]);
});
