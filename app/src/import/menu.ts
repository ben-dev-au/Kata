// SPDX-License-Identifier: AGPL-3.0-or-later
// The menu open on one cell of the import's table.
import type { CardRow } from "../core/api";
import type { RowRef } from "./choices";

export type Column = "collection" | "kind" | "text" | "tags";

export const COLUMN_WORDS: Readonly<Record<Column, string>> = { collection: "Collection", kind: "Card type", text: "Text", tags: "Tags" };

export interface OpenMenu {
  readonly ref: RowRef;
  readonly column: Column;
  /** The card's row, for a card's cell. */
  readonly card: CardRow | null;
  /** The row's name, as the table shows it. */
  readonly name: string;
  /** The cell pressed: the menu stands by it, and focus goes back to it. */
  readonly from: HTMLElement;
}

