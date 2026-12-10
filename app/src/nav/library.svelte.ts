// SPDX-License-Identifier: AGPL-3.0-or-later
// The library as the screens see it: decks and collections from the core,
// looked up by id, read again after each change and when the day turns.
import { unknownZone, type CollectionSummary, type CoreApi, type Day, type DeckSummary } from "../core/api";
import { byId, groupedBy } from "./by-id";
import { deviceZone } from "../core/zoned";
import { dateOf, dayNow, untilMidnight, zoneInUse } from "./day";

const MINUTE_MS = 60_000;

/** The decks as read, the day they were read for, and the zone the core refused, if it did. */
interface DecksRead {
  decks: readonly DeckSummary[];
  day: Day;
  refused: string | null;
}

export class Library {
  readonly core: CoreApi;
  decks = $state.raw<readonly DeckSummary[]>([]);
  collections = $state.raw<readonly CollectionSummary[]>([]);
  /** The day the decks were read for: the zone in use and the instant of the read. */
  day = $state.raw<Day>(dayNow(zoneInUse(null)));
  /** That day's date, as days since 1970-01-01. */
  date = $derived(dateOf(this.day));
  /**
   * The device's time zone when the core doesn't know it, as the core named
   * it; days are counted in UTC meanwhile, and a notice says so. `null` when
   * the core knows the device's zone.
   */
  unknownZone = $state<string | null>(null);
  /** Bumped on each reload; lists read it to fetch again. */
  changes = $state(0);
  /** Whether the latest read failed, so what is shown may be out of date. */
  unread = $state(false);
  #decksById = $derived(byId(this.decks));
  #collectionsById = $derived(byId(this.collections));
  /** The decks in each collection (`null` for none), grouped once per read. */
  #decksByCollection = $derived(groupedBy(this.decks, (d) => d.collection));

  constructor(core: CoreApi) {
    this.core = core;
  }

  /** How many reads have started; only the latest one's answer is shown. */
  #reads = 0;
  /** The latest read, which an older one waits for. */
  #latest: Promise<void> = Promise.resolve();
  /** The device's time zone when the decks were last read: a change (a flight, say) reads again. */
  #zoneRead = deviceZone();

  /**
   * Read the decks and collections for today; throws as the core does.
   * The day moves only with the counts read for it, so a failed read
   * leaves both as they were and the next check tries again. Reads can
   * finish out of order: one that a newer read overtook shows nothing,
   * and ends when the newer one does, with its outcome, so whoever waits
   * on it sees the library as read after it.
   */
  load(): Promise<void> {
    const read = ++this.#reads;
    // Today as the clock says now, in the device's zone as it is now: either
    // may have moved since the last read.
    const latest = this.#read(read, dayNow(deviceZone()));
    this.#latest = latest;
    return latest;
  }

  /** Today as the clock says now, in the zone days are counted in: what a page asks the core for. */
  now(): Day {
    return dayNow(zoneInUse(this.unknownZone));
  }

  /**
   * The decks on `day`; when the core doesn't know its zone, on the same
   * instant's UTC day instead, with the zone it refused.
   */
  async #decksOn(day: Day): Promise<DecksRead> {
    try {
      return { decks: await this.core.decks(day), day, refused: null };
    } catch (error) {
      const refused = unknownZone(error);
      if (refused === null) {
        throw error;
      }
      const utc = { zone: "UTC", now: day.now };
      return { decks: await this.core.decks(utc), day: utc, refused };
    }
  }

  async #read(read: number, asked: Day): Promise<void> {
    let found: DecksRead;
    let collections: readonly CollectionSummary[];
    try {
      [found, collections] = await Promise.all([this.#decksOn(asked), this.core.collections()]);
    } catch (error) {
      if (read !== this.#reads) {
        return this.#latest;
      }
      this.unread = true;
      throw error;
    }
    if (read !== this.#reads) {
      return this.#latest;
    }
    this.day = found.day;
    this.unknownZone = found.refused;
    this.#zoneRead = asked.zone;
    this.decks = found.decks;
    this.collections = collections;
    this.unread = false;
  }

  /**
   * Read again after a change, and tell the lists, even if this read
   * fails: they read the core themselves.
   */
  async reload(): Promise<void> {
    try {
      await this.load();
    } finally {
      this.changes += 1;
    }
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
   * Keep `day` on today: checked at each midnight in the zone in use, and
   * each minute, since the clock or the time zone can change with the app
   * open (a new zone reads again at once, its day or not). Read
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
      if (deviceZone() !== this.#zoneRead || dateOf(this.now()) !== this.date) {
        read();
      }
    };
    const arm = () => {
      timer = setTimeout(
        () => {
          check();
          arm();
        },
        untilMidnight(zoneInUse(this.unknownZone)),
      );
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
