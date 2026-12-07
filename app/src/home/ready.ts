// SPDX-License-Identifier: AGPL-3.0-or-later
// What Review due would ask now: every card due, then new cards up to what
// the library may still begin today (decision 47).
import type { DeckSummary } from "../core/api";

/** Cards in the deck, but every one suspended: nothing can be studied. */
export function allSuspended(deck: DeckSummary): boolean {
  return deck.total > 0 && deck.mastered + deck.learning + deck.unreviewed === 0;
}

/** Cards Review due would ask in `deck` now: those due, those begun today with a side still new, and new ones up to the day's slots. */
export function readyIn(deck: DeckSummary): number {
  return deck.dueCards + deck.startedCards + deck.newCards;
}

/** Across `decks`: the cards Review all would ask, the prompts they take, and how many decks they come from. */
export function readyAll(decks: readonly DeckSummary[]): { cards: number; prompts: number; from: number } {
  // Review all shares the day's slots out oldest card first, so each deck asks only its share.
  const share = (d: DeckSummary) => d.dueCards + d.startedCards + d.newTaken;
  return {
    cards: decks.reduce((sum, d) => sum + share(d), 0),
    prompts: decks.reduce((sum, d) => sum + d.due + d.startedCards + d.newTaken, 0),
    from: decks.filter((d) => share(d) > 0).length,
  };
}

/** A deck row's line: how far along the deck is, resting when Review due would ask nothing. */
export function deckLine(deck: DeckSummary): string {
  if (deck.total === 0) {
    return "No cards yet";
  }
  const n = (count: number) => count.toLocaleString("en-AU");
  return `${n(deck.mastered)} of ${n(deck.total)} mastered${readyIn(deck) > 0 ? "" : ". Resting."}`;
}

/** About three reviews a minute. */
export const PER_MINUTE = 3;

/** What Review due on `deck` asks, and about how long: the cards due, then the new ones it takes today. */
export function reviewDueLine(deck: DeckSummary): string {
  const n = (count: number) => count.toLocaleString("en-AU");
  const cards = (count: number, what: string) => `${n(count)} ${what}${count === 1 ? "card" : "cards"}`;
  // A card begun today asks its new side too.
  const fresh = deck.startedCards + deck.newCards;
  const minutes = Math.max(1, Math.round((deck.due + fresh) / PER_MINUTE));
  let asks: string;
  if (fresh === 0) {
    asks = cards(deck.dueCards, "");
  } else {
    asks = deck.dueCards === 0 ? cards(fresh, "new ") : `${cards(deck.dueCards, "")} due and ${n(fresh)} new`;
  }
  return `${asks}, about ${String(minutes)} min`;
}
