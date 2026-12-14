// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { compareKeys, placeDecks, treeKey, type WrittenDeck } from "./fake-tree";

const ID = (n: number) => `00000000-0000-4000-8000-${n.toString(16).padStart(12, "0")}`;

function deck(n: number, name: string, more: Partial<WrittenDeck> = {}): WrittenDeck {
  return { id: ID(n), name, collection: null, parent: null, archived: false, parentSet: 0, ...more };
}

test("a deck takes its top deck's collection", () => {
  const places = placeDecks([deck(1, "Biology", { collection: "uni" }), deck(2, "Week 1", { collection: "work", parent: ID(1) }), deck(3, "Cells", { parent: ID(2) })], new Set());
  expect(places.get(ID(3))).toMatchObject({ parent: ID(2), collection: "uni" });
  expect(places.get(ID(2))?.collection).toBe("uni");
});

test("a loop puts the deck moved last at the top", () => {
  const places = placeDecks([deck(1, "Biology", { parent: ID(2), parentSet: 1 }), deck(2, "Statistics", { parent: ID(1), parentSet: 2 })], new Set());
  expect(places.get(ID(2))?.parent).toBeNull();
  expect(places.get(ID(1))?.parent).toBe(ID(2));
});

test("archiving a parent hides everything under it", () => {
  const places = placeDecks([deck(1, "Old", { archived: true }), deck(2, "Week", { parent: ID(1) }), deck(3, "Cells", { parent: ID(2) })], new Set());
  expect([1, 2, 3].map((n) => places.get(ID(n))?.hidden)).toEqual([true, true, true]);
});

test("archiving a collection hides its decks", () => {
  const places = placeDecks([deck(1, "Biology", { collection: "uni" }), deck(2, "Week", { parent: ID(1) })], new Set(["uni"]));
  expect(places.get(ID(2))?.hidden).toBe(true);
});

test("a deck whose parent is gone sits at the top", () => {
  const places = placeDecks([deck(2, "Week", { parent: ID(9), collection: "work" })], new Set());
  expect(places.get(ID(2))).toMatchObject({ parent: null, collection: "work" });
});

test("a chain ten thousand deep places without overflowing", () => {
  const decks = Array.from({ length: 10_000 }, (_, i) => deck(i + 1, `D${String(i)}`, { parent: i === 0 ? null : ID(i), archived: i === 0 }));
  const places = placeDecks(decks.reverse(), new Set());
  expect(places.get(ID(10_000))?.hidden).toBe(true);
});

test("tree order puts a deck before what is inside it, then its next sibling", () => {
  const places = placeDecks([deck(1, "anatomy"), deck(2, "zoo", { parent: ID(1) }), deck(3, "Anatomy B"), deck(4, "Biology")], new Set());
  const key = (n: number) => places.get(ID(n))?.path ?? new Uint8Array();
  expect(compareKeys(key(1), key(2))).toBeLessThan(0);
  expect(compareKeys(key(2), key(3))).toBeLessThan(0);
  expect(compareKeys(key(3), key(4))).toBeLessThan(0);
});

test("the key matches the core's bytes", () => {
  // Name bytes raised by one, a 0, then the id's 16 bytes, as `tree_key` writes them.
  expect([...treeKey(new Uint8Array(0), "Ab", ID(1))]).toEqual([0x62, 0x63, 0, 0, 0, 0, 0, 0, 0, 0x40, 0, 0x80, 0, 0, 0, 0, 0, 0, 1]);
});

test("tree order folds marks and case as the deck list did", () => {
  const places = placeDecks([deck(1, "Zoo"), deck(2, "Ébène"), deck(3, "eau")], new Set());
  const key = (n: number) => places.get(ID(n))?.path ?? new Uint8Array();
  expect(compareKeys(key(3), key(2))).toBeLessThan(0);
  expect(compareKeys(key(2), key(1))).toBeLessThan(0);
});

test("very_deep_decks_still_sort_after_their_parents", () => {
  // Past the key's size limit, with each deck's id before its parent's.
  let above: Uint8Array = new Uint8Array(0);
  const keys: Uint8Array[] = [];
  for (let level = 0; level < 16; level += 1) {
    above = treeKey(above, `${String(level).padStart(2, "0")}${"n".repeat(62)}`, ID(100 - level));
    keys.push(above);
  }
  for (let i = 1; i < keys.length; i += 1) {
    expect(compareKeys(keys[i - 1] ?? new Uint8Array(0), keys[i] ?? new Uint8Array(0)), `level ${String(i)}`).toBeLessThan(0);
  }
});
