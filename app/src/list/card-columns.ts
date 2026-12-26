// SPDX-License-Identifier: AGPL-3.0-or-later
// Which columns a list of cards shows beside each question (decision 177).
import type { OrderKey } from "./card-sort";

/** The columns there are, in the order they stand. */
export const CARD_COLUMNS = ["due", "studied", "added", "known", "kind"] as const;
export type CardColumn = (typeof CARD_COLUMNS)[number];

export const COLUMN_NAMES: Readonly<Record<CardColumn, string>> = { due: "Due", studied: "Last studied", added: "Added", known: "How well known", kind: "Type" };
/** Each column's width, in rem. */
export const COLUMN_REM: Readonly<Record<CardColumn, number>> = { due: 6.75, studied: 7.25, added: 7.25, known: 7.5, kind: 7.75 };
/** The least room the question keeps, its mark and the row's edges with it. */
export const FRONT_REM = 12.25;
/** A list narrower than this, as every phone's is, shows only the column it is sorted by. */
const ROOMY_REM = 26;
export const USUAL_COLUMNS: readonly CardColumn[] = ["due", "studied"];

interface List {
  chosen: readonly CardColumn[];
  key: OrderKey;
  /** The list's width in rem, so larger text leaves room for fewer. */
  width: number;
}

/** The columns with room beside the question, the one sorted by first to get it. */
export function cardColumns({ chosen, key, width }: List): CardColumn[] {
  const wanted = CARD_COLUMNS.filter((column) => column === key || (width >= ROOMY_REM && chosen.includes(column)));
  let left = width - FRONT_REM;
  const shown = new Set<CardColumn>();
  for (const column of [...wanted].sort((a, b) => Number(b === key) - Number(a === key))) {
    left -= COLUMN_REM[column];
    if (left < 0) break;
    shown.add(column);
  }
  return wanted.filter((column) => shown.has(column));
}

/** The columns kept as text ("due studied"); the usual ones when none were ever chosen. */
export function readColumns(text: string | null): readonly CardColumn[] {
  if (text === null) return USUAL_COLUMNS;
  const kept = text.split(" ");
  return CARD_COLUMNS.filter((column) => kept.includes(column));
}

export function writeColumns(columns: readonly CardColumn[]): string {
  return CARD_COLUMNS.filter((column) => columns.includes(column)).join(" ");
}
