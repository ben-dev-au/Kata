// SPDX-License-Identifier: AGPL-3.0-or-later
// Where a deck can move to (decision 112): the top of any collection, or
// inside any deck but itself and what is inside it. The list reads as the
// tree does, each collection then its decks by name; typing narrows it to
// decks whose names hold the words, each with where it is.
import type { CollectionSummary, DeckSummary } from "../core/api";
import { lowerText } from "../core/sort-key";

export interface Target {
  /** The deck to go inside, or `null` for a collection's top. */
  parent: string | null;
  collection: string | null;
  name: string;
  /** Where a found deck is, with typed words: "Uni › Biology". */
  path: string | null;
  depth: number;
  /** "Now here", or "This deck" for the one moving; such a row can't be picked. */
  tag: "Now here" | "This deck" | null;
}

const collator = new Intl.Collator("en-AU", { numeric: true, sensitivity: "base" });

/** The places `moving` can go, in `decks` (the live ones) and `collections`. */
export function moveTargets(moving: DeckSummary, decks: readonly DeckSummary[], collections: readonly CollectionSummary[], query: string): Target[] {
  const byId = new Map(decks.map((d) => [d.id, d]));
  const kids = new Map<string | null, DeckSummary[]>();
  for (const d of decks) {
    const list = kids.get(d.parent) ?? [];
    list.push(d);
    kids.set(d.parent, list);
  }
  const inside = new Set<string>();
  const mark = (id: string) => {
    inside.add(id);
    for (const k of kids.get(id) ?? []) mark(k.id);
  };
  mark(moving.id);
  const tag = (d: DeckSummary): Target["tag"] => (d.id === moving.id ? "This deck" : d.id === moving.parent ? "Now here" : null);
  const collectionName = new Map(collections.map((c) => [c.id, c.name]));
  const where = (d: DeckSummary): string => {
    const names: string[] = [];
    for (let p = d.parent === null ? undefined : byId.get(d.parent); p; p = p.parent === null ? undefined : byId.get(p.parent)) names.unshift(p.name);
    const top = d.collection === null ? "No collection" : (collectionName.get(d.collection) ?? "");
    return [top, ...names].join(" › ");
  };

  const words = lowerText(query.trim());
  if (words !== "") {
    return decks
      .filter((d) => lowerText(d.name).includes(words) && !inside.has(d.id))
      .sort((a, b) => collator.compare(a.name, b.name))
      .map((d) => ({ parent: d.id, collection: d.collection, name: d.name, path: where(d), depth: 0, tag: tag(d) }));
  }

  const out: Target[] = [];
  const walk = (list: readonly DeckSummary[], depth: number) => {
    for (const d of [...list].sort((a, b) => collator.compare(a.name, b.name))) {
      out.push({ parent: d.id, collection: d.collection, name: d.name, path: null, depth, tag: tag(d) });
      if (d.id !== moving.id) walk(kids.get(d.id) ?? [], depth + 1);
    }
  };
  const tops = (collection: string | null) => (kids.get(null) ?? []).filter((d) => d.collection === collection);
  const atTop = (collection: string | null): Target["tag"] => (moving.parent === null && moving.collection === collection ? "Now here" : null);
  for (const c of collections) {
    out.push({ parent: null, collection: c.id, name: c.name, path: null, depth: 0, tag: atTop(c.id) });
    walk(tops(c.id), 1);
  }
  out.push({ parent: null, collection: null, name: "No collection", path: null, depth: 0, tag: atTop(null) });
  walk(tops(null), 1);
  return out;
}
