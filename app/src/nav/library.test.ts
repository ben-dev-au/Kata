// SPDX-License-Identifier: AGPL-3.0-or-later
// The library keeps to the user's day: at midnight, and when the window
// comes back after a night away, it reloads with the new day.
import { afterEach, expect, test, vi } from "vitest";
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
  expect(library.day).toEqual(new Date(2026, 11, 7));
  await vi.waitFor(() => {
    expect(library.changes).toBe(2);
  });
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
