// SPDX-License-Identifier: AGPL-3.0-or-later
// Decks inside decks in the stand-in, by the core's rules (decisions 115,
// 116 and 118): where each deck sits, its collection, its place in tree
// order, and whether it is hidden. Worked out on demand from the fields as
// written, without recursion, so a loop or a deep chain never overflows.

import { sortKey } from "./fake-fold";

/** A deck's fields as written. */
export interface WrittenDeck {
  id: string;
  name: string;
  collection: string | null;
  parent: string | null;
  archived: boolean;
  /** When its parent was last set, to cut a loop at the deck moved last. */
  parentSet: number;
}

/** Where a deck sits. */
export interface Place {
  parent: string | null;
  collection: string | null;
  /** Its key in tree order, compared byte by byte. */
  path: Uint8Array;
  hidden: boolean;
}

const NAME_BYTES = 64;
const PATH_BYTES = 1024;
/** As the core: a longer key is cut here and followed by its depth below the cut. */
const CUT_BYTES = PATH_BYTES - 4;
const encoder = new TextEncoder();

/** The core's id bytes for an id spelled `xxxxxxxx-xxxx-...`. */
function idBytes(id: string): Uint8Array {
  const hex = id.replaceAll("-", "");
  const bytes = new Uint8Array(16);
  for (let i = 0; i < 16; i += 1) bytes[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16) || 0;
  return bytes;
}

/** As the core's `tree_key`: the name folded as lists fold it (marks dropped, case ignored), each byte raised by one, a 0, then the id. */
export function treeKey(above: Uint8Array, name: string, id: string): Uint8Array {
  if (above.length === PATH_BYTES) {
    // Under a cut key: the same cut, one level deeper.
    const key = above.slice();
    new DataView(key.buffer).setUint32(CUT_BYTES, Math.min(0xffff_ffff, new DataView(above.buffer, above.byteOffset).getUint32(CUT_BYTES) + 1));
    return key;
  }
  const own = encoder.encode(sortKey(name)).slice(0, NAME_BYTES).map((b) => b + 1);
  const full = new Uint8Array(above.length + own.length + 17);
  full.set(above, 0);
  full.set(own, above.length);
  full[above.length + own.length] = 0;
  full.set(idBytes(id), above.length + own.length + 1);
  if (full.length <= CUT_BYTES) return full;
  const key = new Uint8Array(PATH_BYTES);
  key.set(full.subarray(0, CUT_BYTES));
  return key;
}

/** Byte order, as SQLite compares blobs. */
export function compareKeys(a: Uint8Array, b: Uint8Array): number {
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i += 1) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d !== 0) return d;
  }
  return a.length - b.length;
}

/** Every deck's place. `archivedCollections` holds the live collections archived. */
export function placeDecks(decks: readonly WrittenDeck[], archivedCollections: ReadonlySet<string>): Map<string, Place> {
  const byId = new Map(decks.map((d) => [d.id, d]));
  const placed = new Map<string, Place>();
  const cut = new Set<string>();
  const parentOf = (id: string): string | null => {
    if (cut.has(id)) return null;
    const parent = byId.get(id)?.parent ?? null;
    return parent !== null && parent !== id && byId.has(parent) ? parent : null;
  };
  const workOut = (deck: WrittenDeck): Place => {
    const parent = parentOf(deck.id);
    const above = parent === null ? undefined : placed.get(parent);
    if (above) return { parent, collection: above.collection, path: treeKey(above.path, deck.name, deck.id), hidden: deck.archived || above.hidden };
    return {
      parent: null,
      collection: deck.collection,
      path: treeKey(new Uint8Array(0), deck.name, deck.id),
      hidden: deck.archived || (deck.collection !== null && archivedCollections.has(deck.collection)),
    };
  };
  for (const start of decks) {
    for (;;) {
      const chain: string[] = [];
      const at = new Map<string, number>();
      let id: string | null = start.id;
      let looped = -1;
      while (id !== null && !placed.has(id)) {
        const seen = at.get(id);
        if (seen !== undefined) {
          looped = seen;
          break;
        }
        at.set(id, chain.length);
        chain.push(id);
        id = parentOf(id);
      }
      if (looped >= 0) {
        // Cut the loop at the deck whose parent was set last, and walk again.
        const last = chain.slice(looped).reduce((a, b) => {
          const x = byId.get(a)?.parentSet ?? 0;
          const y = byId.get(b)?.parentSet ?? 0;
          return y > x || (y === x && compareKeys(idBytes(b), idBytes(a)) > 0) ? b : a;
        });
        cut.add(last);
        continue;
      }
      for (const deckId of chain.reverse()) {
        const deck = byId.get(deckId);
        if (deck) placed.set(deckId, workOut(deck));
      }
      break;
    }
  }
  return placed;
}
