// SPDX-License-Identifier: AGPL-3.0-or-later
// The Many cards table's rows. There is always one empty row at the end to
// type into; Add takes the ready rows and marks what the rest still need.

import type { CardKind } from "../core/api";
import { EMPTY, type Draft } from "./draft";
import { missing, rowsFrom } from "./rows";

export type CellKey = "front" | "back" | "choices";

export interface Row {
  /** Stays with the row as rows above it go. */
  id: number;
  draft: Draft;
  /** What the last Add found missing; cleared by an edit. */
  needs: string[] | null;
}

function blank(draft: Draft): boolean {
  return [draft.front, draft.back, draft.extra, draft.choices].every((text) => text.trim() === "");
}

export class ManyRows {
  kind = $state<CardKind>("basic");
  rows = $state<Row[]>([]);
  #next = 0;

  constructor() {
    this.#tail();
  }

  /** The table's columns for the card type. */
  get keys(): CellKey[] {
    return this.kind === "multiple_choice" ? ["front", "back", "choices"] : ["front", "back"];
  }

  /** Rows that can be added now. */
  get ready(): Row[] {
    return this.rows.filter((row) => !blank(row.draft) && missing(row.draft).length === 0);
  }

  #row(draft: Draft): Row {
    this.#next += 1;
    return { id: this.#next, draft, needs: null };
  }

  #tail(): void {
    const last = this.rows.at(-1);
    if (!last || !blank(last.draft)) {
      this.rows.push(this.#row({ ...EMPTY, kind: this.kind }));
    }
  }

  set(index: number, key: CellKey, text: string): void {
    const row = this.rows[index];
    if (row) {
      row.draft = { ...row.draft, [key]: text };
      row.needs = null;
      this.#tail();
    }
  }

  /** Adds `text` on a new line at the end of a cell, found by row id; false if the row has gone. */
  append(id: number, key: CellKey, text: string): boolean {
    const index = this.rows.findIndex((row) => row.id === id);
    const was = this.rows[index]?.draft[key];
    if (was === undefined) {
      return false;
    }
    // On a line of its own, so it can't land on a code fence's closing line.
    this.set(index, key, was === "" || was.endsWith("\n") ? was + text : `${was}\n${text}`);
    return true;
  }

  /** Rows from a spreadsheet, after the ones written so far. */
  paste(cells: readonly (readonly string[])[]): void {
    const written = this.rows.filter((row) => !blank(row.draft));
    this.rows = [...written, ...rowsFrom(cells, this.kind).map((draft) => this.#row(draft))];
    this.#tail();
  }

  setKind(kind: CardKind): void {
    this.kind = kind;
    for (const row of this.rows) {
      row.draft = { ...row.draft, kind };
      row.needs = null;
    }
  }

  /**
   * The ready rows' cards. Once they are added, `added` takes those rows
   * out (unless edited meanwhile) and marks what the rest still need.
   */
  readyToAdd(): { drafts: Draft[]; added(): void } {
    const drafts = this.ready.map((row) => row.draft);
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- lives for one add, never shown
    const sent = new Set(drafts);
    return {
      drafts,
      added: () => {
        this.rows = this.rows.filter((row) => !sent.has(row.draft));
        for (const row of this.rows) {
          row.needs = blank(row.draft) ? null : missing(row.draft);
        }
        this.#tail();
      },
    };
  }
}
