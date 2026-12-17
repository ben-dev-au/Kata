// SPDX-License-Identifier: AGPL-3.0-or-later
// The library keeps to the user's day: at midnight, and when the window
// comes back after a night away, it reloads with the new day.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { CoreError, type CountedDay, type Day, type DeckList, type DeckSummary, type NextDue, type Scope, type StudyPage, type StudyQuery, type Today } from "../core/api";
import { FakeCore, SCREENSHOT } from "../core/fake";
import { daysSince1970, pinDeviceZone } from "../core/pinned-zone";
import { isZone, localDay } from "../core/zoned";
import { Session } from "../review/session.svelte";
import { Library } from "./library.svelte";

beforeEach(() => {
  pinDeviceZone("Australia/Sydney");
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

/** A moment on Sydney's clock in December, daylight saving time. */
function sydney(local: string): Date {
  return new Date(`${local}+11:00`);
}

/** December 2026's day `d`, as days since 1970. */
function december(d: number): number {
  return daysSince1970(2026, 12, d);
}

/** A core that records the day each load asked for, as its zone and date. */
class DayCore extends FakeCore {
  readonly days: { zone: string; date: number | null }[] = [];

  override decks(day: Day) {
    this.days.push({ zone: day.zone, date: isZone(day.zone) ? localDay(day.zone, day.now) : null });
    return super.decks(day);
  }
}

const inSydney = (d: number) => ({ zone: "Australia/Sydney", date: december(d) });

test("the day moves at midnight", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(sydney("2026-12-06T23:59:00"));
  const core = new DayCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  expect(library.date).toBe(december(6));
  await vi.advanceTimersByTimeAsync(30_000);
  expect(library.changes).toBe(0);
  await vi.advanceTimersByTimeAsync(31_000);
  expect(library.date).toBe(december(7));
  expect(library.changes).toBe(1);
  expect(core.days).toEqual([inSydney(6), inSydney(7)]);
  // And again the night after.
  await vi.advanceTimersByTimeAsync(24 * 3_600_000);
  expect(library.date).toBe(december(8));
  stop();
  await vi.advanceTimersByTimeAsync(24 * 3_600_000);
  expect(library.date).toBe(december(8));
});

test("coming back to the window reads again, and moves the day", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(sydney("2026-12-06T22:00:00"));
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const stop = library.watchDay();
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => {
    expect(library.changes).toBe(1);
  });
  expect(library.date).toBe(december(6));
  // The computer slept through midnight, so no timer ran.
  vi.setSystemTime(sydney("2026-12-07T09:00:00"));
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => {
    expect(library.changes).toBe(2);
  });
  expect(library.date).toBe(december(7));
  stop();
});

test("a reload after a change bumps the count lists watch", async () => {
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const before = library.decks.length;
  await library.core.createDeck("Another", null);
  await library.reload();
  expect(library.decks).toHaveLength(before + 1);
  expect(library.changes).toBe(1);
});

test("a_reload_after_the_clock_jumps_reads_the_new_day", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(sydney("2026-12-06T10:00:00"));
  const core = new DayCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  // Set three days on, with nothing watching: a write's reload still works.
  vi.setSystemTime(sydney("2026-12-09T10:00:00"));
  await library.reload();
  expect(library.date).toBe(december(9));
  expect(core.days.at(-1)).toEqual(inSydney(9));
});

test("the_day_follows_the_clock_set_back_within_a_minute", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(sydney("2026-12-07T10:00:00"));
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const stop = library.watchDay();
  // The window keeps focus while the clock moves back a day.
  vi.setSystemTime(sydney("2026-12-06T10:00:00"));
  await vi.advanceTimersByTimeAsync(60_000);
  expect(library.date).toBe(december(6));
  expect(library.changes).toBe(1);
  // Nothing more while the day stays put.
  await vi.advanceTimersByTimeAsync(10 * 60_000);
  expect(library.changes).toBe(1);
  stop();
});

test("coming_back_into_view_reads_again", async () => {
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const stop = library.watchDay();
  // On a phone the app comes back into view without a window focus.
  document.dispatchEvent(new Event("visibilitychange"));
  await vi.waitFor(() => {
    expect(library.changes).toBe(1);
  });
  stop();
  document.dispatchEvent(new Event("visibilitychange"));
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(library.changes).toBe(1);
});

