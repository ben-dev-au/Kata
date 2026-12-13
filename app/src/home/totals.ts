// SPDX-License-Identifier: AGPL-3.0-or-later
// What a deck card shows and sorts by, for a deck and everything inside it:
// counts add up, the latest dates win, and the soonest learn-by date wins.
import type { DeckSummary } from "../core/api";

export interface Totals {
  /** Cards with a prompt due now. */
  dueCards: number;
  /** Prompts due now. */
  due: number;
  /** New cards Review due takes today, those begun today included. */
  fresh: number;
  /** Reviews since the day began. */
  reviewedToday: number;
  total: number;
  mastered: number;
  learning: number;
  unreviewed: number;
  lastStudied: number | null;
  changed: number;
  /** The soonest learn-by date still to come, `YYYY-MM-DD`; `null` for none. */
  learnBy: string | null;
  /** The earliest time a card comes due again, when nothing is due now. */
  nextDue: number | null;
}

/** The deck's own totals, on `today` (`YYYY-MM-DD`). */
export function ownTotals(deck: DeckSummary, today: string): Totals {
  return {
    dueCards: deck.dueCards,
    due: deck.due,
    fresh: deck.startedCards + deck.newCards,
    reviewedToday: deck.reviewedToday,
    total: deck.total,
    mastered: deck.mastered,
    learning: deck.learning,
    unreviewed: deck.unreviewed,
    lastStudied: deck.lastStudied,
    changed: deck.changed,
    learnBy: deck.assessments.find((date) => date >= today) ?? null,
    nextDue: deck.nextDue,
  };
}

const later = (a: number | null, b: number | null) => (a === null ? b : b === null ? a : Math.max(a, b));
const sooner = <T extends number | string>(a: T | null, b: T | null) => (a === null ? b : b === null ? a : a < b ? a : b);

/** `a` and `b` together. */
export function addTotals(a: Totals, b: Totals): Totals {
  return {
    dueCards: a.dueCards + b.dueCards,
    due: a.due + b.due,
    fresh: a.fresh + b.fresh,
    reviewedToday: a.reviewedToday + b.reviewedToday,
    total: a.total + b.total,
    mastered: a.mastered + b.mastered,
    learning: a.learning + b.learning,
    unreviewed: a.unreviewed + b.unreviewed,
    lastStudied: later(a.lastStudied, b.lastStudied),
    changed: Math.max(a.changed, b.changed),
    learnBy: sooner(a.learnBy, b.learnBy),
    nextDue: sooner(a.nextDue, b.nextDue),
  };
}
