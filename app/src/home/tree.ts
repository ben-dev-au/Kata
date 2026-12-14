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
    const sum = node.children.reduce((all, child) => addTotals(all, total(child)), node.totals);
    // New cards come from the core's count for the whole tree: adding up
    // each deck's own can count a slot a due card takes (decision 112).
    node.totals = { ...sum, newCards: node.deck.treeNewCards, fresh: sum.started + node.deck.treeNewCards };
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

/** Everything in `node`'s deck and the decks inside it, at every level. */
function allDecks(node: TreeNode): DeckSummary[] {
  const out: DeckSummary[] = [];
  const stack = [node];
  for (let next = stack.pop(); next; next = stack.pop()) {
    out.push(next.deck);
    stack.push(...next.children);
  }
  return out;
}

/** The ids of `node`'s deck and every deck inside it. */
export function idsIn(node: TreeNode): Set<string> {
  return new Set(allDecks(node).map((d) => d.id));
}

/**
 * `node`'s deck as studying it sees it: its own cards and every deck's inside
 * (decision 112), its counts added up and its new cards as the core counts
 * them for the whole tree. Its name, settings and dates stay its own.
 */
export function wholeDeck(node: TreeNode): DeckSummary {
  const decks = allDecks(node);
  const sum = (pick: (d: DeckSummary) => number) => decks.reduce((total, d) => total + pick(d), 0);
  return {
    ...node.deck,
    due: sum((d) => d.due),
    dueCards: sum((d) => d.dueCards),
    new: sum((d) => d.new),
    total: sum((d) => d.total),
    mastered: sum((d) => d.mastered),
    learning: sum((d) => d.learning),
    unreviewed: sum((d) => d.unreviewed),
    reviewedToday: sum((d) => d.reviewedToday),
    newCards: node.deck.treeNewCards,
    startedCards: sum((d) => d.startedCards),
    newTaken: sum((d) => d.newTaken),
    nextDue: node.totals.nextDue,
    lastStudied: node.totals.lastStudied,
  };
}
