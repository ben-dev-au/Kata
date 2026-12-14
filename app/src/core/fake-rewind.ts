// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Rewind in the made-up library (decision 71): with no change log to fold,
 * it keeps its whole state as each hour with writes ended, taken as the
 * first write of a later hour comes. A point is that hour, as the core's
 * points are.
 */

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

  /** The state at `key`: kept, `"now"` for the hour still open, or nothing for a key that isn't a point. */
  at(key: string): S | "now" | undefined {
    if (this.#hour !== null && key === keyOf(this.#hour) && !this.#kept.has(this.#hour)) return "now";
    for (const [hour, state] of this.#kept) {
      if (keyOf(hour) === key) return state;
    }
    return undefined;
  }
}