test("decks_are_grouped_by_collection_in_order", async () => {
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const groups = [...library.collections.map((c) => c.id), null];
  for (const id of groups) {
    expect(library.decksIn(id)).toEqual(library.decks.filter((d) => d.collection === id));
  }
  expect(groups.flatMap((id) => library.decksIn(id))).toHaveLength(library.decks.length);
  expect(library.decksIn("no-such-collection")).toEqual([]);
  // A read groups again.
  const first = library.collections[0]?.id ?? null;
  await library.core.createDeck("Another", first);
  await library.reload();
  expect(library.decksIn(first).map((d) => d.name)).toContain("Another");
});

/** A core whose deck reads can be made to fail. */
class FlakyCore extends DayCore {
  failing = false;

  override decks(day: Day) {
    return this.failing ? Promise.reject(new Error("unreadable")) : super.decks(day);
  }
}

test("a_failed_read_at_midnight_keeps_the_day_so_the_next_minute_tries_again", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(sydney("2026-12-06T23:59:30"));
  const core = new FlakyCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  core.failing = true;
  await vi.advanceTimersByTimeAsync(31_000);
  // The counts shown are still yesterday's, so the day is too.
  expect(library.date).toBe(december(6));
  core.failing = false;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(library.date).toBe(december(7));
  // Both reads told the lists: the failed one too, as lists read the core themselves.
  expect(library.changes).toBe(2);
  stop();
});

/** A core whose deck reads finish when the test says, each named by its day. */
class HeldCore extends FakeCore {
  readonly held: { day: number; finish: () => void; fail: () => void }[] = [];

  override decks(day: Day) {
    const date = localDay(day.zone, day.now);
    return new Promise<DeckList>((resolve, reject) => {
      this.held.push({
        day: date,
        finish: () => {
          void super.decks(day).then((read) => {
            resolve({ ...read, decks: read.decks.map((d) => ({ ...d, name: String(date) })) });
          });
        },
        fail: () => {
          reject(new Error("unreadable"));
        },
      });
    });
  }
}

/** Let every pending promise callback run. */
async function flush() {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

for (const ending of ["finish", "fail"] as const) {
  test(`a_read_overtaken_by_a_newer_one_waits_for_it_when_it_would_${ending}`, async () => {
    const core = new HeldCore(SCREENSHOT);
    const library = new Library(core);
    let settled = false;
    const older = library.settle().then(() => {
      settled = true;
    });
    const newer = library.load();
    const [first, second] = core.held;
    first?.[ending]();
    await flush();
    // Its caller would carry on with the library as it was before the change.
    expect(settled).toBe(false);
    expect(library.changes).toBe(0);
    second?.finish();
    await newer;
    await older;
    expect(library.decks.length).toBeGreaterThan(0);
    expect(library.changes).toBe(1);
  });
}

test("an_older_read_finishing_last_leaves_the_newer_one_shown", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(sydney("2026-12-06T23:59:59"));
  const core = new HeldCore(SCREENSHOT);
  const library = new Library(core);
  const before = library.load();
  vi.setSystemTime(sydney("2026-12-07T00:00:01"));
  const after = library.load();
  const [yesterday, today] = core.held;
  today?.finish();
  await after;
  yesterday?.finish();
  await before;
  const shown = String(december(7));
  expect(library.date).toBe(december(7));
  expect(library.decks.every((d) => d.name === shown)).toBe(true);
});

test("a_failed_read_still_tells_the_lists_and_marks_the_library_unread_until_one_succeeds", async () => {
  const core = new FlakyCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  expect(library.unread).toBe(false);
  core.failing = true;
  await library.settle();
  // The lists read the core themselves, so they read again whatever happened here.
  expect(library.changes).toBe(1);
  expect(library.unread).toBe(true);
  core.failing = false;
  await library.settle();
  expect(library.changes).toBe(2);
  expect(library.unread).toBe(false);
});

