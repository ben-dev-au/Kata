// SPDX-License-Identifier: AGPL-3.0-or-later
// A pasted cell past the field limit holds its row back, marked, rather
// than failing the whole Add.
import { expect, test } from "vitest";
import { MAX_FIELD_BYTES } from "../core/api";
import { ManyRows } from "./many.svelte";

test("a_cell_past_the_limit_holds_its_row_back", () => {
  const many = new ManyRows();
  const big = "x".repeat(MAX_FIELD_BYTES + 1);
  many.paste([["Q1", "A1"], ["Q2", big]]);
  const adding = many.readyToAdd();
  expect(adding.drafts.map((d) => d.front)).toEqual(["Q1"]);
  adding.added();
  expect(many.rows[0]?.needs).toEqual(["Back under 256 KB"]);
});

test("a_cell_at_the_limit_is_fine", () => {
  const many = new ManyRows();
  many.paste([["Q", "é".repeat(MAX_FIELD_BYTES / 2)]]);
  expect(many.ready).toHaveLength(1);
});

test("the_limit_counts_bytes_not_characters", () => {
  const many = new ManyRows();
  // Two bytes each: past the limit in bytes, well under it in characters.
  many.paste([["Q", "é".repeat(MAX_FIELD_BYTES / 2 + 1)]]);
  expect(many.ready).toHaveLength(0);
});

test("an_image_link_that_tips_a_cell_past_the_limit_holds_its_row_back", () => {
  const many = new ManyRows();
  many.paste([["Q", "x".repeat(MAX_FIELD_BYTES - 10)]]);
  const id = many.rows[0]?.id ?? -1;
  expect(many.append(id, "back", "![](media/0123456789abcdef.png)")).toBe(true);
  expect(many.ready).toHaveLength(0);
});
