// SPDX-License-Identifier: AGPL-3.0-or-later
// The library as the screens see it: decks and collections from the core,
// looked up by id, read again after each change and when the day turns.
import { unknownZone, type CollectionSummary, type CoreApi, type CountedDay, type Day, type DeckList, type DeckSummary, type NextDue, type Scope } from "../core/api";
import { byId, groupedBy } from "./by-id";
import { deviceZone } from "../core/zoned";
import { dayNow, zoneInUse } from "./day";

const MINUTE_MS = 60_000;

/** The decks as read with the day the core counted, the day asked for, and the zone the core refused, if it did. */
interface DecksRead {
  read: DeckList;
  day: Day;
  refused: string | null;
}

export class Library {
  readonly core: CoreApi;
  decks = $state.raw<readonly DeckSummary[]>([]);
  /** The decks `decks` leaves out (archived, or under or in something archived), for a deck page and Browse to name. */
  hiddenDecks = $state.raw<readonly DeckSummary[]>([]);
  collections = $state.raw<readonly CollectionSummary[]>([]);
  /** The day the decks were asked for: the zone in use and the instant of the read. */
  day = $state.raw<Day>(dayNow(zoneInUse(null)));
  /**
   * That day as the core counted it: its date and edges. The app's one
   * source of dates and midnights; `null` until the first read.
   */
  dayRead = $state.raw<CountedDay | null>(null);
  /** The core's date for today, as days since 1970-01-01; `null` until the first read. */
  date = $derived(this.dayRead?.localDay ?? null);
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
  #hiddenById = $derived(byId(this.hiddenDecks));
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
  /** Told after each read, to wait for the end of the day it read. */
  #onRead: (() => void) | null = null;

  /**
   * Whether the day last read still holds: the core's day hasn't ended (or
   * begun), and the device is in the same zone. While it does, `date` is the
   * core's date for now.
   */
  dayHolds(): boolean {
    const day = this.dayRead;
    const now = Date.now();
    return day !== null && deviceZone() === this.#zoneRead && day.startMs <= now && now < day.endMs;
  }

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
   * `ask` on today. When the core refuses the zone (the device moved before
   * the library read again), read the library, which then counts days in UTC
   * and says so, and ask once more on its day. The core still judges the zone.
   */
  async askToday<T>(ask: (day: Day) => Promise<T>): Promise<T> {
    try {
      return await ask(this.now());
    } catch (error) {
      if (unknownZone(error) === null) {
        throw error;
      }
      await this.load();
      return ask(this.now());
    }
  }

  /**
   * `ask` on `day`; when the core doesn't know its zone, on the same
   * instant's UTC day instead, with the zone it refused.
   */
  async #inZone<T>(day: Day, ask: (day: Day) => Promise<T>): Promise<{ found: T; day: Day; refused: string | null }> {
    try {
      return { found: await ask(day), day, refused: null };
    } catch (error) {
      const refused = unknownZone(error);
      if (refused === null) {
        throw error;
      }
      const utc = { zone: "UTC", now: day.now };
      return { found: await ask(utc), day: utc, refused };
    }
  }

  async #decksOn(day: Day): Promise<DecksRead> {
    const { found, day: read, refused } = await this.#inZone(day, (d) => this.core.decks(d));
    return { read: found, day: read, refused };
  }

  /**
   * When something in `scope` is next due, dated by the core in the zone in
   * use; a zone the core refuses falls back to UTC, and the notice says so,
   * as the deck list's read does, and the library is then read again on the
   * UTC day, so its date and counts agree with the stamp; a failed read
   * leaves `unread` set, as any read does. A read of the decks that started
   * meanwhile has the newer word on the zone, so this one leaves both to it.
   */
  async nextDue(scope: Scope): Promise<NextDue | null> {
    const reads = this.#reads;
    const { found, refused } = await this.#inZone(this.now(), (d) => this.core.nextDue(scope, d));
    if (refused !== null && reads === this.#reads) {
      this.unknownZone = refused;
      await this.#readInUtc(refused).catch(() => undefined);
    }
    return found;
  }

  /** Read again on the UTC day, as the core refused the device's zone `refused`. */
  async #readInUtc(refused: string): Promise<void> {
    const read = ++this.#reads;
    const latest = this.#read(read, { zone: "UTC", now: Date.now() }, refused);
    this.#latest = latest;
    try {
      await latest;
    } finally {
      this.changes += 1;
    }
  }

  /** Reads on `asked`; `refused` is the device's zone when the core is known to refuse it and `asked` is already UTC. */
  async #read(read: number, asked: Day, refused: string | null = null): Promise<void> {
    let found: DecksRead;
    let hidden: readonly DeckSummary[];
    let collections: readonly CollectionSummary[];
    try {
      [{ found, hidden }, collections] = await Promise.all([
        // The hidden decks on the day the shown ones were counted, so both agree.
        this.#decksOn(asked).then(async (found) => ({ found, hidden: await this.core.hiddenDecks(found.day) })),
        this.core.collections(),
      ]);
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
    this.dayRead = found.read.day;
    this.unknownZone = found.refused ?? refused;
    this.#zoneRead = refused ?? asked.zone;
    this.decks = found.read.decks;
    this.hiddenDecks = hidden;
    this.collections = collections;
    this.unread = false;
    this.#onRead?.();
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
   * Keep `day` on today: read again when the core's day ends, and checked
   * each minute, since the clock or the time zone can change with the app
   * open (a new zone reads again at once, its day or not). The day's end is
   * the core's, never one worked out here. Read
   * the library again whenever the app comes back (window focus, or into
   * view on a phone), as another window may have changed it, or another
   * app changes it through Connections, or the
   * computer slept through midnight. Returns the function that stops
   * watching.
   */
  watchDay(): () => void {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () => {
      void this.settle();
    };
    const check = () => {
      if (!this.dayHolds()) {
        read();
      }
    };
    // At the end of the day last read; each read waits for its own day's end.
    const arm = () => {
      clearTimeout(timer);
      const end = this.dayRead?.endMs;
      if (end !== undefined) {
        timer = setTimeout(check, Math.max(0, end - Date.now()));
      }
    };
    this.#onRead = arm;
    const shown = () => {
      if (document.visibilityState === "visible") {
        read();
      }
    };
    arm();
    // Another app (through Connections) changed it.
    const stopElsewhere = this.core.onChangedElsewhere(read);
    const minutely = setInterval(check, MINUTE_MS);
    window.addEventListener("focus", read);
    document.addEventListener("visibilitychange", shown);
    return () => {
      stopElsewhere();
      this.#onRead = null;
      clearTimeout(timer);
      clearInterval(minutely);
      window.removeEventListener("focus", read);
      document.removeEventListener("visibilitychange", shown);
    };
  }

  /** A live deck by id, shown or hidden; `deck.hidden` says which. */
  deck(id: string): DeckSummary | undefined {
    return this.#decksById.get(id) ?? this.#hiddenById.get(id);
  }

  collection(id: string): CollectionSummary | undefined {
    return this.#collectionsById.get(id);
  }

  /** The decks in `collection`, or in none when it is `null`, in deck order. */
  decksIn(collection: string | null): readonly DeckSummary[] {
    return this.#decksByCollection.get(collection) ?? [];
  }
}
