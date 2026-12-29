// SPDX-License-Identifier: AGPL-3.0-or-later
// Where a deck can move to (decision 112): the top of any collection, or
// inside any deck but itself and what is inside it. The list reads as the
// tree does, each collection then its decks by name; typing narrows it to
// decks whose names hold the words, each with where it is.
import type { CollectionSummary, DeckSummary } from "../core/api";
import { lowerText } from "../core/sort-key";
import { NO_COLLECTION } from "../nav/page-names";

export interface Target {
  /** The deck to go inside, or `null` for a collection's top. */
  parent: string | null;
  collection: string | null;
  name: string;
  /** Where a found deck is, with typed words: "Uni › Biology". */
  path: string | null;
  depth: number;
  /** "Now here" where every one moving is, or that it's one of them; such a row can't be picked. */
  tag: "Now here" | "This deck" | "Moving" | null;
}

const collator = new Intl.Collator("en-AU", { numeric: true, sensitivity: "base" });

/** The places all of `moving` can go, in `decks` (the live ones) and `collections`. */
export function moveTargets(moving: readonly DeckSummary[], decks: readonly DeckSummary[], collections: readonly CollectionSummary[], query: string): Target[] {
  const byId = new Map(decks.map((d) => [d.id, d]));
  const kids = new Map<string | null, DeckSummary[]>();
  for (const d of decks) {
    const list = kids.get(d.parent) ?? [];
    list.push(d);
    kids.set(d.parent, list);
  }
  // As they are now: another device may have moved or deleted one since they were picked. A hidden one isn't in `decks`.
  const live = moving.flatMap((m) => byId.get(m.id) ?? (m.hidden ? [m] : []));
  const allAt = (at: (d: DeckSummary) => boolean) => live.length > 0 && live.every(at);
  const inside = new Set<string>();
  const mark = (id: string) => {
    inside.add(id);
    for (const k of kids.get(id) ?? []) mark(k.id);
  };
  const ids = new Set(moving.map((d) => d.id));
  for (const id of ids) mark(id);
  const tag = (d: DeckSummary): Target["tag"] => (ids.has(d.id) ? (ids.size === 1 ? "This deck" : "Moving") : allAt((m) => m.parent === d.id) ? "Now here" : null);
  const collectionName = new Map(collections.map((c) => [c.id, c.name]));
  const where = (d: DeckSummary): string => {
    const names: string[] = [];
    for (let p = d.parent === null ? undefined : byId.get(d.parent); p; p = p.parent === null ? undefined : byId.get(p.parent)) names.unshift(p.name);
    const top = d.collection === null ? NO_COLLECTION : (collectionName.get(d.collection) ?? "");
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
      if (!ids.has(d.id)) walk(kids.get(d.id) ?? [], depth + 1);
    }
  };
  const tops = (collection: string | null) => (kids.get(null) ?? []).filter((d) => d.collection === collection);
  const atTop = (collection: string | null): Target["tag"] => (allAt((m) => m.parent === null && m.collection === collection) ? "Now here" : null);
  for (const c of collections) {
    out.push({ parent: null, collection: c.id, name: c.name, path: null, depth: 0, tag: atTop(c.id) });
    walk(tops(c.id), 1);
  }
  out.push({ parent: null, collection: null, name: NO_COLLECTION, path: null, depth: 0, tag: atTop(null) });
  walk(tops(null), 1);
  return out;
}