test("a_device_that_changes_time_zone_reads_the_new_zones_day_within_a_minute", async () => {
  vi.useFakeTimers();
  // 7 December in both places: 8 pm in Sydney is 4 am in New York.
  vi.setSystemTime(sydney("2026-12-07T20:00:00"));
  const core = new DayCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  // A flight: the date is the same, but the day's edges are New York's.
  pinDeviceZone("America/New_York");
  await vi.advanceTimersByTimeAsync(60_000);
  expect(core.days.at(-1)).toEqual({ zone: "America/New_York", date: december(7) });
  expect(library.day.zone).toBe("America/New_York");
  expect(library.now().zone).toBe("America/New_York");
  // Nothing more while the zone and the day stay put.
  const reads = core.days.length;
  await vi.advanceTimersByTimeAsync(10 * 60_000);
  expect(core.days).toHaveLength(reads);
  stop();
});

test("a_time_zone_the_core_does_not_know_counts_days_in_utc_and_says_so", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-07T23:30:00Z"));
  pinDeviceZone("Mars/Olympus_Mons");
  const core = new DayCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  expect(library.unknownZone).toBe("Mars/Olympus_Mons");
  expect(library.unread).toBe(false);
  expect(library.decks.length).toBeGreaterThan(0);
  expect(library.day.zone).toBe("UTC");
  expect(library.date).toBe(december(7));
  expect(library.now().zone).toBe("UTC");
  // Set to a zone it knows, the device's own days come back, and the notice goes.
  pinDeviceZone("Australia/Sydney");
  await library.reload();
  expect(library.unknownZone).toBeNull();
  expect(library.day.zone).toBe("Australia/Sydney");
  expect(library.date).toBe(december(8));
});

/** `day` moved `by` ms earlier: the same date, its edges sooner. */
const sooner = (day: CountedDay, by: number): CountedDay => ({ localDay: day.localDay, startMs: day.startMs - by, endMs: day.endMs - by });

/**
 * A core whose copy of the time zone rules puts midnight `skewMs` before
 * the browser's, as a newer or older database can: the core counts its own
 * day, and the browser's never enters into it.
 */
class SkewedCore extends FakeCore {
  readonly asked: Day[] = [];

  constructor(readonly skewMs: number) {
    super(SCREENSHOT);
  }

  override async decks(day: Day): Promise<DeckList> {
    this.asked.push(day);
    const read = await super.decks({ ...day, now: day.now + this.skewMs });
    return { ...read, day: sooner(read.day, this.skewMs) };
  }

  override async today(day: Day): Promise<Today> {
    const read = await super.today({ ...day, now: day.now + this.skewMs });
    return { ...read, day: sooner(read.day, this.skewMs) };
  }
}

// Each starts half a minute past the minute, so the minute's check never
// lands on the core's midnight: only waiting for the day's end turns it.
test("the_day_turns_when_the_cores_day_ends_before_the_browsers_midnight", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(sydney("2026-12-06T23:00:30"));
  const core = new SkewedCore(30 * 60_000);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  expect(library.date).toBe(december(6));
  // A moment before the core's 7 December begins, at 23:30 on the browser's clock.
  await vi.advanceTimersByTimeAsync(29 * 60_000 + 29_999);
  expect([library.date, core.asked.length]).toEqual([december(6), 1]);
  await vi.advanceTimersByTimeAsync(2);
  expect(library.date).toBe(december(7));
  expect(core.asked).toHaveLength(2);
  expect(library.dayRead?.startMs).toBe(sydney("2026-12-06T23:30:00").getTime());
  stop();
});

test("the_day_holds_until_the_cores_day_ends_past_the_browsers_midnight", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(sydney("2026-12-06T23:50:30"));
  const core = new SkewedCore(-30 * 60_000);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  // The browser's clock reads 7 December, but the core's day is still the 6th.
  await vi.advanceTimersByTimeAsync(15 * 60_000);
  expect(library.date).toBe(december(6));
  expect(library.dayRead).toMatchObject({ localDay: december(6), endMs: sydney("2026-12-07T00:30:00").getTime() });
  // A moment before its 7 December begins, at 00:30 on the browser's clock.
  await vi.advanceTimersByTimeAsync(24 * 60_000 + 29_999);
  expect(library.date).toBe(december(6));
  await vi.advanceTimersByTimeAsync(2);
  expect(library.date).toBe(december(7));
  stop();
});

