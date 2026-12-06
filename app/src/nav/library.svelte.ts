// SPDX-License-Identifier: AGPL-3.0-or-later
// The library as the screens see it: decks and collections from the core,
// looked up by id, read again after each change and when the day turns.
import type { CollectionSummary, CoreApi, DeckSummary } from "../core/api";
import { byId } from "./by-id";
import { today, untilMidnight } from "./day";

export class Library {
  readonly core: CoreApi;
  decks = $state.raw<readonly DeckSummary[]>([]);
  collections = $state.raw<readonly CollectionSummary[]>([]);
  /** The start of the user's day; today's review counts run from it. */
  day = $state.raw(today());
  /** Bumped on each reload; lists read it to fetch again. */
  changes = $state(0);
  #decksById = $derived(byId(this.decks));
  #collectionsById = $derived(byId(this.collections));

  constructor(core: CoreApi) {
    this.core = core;
  }

  /** Read the decks and collections; throws as the core does. */
  async load(): Promise<void> {
    const [decks, collections] = await Promise.all([this.core.decks(this.day.getTime()), this.core.collections()]);
    this.decks = decks;
    this.collections = collections;
  }

  /** Read again after a change, and tell the lists. */
  async reload(): Promise<void> {
    await this.load();
    this.changes += 1;
  }

  /**
   * Keep `day` on today: check at each local midnight, and when the window
   * comes back (a computer asleep at midnight runs no timer). Returns the
   * function that stops watching.
   */
  watchDay(): () => void {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = () => {
      const now = today();
      if (now.getTime() !== this.day.getTime()) {
        this.day = now;
        // A failed read keeps the counts already shown; the next change or
        // focus reads again.
        this.reload().catch(() => undefined);
      }
    };
    const arm = () => {
      timer = setTimeout(() => {
        check();
        arm();
      }, untilMidnight());
    };
    arm();
    window.addEventListener("focus", check);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", check);
    };
  }

  deck(id: string): DeckSummary | undefined {
    return this.#decksById.get(id);
  }

  collection(id: string): CollectionSummary | undefined {
    return this.#collectionsById.get(id);
  }

  /** The decks in `collection`, or in none when it is `null`. */
  decksIn(collection: string | null): DeckSummary[] {
    return this.decks.filter((d) => d.collection === collection);
  }
}
