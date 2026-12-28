// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's organising, as the real one in Rust: the decks inside
// a deck, the dates a topic takes from its course, and Recently deleted
// (decisions 115 to 119 and 122).
import { KEPT_DAYS, type Deleted, type EntityRef } from "./api";
import { compare, sortKey } from "./fake-fold";
import { compareKeys, type Place } from "./fake-tree";

const DAY_MS = 86_400_000;

/** The deck and every deck inside it, each before what it holds, in tree order. */
export function subtree(places: ReadonlyMap<string, Place>, deck: string): string[] {
  const inside = new Map<string, string[]>();
  for (const [id, place] of places) {
    if (place.parent !== null) inside.set(place.parent, [...(inside.get(place.parent) ?? []), id]);
  }
  const found: string[] = [];
  const queue = places.has(deck) ? [deck] : [];
  for (let at = queue.shift(); at !== undefined; at = queue.shift()) {
    found.push(at);
    queue.push(...(inside.get(at) ?? []));
  }
  const path = (id: string) => places.get(id)?.path ?? new Uint8Array();
  return found.sort((a, b) => compareKeys(path(a), path(b)));
}

/** Each deck's assessment dates: its own, or else its nearest dated parent's (decision 119). */
export function inheritedDates(
  own: ReadonlyMap<string, readonly string[]>,
  places: ReadonlyMap<string, Place>,
): Map<string, readonly string[]> {
  const dates = new Map<string, readonly string[]>();
  for (const deck of own.keys()) {
    let at: string | null = deck;
    let found: readonly string[] = [];
    // Each deck is visited once on the way up: the tree has no loops.
    for (let steps = 0; at !== null && steps <= places.size; steps += 1) {
      const these = own.get(at) ?? [];
      if (these.length > 0) {
        found = these;
        break;
      }
      at = places.get(at)?.parent ?? null;
    }
    dates.set(deck, found);
  }
  return dates;
}

/** One delete, kept so it can be listed and brought back. */
export interface Binned<D, C> {
  what: EntityRef;
  at: number;
  name: string;
  /** The decks it took, each before what it holds. */
  decks: D[];
  cards: C[];
  /** For a collection: the decks that were in it, and are kept. */
  members: string[];
  /** A collection that was archived comes back archived. */
  archived?: boolean;
}

/** The deletes of the last 30 days before `now`, newest first; `deckName` gives a deck's name now, deleted or not. */
export function recent<D, C extends { deck: string }>(bin: readonly Binned<D, C>[], now: number, deckName: (id: string) => string | null): Deleted[] {
  const shared = ({ what, cards }: Binned<D, C>) => {
    const [deck, ...others] = new Set(cards.map((c) => c.deck));
    return what.kind === "card" && deck !== undefined && others.length === 0 ? deckName(deck) : null;
  };
  const since = now - KEPT_DAYS * DAY_MS;
  return bin
    .filter((b) => b.at > since)
    // Decks deleted together, A to Z.
    .sort((a, b) => b.at - a.at || compare(sortKey(a.name), sortKey(b.name)))
    .map((b) => ({ at: b.at, what: { ...b.what }, name: b.name, deck: shared(b), decks: b.decks.length, cards: b.cards.length }));
}

/** Whether two names point at the same deck, collection or card. */
export function sameThing(a: EntityRef, b: EntityRef): boolean {
  return a.kind === b.kind && a.id === b.id;
}
