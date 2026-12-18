// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Rewind in the made-up library (decision 71): with no change log to fold,
 * it keeps its whole state as each hour with writes ended, taken as the
 * first write of a later hour comes. A point is that hour, as the core's
 * points are.
 */

import type { RewindPreview } from "./api";

const HOUR_MS = 3_600_000;

/** A point to rewind to, as the core gives it. */
export interface FakePoint {
  key: string;
  hourMs: number;
}

const keyOf = (hour: number): string => `hour:${String(hour)}`;

export class FakeRewinds<S> {
  readonly #take: () => S;
  /** Each ended hour's state, by the hour's start. */
  readonly #kept = new Map<number, S>();
  /** The hour of the latest write, still open. */
  #hour: number | null = null;
  /** States kept just before each rewind, so it can be undone. */
  readonly #beforeRewinds = new Map<string, S>();

  constructor(take: () => S) {
    this.#take = take;
  }

  /** Before each write at `now`: an hour left behind is kept as it ended. */
  writing(now: number): void {
    const hour = Math.floor(now / HOUR_MS) * HOUR_MS;
    if (this.#hour !== null && hour !== this.#hour && !this.#kept.has(this.#hour)) {
      this.#kept.set(this.#hour, this.#take());
    }
    this.#hour = hour;
  }

  /** Hours with writes, newest first. */
  points(): FakePoint[] {
    const hours = [...this.#kept.keys()];
    if (this.#hour !== null && !this.#kept.has(this.#hour)) hours.push(this.#hour);
    return hours.sort((a, b) => b - a).map((hourMs) => ({ key: keyOf(hourMs), hourMs }));
  }

  /** Keeps `state`, as it was just before a rewind, under a key of its own: the point that undoes the rewind. */
  keepBeforeRewind(state: S): string {
    const key = `before:${String(this.#beforeRewinds.size + 1)}`;
    this.#beforeRewinds.set(key, state);
    return key;
  }

  /** The state at `key`: kept, `"now"` for the hour still open, or nothing for a key that isn't a point. */
  at(key: string): S | "now" | undefined {
    const before = this.#beforeRewinds.get(key);
    if (before !== undefined) return before;
    if (this.#hour !== null && key === keyOf(this.#hour) && !this.#kept.has(this.#hour)) return "now";
    for (const [hour, state] of this.#kept) {
      if (keyOf(hour) === key) return state;
    }
    return undefined;
  }
}

/** A library's state, reduced to what a rewind's preview counts. */
export interface Counted {
  /** Each collection, deck and card, by id, as text to compare. */
  readonly things: ReadonlyMap<string, string>;
  /** Each answer not undone, by id, with its card's id. */
  readonly answers: ReadonlyMap<string, string>;
  readonly settings: ReadonlyMap<string, string>;
}

/** What rewinding from `now` to `then` would undo, as the core counts it. */
export function previewOf(then: Counted, now: Counted): RewindPreview {
  let edits = 0;
  let added = 0;
  for (const [id, text] of now.things) {
    const was = then.things.get(id);
    if (was === undefined) added += 1;
    else if (was !== text) edits += 1;
  }
  const deleted = [...then.things.keys()].filter((id) => !now.things.has(id)).length;
  // Answers on cards made since and still here go with their cards (the
  // rewind deletes them); one undone since on a card there at the point
  // comes back, unless its card was deleted at the point (giving it back
  // would bring its card back).
  const answers = [...now.answers].filter(([id, card]) => !then.answers.has(id) && !(now.things.has(card) && !then.things.has(card))).length;
  const restoredAnswers = [...then.answers].filter(([id, card]) => !now.answers.has(id) && then.things.has(card)).length;
  const names = new Set([...now.settings.keys(), ...then.settings.keys()]);
  const settings = [...names].filter((name) => now.settings.get(name) !== then.settings.get(name)).length;
  return { answers, restoredAnswers, edits, added, deleted, settings, missingImages: 0 };
}
