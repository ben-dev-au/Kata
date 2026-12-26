// SPDX-License-Identifier: AGPL-3.0-or-later
// What a list of cards is filtered by (decisions 178 and 179), what that asks
// the core for, and how each filter says what it is set to.
import type { BrowseQuery, CardKind, CardState } from "../core/api";
import { lowerText } from "../core/sort-key";
import { KINDS } from "../editor/draft";
import { STATE_NAMES } from "./states";

/** The states in the order the filter lists them: what asks for attention first. */
export const STATES: readonly CardState[] = ["due", "learning", "new", "mastered"];
const KIND_NAMES = new Map(KINDS.map(({ kind, name }) => [kind, name]));
export const CARD_KINDS: readonly CardKind[] = [...KIND_NAMES.keys()];

/** Each filter; `null` for one not set. */
export interface CardFilter {
  readonly states: readonly CardState[] | null;
  /** Decks by id, each for its own cards. */
  readonly decks: readonly string[] | null;
  readonly kinds: readonly CardKind[] | null;
  readonly tags: readonly string[] | null;
  readonly forgotten: boolean;
  readonly suspended: "shown" | "out" | "only";
}

export type FilterKind = keyof CardFilter;

export const NO_FILTER: CardFilter = { states: null, decks: null, kinds: null, tags: null, forgotten: false, suspended: "shown" };

/** The filters in the order the menu lists them, with their names. */
export const FILTER_NAMES: readonly (readonly [FilterKind, string])[] = [
  ["states", "Progress"],
  ["decks", "Deck"],
  ["kinds", "Type of card"],
  ["tags", "Tags"],
  ["forgotten", "Often forgotten"],
  ["suspended", "Suspended"],
];

/** The filters set, in menu order. */
export function chosen(filter: CardFilter): FilterKind[] {
  return FILTER_NAMES.map(([kind]) => kind).filter((kind) => filter[kind] !== NO_FILTER[kind]);
}

/** `filter` without the one of `kind`. */
export function cleared(filter: CardFilter, kind: FilterKind): CardFilter {
  return { ...filter, [kind]: NO_FILTER[kind] };
}

/** What `filter` asks the core for. */
export function asked({ states, decks, kinds, tags, forgotten, suspended }: CardFilter): Partial<BrowseQuery> {
  return {
    ...(states && { states }),
    ...(decks && { decks }),
    ...(kinds && { kinds }),
    ...(tags && { tags }),
    ...(forgotten && { forgotten }),
    ...(suspended !== "shown" && { suspended: suspended === "only" }),
  };
}

/** For a filter that starts all ticked: `value` ticked or unticked among `all`; `null` once all are ticked. */
export function leaveOut<T>(now: readonly T[] | null, all: readonly T[], value: T): T[] | null {
  const was = now ?? all;
  const next = all.filter((v) => (v === value ? !was.includes(v) : was.includes(v)));
  return next.length === all.length ? null : next;
}

/** For a filter that starts on all, where ticking narrows: `values` ticked or not; `null` once none is. */
export function narrow(now: readonly string[] | null, values: readonly string[], on: boolean): string[] | null {
  const next = new Set(now);
  for (const value of values) {
    if (on) next.add(value);
    else next.delete(value);
  }
  return next.size === 0 ? null : [...next];
}

/** A few of `all` in words: "All but mastered", "Due and new", "Due only". */
function fewOf<T>(now: readonly T[] | null, all: readonly T[], name: (value: T) => string): string {
  if (now === null) return "All";
  const on = all.filter((v) => now.includes(v)).map(name);
  const off = all.filter((v) => !now.includes(v)).map(name);
  if (on.length === 0) return "None";
  if (off.length === 1) return `All but ${off.join("").toLowerCase()}`;
  if (on.length === 1) return `${on.join("")} only`;
  const [first = "", ...rest] = on;
  const words = [first, ...rest.map((w) => w.toLowerCase())];
  return `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}`;
}

/** What the menu's line for `kind` says it is set to. */
export function setting(kind: FilterKind, filter: CardFilter, deckName: (id: string) => string | undefined): string {
  switch (kind) {
    case "states":
      return fewOf(filter.states, STATES, (s) => STATE_NAMES[s]);
    case "kinds":
      return fewOf(filter.kinds, CARD_KINDS, (k) => KIND_NAMES.get(k) ?? k);
    case "decks": {
      const [first, ...rest] = filter.decks ?? [];
      return first === undefined ? "All" : rest.length > 0 ? `${String(rest.length + 1)} decks` : (deckName(first) ?? "A deleted deck");
    }
    case "tags": {
      const [first, ...rest] = filter.tags ?? [];
      return first === undefined ? "All" : rest.length > 0 ? `${String(rest.length + 1)} tags` : first;
    }
    case "forgotten":
      return filter.forgotten ? "Only these" : "Any";
    case "suspended":
      return { shown: "Shown", out: "Left out", only: "Only these" }[filter.suspended];
  }
}

/** What a filter that is set says away from its menu, where its line's name isn't beside it. */
export function summary(kind: FilterKind, filter: CardFilter, deckName: (id: string) => string | undefined): string {
  if (kind === "states" && filter.states?.length === 0) return "No progress ticked";
  if (kind === "kinds" && filter.kinds?.length === 0) return "No type ticked";
  if (kind === "forgotten") return "Often forgotten";
  if (kind === "suspended") return filter.suspended === "only" ? "Suspended only" : "None suspended";
  return setting(kind, filter, deckName);
}

export interface TagLine {
  /** The same however the tag is written, so ticking never swaps the line for another. */
  readonly id: string;
  /** As the cards write it now. */
  readonly name: string;
  /** What ticking it adds or takes away: as it was chosen, if it was. */
  readonly tag: string;
}

/** The tags to tick: those on the cards here, then any chosen that no card has now, to be unticked. */
export function tagLines(used: readonly string[], chosen: readonly string[]): TagLine[] {
  const picked = new Map(chosen.map((tag) => [lowerText(tag), tag]));
  const here = new Set(used.map(lowerText));
  return [
    ...used.map((name) => ({ id: lowerText(name), name, tag: picked.get(lowerText(name)) ?? name })),
    ...[...picked].filter(([id]) => !here.has(id)).map(([id, tag]) => ({ id, name: tag, tag })),
  ];
}
