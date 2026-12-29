// SPDX-License-Identifier: AGPL-3.0-or-later
// The import's decks as a tree, from the plan's rows: what both of the
// page's tables draw.
import type { DeckRow } from "../core/api";
import { rowId, type RowRef } from "./choices";

export interface Deck {
  readonly row: DeckRow;
  readonly ref: RowRef;
  readonly id: string;
  readonly inside: Deck[];
}

/** The top decks of `rows`, each holding those inside it: a deck's row comes after the one it is in. */
export function deckTree(rows: readonly DeckRow[]): Deck[] {
  const byId = new Map<string, Deck>();
  const tops: Deck[] = [];
  for (const row of rows.filter((r) => r.path.length > 0)) {
    const ref: RowRef = { path: row.path, card: null };
    const deck: Deck = { row, ref, id: rowId(ref), inside: [] };
    byId.set(deck.id, deck);
    (byId.get(rowId({ path: row.path.slice(0, -1), card: null }))?.inside ?? tops).push(deck);
  }
  return tops;
}

/** The rows with cards of the type `id`. */
export function rowsWith(rows: readonly DeckRow[], id: string): DeckRow[] {
  return rows.filter((row) => row.types.some((t) => t.id === id));
}

export const named = (row: DeckRow): string => row.path.at(-1) ?? "Everything";

/** A row's name with where it is, read out: "Past, in Verbs". */
export function fullName(row: DeckRow): string {
  return row.path.length > 1 ? `${named(row)}, in ${row.path.at(-2) ?? ""}` : named(row);
}
