// SPDX-License-Identifier: AGPL-3.0-or-later
// Which of the made-up library's cards a list shows and in what order, as the
// core's `store/search.rs` and `store/order.rs` have it.
import type { BrowseQuery, BrowseRow, CardSort } from "./api";
import { lowerText, sortKey } from "./sort-key";

/** A card is often forgotten once a prompt of it has been learnt and then got wrong this many times. */
export const OFTEN_FORGOTTEN = 4;

/** What a filter reads of a card. */
export interface Listed {
  row: BrowseRow;
  tags: readonly string[];
  /** The most times any prompt it asks was learnt and then got wrong. */
  lapses: number;
}

/** Whether every filter of `query` lets the card through; `null` or nothing given lets all through, an empty choice none. */
export function passes(query: BrowseQuery, { row, tags, lapses }: Listed): boolean {
  const { states, decks, kinds, tags: wanted, forgotten, suspended } = query;
  if (states && !states.includes(row.state)) return false;
  if (decks && !decks.includes(row.deck)) return false;
  if (kinds && !kinds.includes(row.kind)) return false;
  if (wanted) {
    const has = tags.map((t) => lowerText(t));
    const any = wanted.map((t) => lowerText(t)).some((tag) => has.some((t) => t === tag || t.startsWith(`${tag}::`)));
    if (!any) return false;
  }
  if (forgotten && lapses < OFTEN_FORGOTTEN) return false;
  return suspended === undefined || suspended === null || row.suspended === suspended;
}

/** What a question sorts by: its row's text from its first letter or digit on; `null` for one with nothing to read. */
function questionKey(front: string): string | null {
  const words = front.replace(/^[^\p{L}\p{N}]+/u, "");
  const key = sortKey(words === "" ? front : words);
  return key === "" ? null : key;
}

function valueOf(row: BrowseRow, { key }: CardSort): number | string | null {
  return key === "question" ? questionKey(row.front) : row[key];
}

/** `rows` as `sort` has them: one with nothing to sort by last either way, and ties by when each was added. */
export function sorted(rows: readonly BrowseRow[], sort: CardSort): BrowseRow[] {
  const way = sort.reversed ? -1 : 1;
  const compare = <T extends number | string>(a: T, b: T) => (a < b ? -1 : a > b ? 1 : 0);
  return rows
    .map((row) => ({ row, value: valueOf(row, sort) }))
    .sort((a, b) => {
      if ((a.value === null) !== (b.value === null)) return a.value === null ? 1 : -1;
      const order = a.value === null || b.value === null ? 0 : compare(a.value, b.value);
      return way * (order || compare(a.row.id, b.row.id));
    })
    .map(({ row }) => row);
}

/** A sorted list's position, as text. */
export function rowPosition(index: number): string {
  return `row:${String(index)}`;
}

/** The row a position names; `null` for one no sorted page gave. */
export function readRowPosition(text: string): number | null {
  const digits = /^row:(0|[1-9]\d{0,9})$/.exec(text)?.[1];
  const row = digits === undefined ? NaN : Number(digits);
  return row <= 0xffff_ffff ? row : null;
}

/** `tags` as the core lists them: each once, case aside, A to Z. */
export function eachTagOnce(tags: Iterable<string>): string[] {
  const seen = new Map<string, string>();
  for (const tag of [...tags].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))) {
    const key = lowerText(tag);
    if (!seen.has(key)) seen.set(key, tag);
  }
  return [...seen].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([, tag]) => tag);
}
