// SPDX-License-Identifier: AGPL-3.0-or-later
// Which of the deck table's columns show: as many as fit beside the names.
import type { SortKey } from "./sort";

export type Column = Exclude<SortKey, "name">;

/** Each column's width, in rem. */
export const WIDTH_REM: Readonly<Record<Column, number>> = { due: 4.5, new: 4.5, cards: 5, mastered: 7.25, studied: 8.25, changed: 8.25, learnBy: 5.75 };
/** The room names keep, with the expand column before them. */
export const NAME_REM = 9.25;
/** The least they keep beside Due and the sorted column, which every phone shows together. */
export const NAME_LEAST_REM = 6;
/** The usual columns, the first to go last. */
const USUAL: readonly Column[] = ["due", "new", "mastered", "learnBy"];

interface Table {
  /** What the decks are sorted by: its column comes before any other. */
  key: SortKey;
  /** Whether any deck has a learn-by date: without one that column is empty. */
  dated: boolean;
  /** The table's width in rem, so larger text leaves room for fewer. */
  width: number;
}

/** The columns in the order they stand. The first wanted always shows, however little room there is. */
export function columnsFor({ key, dated, width }: Table): Column[] {
  const has = (column: Column) => column !== "learnBy" || dated;
  const wanted = new Set<Column>([...(key === "name" ? [] : [key]), ...USUAL].filter(has));
  const shown = new Set<Column>();
  let left = width;
  for (const column of wanted) {
    left -= WIDTH_REM[column];
    // Only the sorted column can come before Due.
    const least = column === "due" ? NAME_LEAST_REM : NAME_REM;
    if (left < least && shown.size > 0) break;
    shown.add(column);
  }
  const usual = USUAL.filter((column) => shown.has(column));
  return [...usual, ...[...shown].filter((column) => !USUAL.includes(column))];
}
