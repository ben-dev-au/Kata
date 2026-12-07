// SPDX-License-Identifier: AGPL-3.0-or-later
// The library keeps to the user's day: at midnight, and when the window
// comes back after a night away, it reloads with the new day.
import { afterEach, expect, test, vi } from "vitest";
import type { DeckSummary } from "../core/api";
import { FakeCore, SCREENSHOT } from "../core/fake";
import { Library } from "./library.svelte";

afterEach(() => {
  vi.useRealTimers();
});

/** A core that records the day each load asked for. */
class DayCore extends FakeCore {
  readonly days: number[] = [];

  override decks(dayStart: number) {
    this.days.push(dayStart);
    return super.decks(dayStart);
  }
}

test("the day moves at midnight", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 11, 6, 23, 59, 0));
  const core = new DayCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  expect(library.day).toEqual(new Date(2026, 11, 6));
  await vi.advanceTimersByTimeAsync(30_000);
  expect(library.changes).toBe(0);
  await vi.advanceTimersByTimeAsync(31_000);
  expect(library.day).toEqual(new Date(2026, 11, 7));
  expect(library.changes).toBe(1);
  expect(core.days).toEqual([new Date(2026, 11, 6).getTime(), new Date(2026, 11, 7).getTime()]);
  // And again the night after.
  await vi.advanceTimersByTimeAsync(24 * 3_600_000);
  expect(library.day).toEqual(new Date(2026, 11, 8));
  stop();
  await vi.advanceTimersByTimeAsync(24 * 3_600_000);
  expect(library.day).toEqual(new Date(2026, 11, 8));
});

test("coming back to the window reads again, and moves the day", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 6, 22, 0, 0));
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const stop = library.watchDay();
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => {
    expect(library.changes).toBe(1);
  });
  expect(library.day).toEqual(new Date(2026, 11, 6));
  // The computer slept through midnight, so no timer ran.
  vi.setSystemTime(new Date(2026, 11, 7, 9, 0, 0));
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => {
    expect(library.changes).toBe(2);
  });
  expect(library.day).toEqual(new Date(2026, 11, 7));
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
  vi.setSystemTime(new Date(2026, 11, 6, 10, 0, 0));
  const core = new DayCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  // Set three days on, with nothing watching: a write's reload still works.
  vi.setSystemTime(new Date(2026, 11, 9, 10, 0, 0));
  await library.reload();
  expect(library.day).toEqual(new Date(2026, 11, 9));
  expect(core.days.at(-1)).toBe(new Date(2026, 11, 9).getTime());
});

test("the_day_follows_the_clock_set_back_within_a_minute", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 11, 7, 10, 0, 0));
  const library = new Library(new FakeCore(SCREENSHOT));
  await library.load();
  const stop = library.watchDay();
  // The window keeps focus while the clock (or the time zone) moves back a day.
  vi.setSystemTime(new Date(2026, 11, 6, 10, 0, 0));
  await vi.advanceTimersByTimeAsync(60_000);
  expect(library.day).toEqual(new Date(2026, 11, 6));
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

  override decks(dayStart: number) {
    return this.failing ? Promise.reject(new Error("unreadable")) : super.decks(dayStart);
  }
}

test("a_failed_read_at_midnight_keeps_the_day_so_the_next_minute_tries_again", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 11, 6, 23, 59, 30));
  const core = new FlakyCore(SCREENSHOT);
  const library = new Library(core);
  await library.load();
  const stop = library.watchDay();
  core.failing = true;
  await vi.advanceTimersByTimeAsync(31_000);
  // The counts shown are still yesterday's, so the day is too.
  expect(library.day).toEqual(new Date(2026, 11, 6));
  core.failing = false;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(library.day).toEqual(new Date(2026, 11, 7));
  // Both reads told the lists: the failed one too, as lists read the core themselves.
  expect(library.changes).toBe(2);
  stop();
});

/** A core whose deck reads finish when the test says, each named by its day. */
class HeldCore extends FakeCore {
  readonly held: { day: number; finish: () => void; fail: () => void }[] = [];

  override decks(dayStart: number) {
    return new Promise<DeckSummary[]>((resolve, reject) => {
      this.held.push({
        day: dayStart,
        finish: () => {
          void super.decks(dayStart).then((decks) => {
            resolve(decks.map((d) => ({ ...d, name: String(dayStart) })));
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
  vi.setSystemTime(new Date(2026, 11, 6, 23, 59, 59));
  const core = new HeldCore(SCREENSHOT);
  const library = new Library(core);
  const before = library.load();
  vi.setSystemTime(new Date(2026, 11, 7, 0, 0, 1));
  const after = library.load();
  const [yesterday, today] = core.held;
  today?.finish();
  await after;
  yesterday?.finish();
  await before;
  const shown = String(new Date(2026, 11, 7).getTime());
  expect(library.day).toEqual(new Date(2026, 11, 7));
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
