// SPDX-License-Identifier: AGPL-3.0-or-later
// What Review due would ask now: every card due, then new cards up to what
// the library may still begin today (decision 47).
import type { DeckSummary, Today } from "../core/api";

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

const n = (count: number) => count.toLocaleString("en-AU");

/** With a daily time: the cards today offers (each once), the prompts they take, and how many decks they come from. */
export function todayReady(today: Today): { cards: number; prompts: number; from: number } {
  return {
    cards: new Set(today.offered.map((p) => p.card)).size,
    prompts: today.offered.length,
    from: today.byDeck.filter(([, count]) => count > 0).length,
  };
}

/** About how long today's offer takes: three a minute, but never more than the minutes left, which the offer was fitted to. */
export function todayMinutes(today: Today): number {
  const estimate = Math.max(1, Math.round(today.offered.length / PER_MINUTE));
  return today.minutesLeft === null ? estimate : Math.max(1, Math.min(today.minutesLeft, estimate));
}

/** The day's time in whole minutes. */
function dailyMinutes(today: Today): number {
  return Math.round((today.budgetMs ?? 0) / 60_000);
}

/** The core counts catching up a year ahead at most: this many days means not within the year. */
const PAST_A_YEAR = 366;

/** "Catching up on what's waiting: about 4 days at 15 minutes" ("more than a year" past one) for the days `catchingUp` read, at `today`'s daily time. The promise covers what waits today and its returns, not cards added later. */
export function catchingUpLine(days: number, today: Today): string {
  const time = days >= PAST_A_YEAR ? "more than a year" : `about ${n(days)} ${days === 1 ? "day" : "days"}`;
  return `Catching up on what's waiting: ${time} at ${String(dailyMinutes(today))} minutes`;
}

/** The longest line `catchingUpLine` gives at `today`'s daily time: Home keeps room for it while the estimate is read. */
export function catchingUpRoom(today: Today): string {
  return catchingUpLine(PAST_A_YEAR, today);
}

/** "12 nice-to-learn cards are waiting", or `null` when none are. */
export function niceLine(waiting: number): string | null {
  if (waiting === 0) {
    return null;
  }
  return waiting === 1 ? "1 nice-to-learn card is waiting" : `${n(waiting)} nice-to-learn cards are waiting`;
}

const WEEKDAY = new Intl.DateTimeFormat("en-AU", { weekday: "long", timeZone: "UTC" });
const DATE = new Intl.DateTimeFormat("en-AU", { day: "numeric", month: "long", timeZone: "UTC" });

/** A holiday ending on local day `until` (days since 1970), as seen on local day `day`: by name within the week. */
export function holidayLine(until: number, day: number): string {
  if (until <= day) {
    return "On holiday today";
  }
  const date = new Date(until * 86_400_000);
  return `On holiday until ${until - day < 7 ? WEEKDAY.format(date) : DATE.format(date)}`;
}
