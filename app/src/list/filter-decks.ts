// SPDX-License-Identifier: AGPL-3.0-or-later
// The decks a list's filter offers: each for its own cards, with the decks
// inside it below it.
import type { TreeNode } from "../home/tree";
import { idsIn, sortTree } from "../home/tree";
import type { TickLine } from "./Ticks.svelte";

export interface FilterDeck extends TickLine {
  /** What ticking it ticks: itself and every deck inside it. */
  readonly takes: readonly string[];
}

function linesOf(nodes: readonly TreeNode[], depth: number): FilterDeck[] {
  return nodes.flatMap((node) => [{ id: node.deck.id, name: node.deck.name, depth, takes: [...idsIn(node)] }, ...linesOf(node.children, depth + 1)]);
}

/** Every deck in `nodes`, by name, each followed by those inside it. */
export function filterDecks(nodes: readonly TreeNode[]): FilterDeck[] {
  return linesOf(sortTree(nodes, { key: "name", way: "usual" }), 0);
}

/** The decks of `node`'s own page: its own cards, then each deck inside it. */
export function filterDecksIn(node: TreeNode): FilterDeck[] {
  if (node.children.length === 0) return [];
  return [{ id: node.deck.id, name: `${node.deck.name} only`, takes: [node.deck.id] }, ...filterDecks(node.children)];
}