/** A core whose time zone database lacks `zone`, though the browser's has it. */
class OlderCore extends FakeCore {
  readonly asked: string[] = [];

  constructor(readonly lacks: string) {
    super(SCREENSHOT);
  }

  #check(day: Day): void {
    this.asked.push(day.zone);
    if (day.zone === this.lacks) throw new CoreError({ kind: "unknownZone", zone: day.zone });
  }

  override decks(day: Day): Promise<DeckList> {
    this.#check(day);
    return super.decks(day);
  }

  override today(day: Day): Promise<Today> {
    this.#check(day);
    return super.today(day);
  }

  override study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    this.#check(query.day);
    return super.study(query, after, limit);
  }
}

test("a_zone_the_browser_knows_but_the_core_does_not_counts_days_in_utc", async () => {
  // Newer than some databases: a browser may know it before the core does.
  const zone = "America/Ciudad_Juarez";
  expect(isZone(zone)).toBe(true);
  pinDeviceZone(zone);
  const core = new OlderCore(zone);
  const library = new Library(core);
  await library.load();
  expect(library.unknownZone).toBe(zone);
  expect(library.now().zone).toBe("UTC");
  // Every page asks for the UTC day, so none is refused.
  await core.today(library.now());
  await core.study({ scope: { kind: "all" }, mode: "flip", day: library.now(), cards: null }, null, 5);
  expect(core.asked.slice(1)).toEqual(["UTC", "UTC", "UTC"]);
});

/** A core whose time zone database has `zone`, newer than the browser's: it counts the zone as `like`. */
class NewerCore extends FakeCore {
  readonly asked: string[] = [];

  constructor(
    readonly zone: string,
    readonly like: string,
  ) {
    super(SCREENSHOT);
  }

