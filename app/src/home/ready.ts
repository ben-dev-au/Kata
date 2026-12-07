// SPDX-License-Identifier: AGPL-3.0-or-later
// What Review due would ask now: every card due, then new cards up to what
// the library may still begin today (decision 47).
import type { DeckSummary } from "../core/api";

/** New cards Review due would ask in `deck` today. */
export function newOffered(deck: DeckSummary): number {
  return Math.min(deck.newCards, deck.newLeft);
}

/** Cards Review due would ask in `deck` now. */
export function readyIn(deck: DeckSummary): number {
  return deck.dueCards + newOffered(deck);
}

/** Across `decks`: the cards Review all would ask, the prompts they take, and how many decks they come from. */
export function readyAll(decks: readonly DeckSummary[]): { cards: number; prompts: number; from: number } {
  const left = decks[0]?.newLeft ?? 0;
  const fresh = Math.min(
    decks.reduce((sum, d) => sum + d.newCards, 0),
    left,
  );
  return {
    cards: decks.reduce((sum, d) => sum + d.dueCards, 0) + fresh,
    prompts: decks.reduce((sum, d) => sum + d.due, 0) + fresh,
    from: decks.filter((d) => readyIn(d) > 0).length,
  };
}
