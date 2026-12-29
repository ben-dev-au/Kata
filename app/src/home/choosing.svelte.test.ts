// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { Choosing } from "./choosing.svelte";
import type { TreeNode } from "./tree";

const node = (id: string, ...children: TreeNode[]): TreeNode => ({ deck: { id, name: `Deck ${id}` } as DeckSummary, children, totals: {} as TreeNode["totals"] });
const TREE = [node("A", node("A1", node("A1a")), node("A2")), node("B"), node("C")];
const ids = (choosing: Choosing) => choosing.chosen.map((deck) => deck.id);

test("a chosen deck takes what is inside it, which counts once", () => {
  const choosing = new Choosing(() => TREE);
  choosing.choose(["A1a"], true);
  expect([choosing.mark("A1a"), choosing.mark("A1"), choosing.mark("A"), choosing.mark("A2")].map((m) => m.tick)).toEqual(["on", "some", "some", "off"]);
  choosing.choose(["A"], true);
  expect(ids(choosing)).toEqual(["A"]);
  expect(choosing.mark("A1a")).toEqual({ tick: "on", goesWith: "Deck A" });
  // Unticked, it leaves nothing chosen: not what was chosen inside it before.
  choosing.choose(["A"], false);
  expect(ids(choosing)).toEqual([]);
  expect(choosing.mark("A1a").tick).toBe("off");
});

test("a collection's tick says whether all, some or none of its decks are chosen", () => {
  const choosing = new Choosing(() => TREE);
  expect(choosing.among(TREE)).toBe("off");
  choosing.choose(["A2"], true);
  expect(choosing.among(TREE)).toBe("some");
  choosing.choose(["A", "B", "C"], true);
  expect(choosing.among(TREE)).toBe("on");
  choosing.choose(["B"], false);
  expect(choosing.among(TREE)).toBe("some");
  expect(ids(choosing)).toEqual(["A", "C"]);
  expect(choosing.among([])).toBe("off");
});

test("a deck deleted elsewhere is no longer chosen, and one moved inside another chosen goes with it", () => {
  let tree = $state.raw(TREE);
  const choosing = new Choosing(() => tree);
  choosing.choose(["A", "B", "C"], true);
  tree = [node("A", node("C"))];
  expect(ids(choosing)).toEqual(["A"]);
  expect(choosing.mark("C").goesWith).toBe("Deck A");
  // Unticked, it takes that one with it.
  choosing.choose(["A"], false);
  expect(ids(choosing)).toEqual([]);
});

test("what was done is said until something is chosen, and choosing goes on", () => {
  const choosing = new Choosing(() => TREE);
  choosing.start();
  choosing.choose(["B"], true);
  choosing.finish("Deck B moved to Uni.");
  expect([choosing.on, choosing.said, ids(choosing)]).toEqual([true, "Deck B moved to Uni.", []]);
  choosing.choose(["C"], true);
  expect(choosing.said).toBe("");
  choosing.stop();
  expect([choosing.on, ids(choosing)]).toEqual([false, []]);
});
