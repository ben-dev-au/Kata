// SPDX-License-Identifier: AGPL-3.0-or-later
// Many cards: rows pasted from a spreadsheet, as cards, and what each row
// still needs before it can be added.

import { MAX_FIELD_BYTES, type CardKind } from "../core/api";
import { clozeNumbers } from "./cloze";
import { EMPTY, kindOf, type Draft } from "./draft";

/**
 * Cells of tab-separated text, as spreadsheets copy it: a cell that starts
 * with `"` runs to its closing quote, holding tabs and line breaks, with
 * `""` for a quote. Blank rows are skipped.
 */
export function parseRows(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = "";
  let quoted = false;
  for (let i = 0; i < text.length; i += 1) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        cell += '"';
        i += 1;
      } else if (c === '"') {
        quoted = false;
      } else {
        cell += c;
      }
    } else if (c === '"' && cell === "") {
      quoted = true;
    } else if (c === "\t") {
      row.push(cell);
      cell = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") {
        i += 1;
      }
      row.push(cell);
      rows.push(row);
      row = [];
      cell = "";
    } else {
      cell += c;
    }
  }
  if (cell !== "" || row.length > 0) {
    row.push(cell);
    rows.push(row);
  }
  return rows.filter((r) => r.some((c) => c.trim() !== ""));
}

/** Rows as cards of `kind`: question, answer, then Extra (or, for multiple choice, the wrong options). */
export function rowsFrom(rows: readonly (readonly string[])[], kind: CardKind): Draft[] {
  return rows.map((cells) => {
    const [front = "", back = "", ...rest] = cells.map((c) => c.trim());
    const draft: Draft = { ...EMPTY, kind, front, back };
    if (kind === "multiple_choice") {
      draft.choices = rest.filter((c) => c !== "").join("\n");
    } else {
      draft.extra = rest[0] ?? "";
    }
    return draft;
  });
}

const encoder = new TextEncoder();

/** What `row` needs before it can be added, by its fields' names; none when ready. */
export function missing(row: Draft): string[] {
  const labels = kindOf(row.kind);
  const needs: string[] = [];
  if (row.front.trim() === "") {
    needs.push(labels.front);
  } else if (row.kind === "cloze" && clozeNumbers(row.front).length === 0) {
    needs.push("a cloze");
  }
  if (row.kind !== "cloze" && row.back.trim() === "") {
    needs.push(labels.back);
  }
  // A cell past the field limit would fail the whole Add.
  const parts = [
    [labels.front, row.front],
    [labels.back, row.back],
    ["Extra", row.extra],
    ["Wrong options", row.choices],
  ] as const;
  for (const [label, text] of parts) {
    if (encoder.encode(text).length > MAX_FIELD_BYTES) {
      needs.push(`${label} under 256 KB`);
    }
  }
  return needs;
}
