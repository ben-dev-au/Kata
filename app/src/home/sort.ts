// SPDX-License-Identifier: AGPL-3.0-or-later
// Sorting decks on Home (decision 120). Each key has a usual way round, said
// in its own words; a deck with no value (no cards, no date) goes last
// either way, and ties go by the key's own tie-break, if any, then by name.
import type { DeckSummary } from "../core/api";
import { compareNames } from "../core/sort-key";
import type { Totals } from "./totals";

export type SortKey = "due" | "new" | "cards" | "mastered" | "studied" | "changed" | "learnBy" | "name";
/** The key's usual way round, or the other. */
export type SortWay = "usual" | "reversed";

export interface SortChoice {
  key: SortKey;
  way: SortWay;
}

/** A deck as Home sorts it: with what it and everything inside it hold. */
export interface Sortable {
  deck: DeckSummary;
  totals: Totals;
}

/** What a key's values are: shown as its icon in the menu (decision 120). */
export type SortKind = "count" | "share" | "date" | "text";

interface KeyInfo {
  label: string;
  kind: SortKind;
  /** Whether the usual way runs low to high, so the arrow points up. */
  rising: boolean;
  /** Both ways in the value's own words, the usual first. */
  ways: [string, string];
  /** The value the usual way sorts low to high; `null` goes last. */
  value: (s: Sortable) => number | string | null;
  /** What parts decks whose values are the same, low to high, before their names do. */
  tie?: (s: Sortable) => number;
}

export const SORT_KEYS: Readonly<Record<SortKey, KeyInfo>> = {
  due: { label: "Cards due", kind: "count", rising: false, ways: ["Most first", "Fewest first"], value: (s) => -s.totals.dueCards },
  new: { label: "New cards", kind: "count", rising: false, ways: ["Most first", "Fewest first"], value: (s) => -s.totals.fresh, tie: (s) => -s.totals.unreviewed },
  cards: { label: "Cards", kind: "count", rising: false, ways: ["Most first", "Fewest first"], value: (s) => -s.totals.total },
  mastered: { label: "Mastered", kind: "share", rising: true, ways: ["Least first", "Most first"], value: (s) => (s.totals.total > 0 ? s.totals.mastered / s.totals.total : null) },
  studied: { label: "Last studied", kind: "date", rising: false, ways: ["Newest first", "Oldest first"], value: (s) => (s.totals.lastStudied === null ? null : -s.totals.lastStudied) },
  changed: { label: "Last changed", kind: "date", rising: false, ways: ["Newest first", "Oldest first"], value: (s) => -s.totals.changed },
  learnBy: { label: "Learn-by date", kind: "date", rising: true, ways: ["Soonest first", "Latest first"], value: (s) => s.totals.learnBy },
  name: { label: "Name", kind: "text", rising: true, ways: ["A to Z", "Z to A"], value: () => 0 },
};

export const DEFAULT_SORT: SortChoice = { key: "due", way: "usual" };

/** The library's own name order, as Browse and the editor's deck menu have it. */
function byName(a: Sortable, b: Sortable): number {
  return compareNames(a.deck.name, b.deck.name) || (a.deck.id < b.deck.id ? -1 : a.deck.id > b.deck.id ? 1 : 0);
}

/** `nodes` in the order `choice` says, as a new list. */
export function sortDecks<T extends Sortable>(nodes: readonly T[], choice: SortChoice): T[] {
  const flip = choice.way === "usual" ? 1 : -1;
  if (choice.key === "name") return [...nodes].sort((a, b) => flip * byName(a, b));
  const { value, tie = () => 0 } = SORT_KEYS[choice.key];
  const values = new Map(nodes.map((n) => [n, value(n)]));
  return [...nodes].sort((a, b) => {
    const x = values.get(a) ?? null;
    const y = values.get(b) ?? null;
    if (x === null || y === null) return Number(x === null) - Number(y === null) || byName(a, b);
    // Dates are `YYYY-MM-DD`, so text order is date order.
    const order = typeof x === "string" && typeof y === "string" ? (x < y ? -1 : x > y ? 1 : 0) : Number(x) - Number(y);
    return flip * (order || tie(a) - tie(b)) || byName(a, b);
  });
}

const KEYS = new Set<string>(Object.keys(SORT_KEYS));

/** A choice kept as text ("due", "learnBy reversed"), or the default for anything else. */
export function readSort(text: string | null): SortChoice {
  const [key, way] = (text ?? "").split(" ");
  if (key === undefined || !KEYS.has(key)) return DEFAULT_SORT;
  return { key: key as SortKey, way: way === "reversed" ? "reversed" : "usual" };
}

export function writeSort(choice: SortChoice): string {
  return choice.way === "usual" ? choice.key : `${choice.key} reversed`;
}
