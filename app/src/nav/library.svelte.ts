// SPDX-License-Identifier: AGPL-3.0-or-later
// The library as the screens see it: decks and collections from the core,
// looked up by id, read again after each change and when the day turns.
import type { CollectionSummary, CoreApi, DeckSummary } from "../core/api";
import { byId, groupedBy } from "./by-id";
import { today, untilMidnight } from "./day";

const MINUTE_MS = 60_000;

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
  /** The decks in each collection (`null` for none), grouped once per read. */
  #decksByCollection = $derived(groupedBy(this.decks, (d) => d.collection));

  constructor(core: CoreApi) {
    this.core = core;
  }

  /** How many reads have started; only the latest one's answer is shown. */
  #reads = 0;

  /**
   * Read the decks and collections for today; throws as the core does.
   * The day moves only with the counts read for it, so a failed read
   * leaves both as they were and the next check tries again. Reads can
   * finish out of order, so an older one finishing last is dropped.
   */
  async load(): Promise<void> {
    const read = ++this.#reads;
    // Today as the clock says now: it may have moved since the last read.
    const day = today();
    const [decks, collections] = await Promise.all([this.core.decks(day.getTime()), this.core.collections()]);
    if (read !== this.#reads) {
      return;
    }
    this.day = day;
    this.decks = decks;
    this.collections = collections;
  }

  /** Read again after a change, and tell the lists. */
  async reload(): Promise<void> {
    await this.load();
    this.changes += 1;
  }

  /**
   * Read again after a change that was saved; never throws. A failed read
   * keeps what is shown until the next change or focus reads again, and
   * the change itself still counts as saved.
   */
  async settle(): Promise<void> {
    await this.reload().catch(() => undefined);
  }

  /**
   * Keep `day` on today: checked at each local midnight, and each minute,
   * since the clock or the time zone can change with the app open. Read
   * the library again whenever the app comes back (window focus, or into
   * view on a phone), as another window may have changed it, or the
   * computer slept through midnight. Returns the function that stops
   * watching.
   */
  watchDay(): () => void {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () => {
      void this.settle();
    };
    const check = () => {
      if (today().getTime() !== this.day.getTime()) {
        read();
      }
    };
    const arm = () => {
      timer = setTimeout(() => {
        check();
        arm();
      }, untilMidnight());
    };
    const shown = () => {
      if (document.visibilityState === "visible") {
        read();
      }
    };
    arm();
    const minutely = setInterval(check, MINUTE_MS);
    window.addEventListener("focus", read);
    document.addEventListener("visibilitychange", shown);
    return () => {
      clearTimeout(timer);
      clearInterval(minutely);
      window.removeEventListener("focus", read);
      document.removeEventListener("visibilitychange", shown);
    };
  }

  deck(id: string): DeckSummary | undefined {
    return this.#decksById.get(id);
  }

  collection(id: string): CollectionSummary | undefined {
    return this.#collectionsById.get(id);
  }

  /** The decks in `collection`, or in none when it is `null`, in deck order. */
  decksIn(collection: string | null): readonly DeckSummary[] {
    return this.#decksByCollection.get(collection) ?? [];
  }
}
