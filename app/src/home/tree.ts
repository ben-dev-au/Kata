// SPDX-License-Identifier: AGPL-3.0-or-later
// Home's decks as a tree (decision 112): each deck with the decks inside it,
// and totals that add up everything under it. The core leaves hidden decks
// out, and everything inside a hidden deck is hidden too, so a deck whose
// parent isn't listed isn't shown either.
import type { DeckSummary } from "../core/api";
import { sortDecks, type SortChoice } from "./sort";
import { addTotals, ownTotals, type Totals } from "./totals";

export interface TreeNode {
  deck: DeckSummary;
  children: TreeNode[];
  /** The deck and everything inside it. */
  totals: Totals;
}

/** `decks` as trees, one per top deck, in the order given; `today` is `YYYY-MM-DD`, for learn-by dates. */
export function buildTree(decks: readonly DeckSummary[], today: string): TreeNode[] {
  const nodes = new Map(decks.map((deck) => [deck.id, { deck, children: [] as TreeNode[], totals: ownTotals(deck, today) }]));
  const tops: TreeNode[] = [];
  for (const node of nodes.values()) {
    const parent = node.deck.parent;
    if (parent === null) tops.push(node);
    else nodes.get(parent)?.children.push(node);
  }
  const total = (node: TreeNode): Totals => {
    node.totals = node.children.reduce((sum, child) => addTotals(sum, total(child)), node.totals);
    return node.totals;
  };
  for (const top of tops) total(top);
  return tops;
}

/** Every level of `nodes` in the order `choice` says. */
export function sortTree(nodes: readonly TreeNode[], choice: SortChoice): TreeNode[] {
  return sortDecks(nodes, choice).map((node) => ({ ...node, children: sortTree(node.children, choice) }));
}

/** How many decks are inside `node`, at every level. */
export function decksInside(node: TreeNode): number {
  return node.children.reduce((sum, child) => sum + 1 + decksInside(child), 0);
}

/** The node for `id`, and the path from the top to it, or `null` when it isn't in the tree. */
export function findNode(nodes: readonly TreeNode[], id: string): { node: TreeNode; path: TreeNode[] } | null {
  for (const node of nodes) {
    if (node.deck.id === id) return { node, path: [node] };
    const found = findNode(node.children, id);
    if (found) return { node: found.node, path: [node, ...found.path] };
  }
  return null;
}