  #known(day: Day): Day {
    this.asked.push(day.zone);
    return day.zone === this.zone ? { ...day, zone: this.like } : day;
  }

  override decks(day: Day): Promise<DeckList> {
    return super.decks(this.#known(day));
  }

  override hiddenDecks(day: Day): Promise<DeckSummary[]> {
    return super.hiddenDecks(this.#known(day));
  }

  override today(day: Day): Promise<Today> {
    return super.today(this.#known(day));
  }
}

test("a_zone_the_core_knows_but_the_browser_does_not_is_still_sent_and_the_cores_day_used", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(sydney("2026-12-07T09:00:00"));
  const zone = "Antarctica/Newer_Station";
  expect(isZone(zone)).toBe(false);
  pinDeviceZone(zone);
  const core = new NewerCore(zone, "Australia/Sydney");
  const library = new Library(core);
  await library.load();
  expect(library.unknownZone).toBeNull();
  expect([library.day.zone, library.now().zone]).toEqual([zone, zone]);
  expect(library.dayRead).toEqual((await core.decks({ zone, now: Date.now() })).day);
  expect(library.date).toBe(december(7));
  // The load's two reads (shown and hidden decks) and the check's own.
  expect(core.asked).toEqual([zone, zone, zone]);
});

/** A core that refuses `zone` only when asked for the next review, as one updated meanwhile might. */
class NextDueRefusingCore extends FakeCore {
  readonly asked: string[] = [];

  constructor(readonly refuses: string) {
    super({ specs: [{ name: "Words", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }] });
  }

  override nextDue(scope: Scope, day: Day): Promise<NextDue | null> {
    this.asked.push(day.zone);
    if (day.zone === this.refuses) return Promise.reject(new CoreError({ kind: "unknownZone", zone: day.zone }));
    return super.nextDue(scope, day);
  }
}

test("a_next_review_read_the_core_refuses_falls_back_to_utc_and_says_so", async () => {
  pinDeviceZone("Australia/Sydney");
  const core = new NextDueRefusingCore("Australia/Sydney");
  const library = new Library(core);
  await library.load();
  const [first] = (await core.study({ scope: { kind: "all" }, mode: "flip", day: library.now(), cards: null }, null, 1)).prompts;
  if (!first) throw new Error("nothing to ask");
  core.answerElsewhere(first.view.prompt, "easy", 5_000, Date.now());
  expect(library.day.zone).toBe("Australia/Sydney");
  const next = await library.nextDue({ kind: "all" });
  if (next === null) throw new Error("nothing next");
  expect(next.localDay).toBe(Math.floor(next.at / 86_400_000));
  expect(core.asked).toEqual(["Australia/Sydney", "UTC"]);
  expect(library.unknownZone).toBe("Australia/Sydney");
  expect(library.now().zone).toBe("UTC");
  // The library is read again on the UTC day, so Home's date and counts agree with the stamp.
  expect(library.day.zone).toBe("UTC");
  expect(library.date).toBe(Math.floor(library.day.now / 86_400_000));
});

/** A core that refuses one zone for the next review, and holds the UTC retry until let go. */
class HeldRetryCore extends FakeCore {
  hold: Promise<void> = Promise.resolve();

  constructor(readonly refuses: string) {
    super(SCREENSHOT);
  }

  override nextDue(scope: Scope, day: Day): Promise<NextDue | null> {
    if (day.zone === this.refuses) return Promise.reject(new CoreError({ kind: "unknownZone", zone: day.zone }));
    if (day.zone === "UTC") return this.hold.then(() => super.nextDue(scope, day));
    return super.nextDue(scope, day);
  }
}

test("a_next_review_retry_that_a_newer_read_overtook_leaves_the_notice_alone", async () => {
  const core = new HeldRetryCore("Mars/Olympus_Mons");
  const library = new Library(core);
  await library.load();
  let letGo!: () => void;
  core.hold = new Promise((resolve) => (letGo = resolve));
  pinDeviceZone("Mars/Olympus_Mons");
  const pending = library.nextDue({ kind: "all" });
  // Let the refusal land, so the UTC retry is the one held.
  await Promise.resolve();
  await Promise.resolve();
  pinDeviceZone("Australia/Sydney");
  await library.load();
  expect(library.unknownZone).toBeNull();
  letGo();
  await pending;
  expect(library.unknownZone).toBeNull();
});

test("a_session_begun_in_a_zone_the_core_refuses_falls_back_to_utc_through_the_library_and_begins", async () => {
  const core = new FakeCore({ specs: [{ name: "Capitals", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
  const library = new Library(core);
  await library.load();
  // The device moves before the library's next read has noticed.
  pinDeviceZone("Mars/Olympus_Mons");
  const session = new Session(core, (ask) => library.askToday(ask));
  // Asked straight, the core refuses the zone.
  const refused = await session.start({ scope: { kind: "all" }, mode: "flip", day: library.now(), cards: null }).then(
    () => null,
    (error: unknown) => error,
  );
  expect(refused instanceof CoreError ? refused.detail.kind : refused).toBe("unknownZone");
  await library.askToday((day) => session.start({ scope: { kind: "all" }, mode: "flip", day, cards: null }));
  expect(session.current).not.toBeNull();
  expect(library.unknownZone).toBe("Mars/Olympus_Mons");
  expect(library.now().zone).toBe("UTC");
});

test("asking_today_retries_once_and_only_for_a_refused_zone", async () => {
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const asked: string[] = [];
  const refusing = (day: Day) => {
    asked.push(day.zone);
    return Promise.reject(new CoreError({ kind: "unknownZone", zone: day.zone }));
  };
  pinDeviceZone("Mars/Olympus_Mons");
  await expect(library.askToday(refusing)).rejects.toBeInstanceOf(CoreError);
  expect(asked).toEqual(["Mars/Olympus_Mons", "UTC"]);
  asked.length = 0;
  const failing = (day: Day) => {
    asked.push(day.zone);
    return Promise.reject(new Error("unreadable"));
  };
  await expect(library.askToday(failing)).rejects.toThrow("unreadable");
  expect(asked).toEqual(["UTC"]);
});

test("a_change_another_app_made_reads_the_library_again", async () => {
  const core = new FakeCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  const before = library.decks.length;
  await core.createDeck("Made elsewhere", null);
  expect(library.decks).toHaveLength(before);
  core.changedElsewhere();
  await vi.waitFor(() => expect(library.decks).toHaveLength(before + 1));
  expect(library.changes).toBe(1);
  stop();
  core.changedElsewhere();
  await Promise.resolve();
  expect(library.changes).toBe(1);
});
