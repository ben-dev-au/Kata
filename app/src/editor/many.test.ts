// SPDX-License-Identifier: AGPL-3.0-or-later
// The Many cards table's rows: always one empty row to type into, pasted
// rows added, and the ready ones taken when added.
import { expect, test } from "vitest";
import { ManyRows } from "./many.svelte";

const fronts = (many: ManyRows) => many.rows.map((r) => r.draft.front);

test("there_is_always_an_empty_row_at_the_end", () => {
  const many = new ManyRows();
  expect(fronts(many)).toEqual([""]);
  many.set(0, "front", "Q");
  expect(fronts(many)).toEqual(["Q", ""]);
  many.set(0, "front", "");
  expect(fronts(many)).toEqual(["", ""]);
});

test("pasted_rows_follow_the_written_ones", () => {
  const many = new ManyRows();
  many.set(0, "front", "First");
  many.paste([["A", "1"], ["B", "2"]]);
  expect(fronts(many)).toEqual(["First", "A", "B", ""]);
  expect(many.ready.map((r) => r.draft.back)).toEqual(["1", "2"]);
});

test("adding_takes_the_ready_rows_and_marks_the_rest", () => {
  const many = new ManyRows();
  many.paste([["Q1", "A1"], ["Q2"], ["", "A3"]]);
  const adding = many.readyToAdd();
  expect(adding.drafts.map((d) => d.front)).toEqual(["Q1"]);
  // Nothing leaves the table until it's added.
  expect(fronts(many)).toEqual(["Q1", "Q2", "", ""]);
  adding.added();
  expect(fronts(many)).toEqual(["Q2", "", ""]);
  expect(many.rows.map((r) => r.needs)).toEqual([["Back"], ["Front"], null]);
  // An edit clears its row's mark.
  many.set(0, "back", "A2");
  expect(many.rows[0]?.needs).toBeNull();
});

test("a_row_edited_while_it_was_added_stays", () => {
  const many = new ManyRows();
  many.paste([["Q1", "A1"]]);
  const adding = many.readyToAdd();
  many.set(0, "back", "A1, changed");
  adding.added();
  expect(fronts(many)).toEqual(["Q1", ""]);
});

test("a_new_card_type_applies_to_every_row", () => {
  const many = new ManyRows();
  many.paste([["{{c1::Canberra}} is the capital"]]);
  expect(many.ready).toEqual([]);
  many.setKind("cloze");
  expect(many.ready.map((r) => r.draft.kind)).toEqual(["cloze"]);
  expect(many.keys).toEqual(["front", "back"]);
  many.setKind("multiple_choice");
  expect(many.keys).toEqual(["front", "back", "choices"]);
});

test("text_appended_by_row_id_finds_its_row_after_rows_move", () => {
  const many = new ManyRows();
  many.set(0, "front", "Above");
  many.set(1, "back", "See:");
  const id = many.rows[1]?.id ?? -1;
  // The row above is cleared and taken out by an Add meanwhile.
  many.paste([]);
  many.set(0, "front", "");
  expect(many.append(id, "back", "![](media/x.png)")).toBe(true);
  expect(many.rows.find((r) => r.id === id)?.draft.back).toBe("See:\n![](media/x.png)");
  // Into an empty cell, no space first; a row that's gone says so.
  const tail = many.rows.at(-1)?.id ?? -1;
  expect(many.append(tail, "front", "![](media/y.png)")).toBe(true);
  expect(many.rows.find((r) => r.id === tail)?.draft.front).toBe("![](media/y.png)");
  expect(many.append(9999, "back", "![](media/z.png)")).toBe(false);
});
