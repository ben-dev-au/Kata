// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { BrowsePage, BrowseRow } from "../core/api";
import { PageCache } from "./pages";

const ROWS = 100;

/** A made-up ordered list, paged by the last id given, as the core pages. */
class Source {
  ids: string[];
  calls: (string | null)[] = [];
  /** Hold answers until released, to test answers that arrive late. */
  held: (() => void)[] = [];
  holding = false;

  constructor(count: number) {
    this.ids = Array.from({ length: count }, (_, i) => `r${String(i * 10).padStart(7, "0")}`);
  }

  /** Row numbers asked for with `at`. */
  jumps: number[] = [];

  after = (after: string | null): Promise<BrowsePage> => {
    this.calls.push(after);
    const start = after === null ? 0 : this.ids.findIndex((id) => id > after);
    return this.#answer(start < 0 ? this.ids.length : start, after === null);
  };

  at = (index: number): Promise<BrowsePage> => {
    this.jumps.push(index);
    return this.#answer(index, true);
  };

  async #answer(start: number, counted: boolean): Promise<BrowsePage> {
    // Answer from the rows as they are when asked, however late the answer comes.
    const slice = this.ids.slice(start, start + ROWS + 1);
    const rows: BrowseRow[] = slice.slice(0, ROWS).map((id) => ({ id, deck: "d", kind: "basic", front: id, state: "new", draft: null, due: null, studied: null, added: 0, known: null, suspended: false }));
    const answer = { total: counted ? this.ids.length : null, rows, next: slice.length > ROWS ? (rows.at(-1)?.id ?? null) : null };
    if (this.holding) {
      await new Promise<void>((resolve) => this.held.push(resolve));
    }
    return answer;
  }
}

test("pages_are_fetched_ahead_and_dropped_behind", async () => {
  const source = new Source(3_500);
  let changes = 0;
  const cache = new PageCache(source, () => (changes += 1), { pageRows: ROWS, keep: 10 });
  expect(cache.total).toBeNull();
  await cache.view(0, 20);
  expect(cache.total).toBe(3_500);
  expect(cache.row(0)?.id).toBe("r0000000");
  // The page after the one on screen is fetched ahead.
  expect(cache.row(150)?.id).toBe(source.ids[150]);
  expect(cache.row(250)).toBeUndefined();
  expect(changes).toBeGreaterThan(0);

  // Far down at once: read by row number, not by walking the pages between.
  source.calls = [];
  await cache.view(3_020, 3_040);
  for (let i = 3_020; i <= 3_040; i += 1) {
    expect(cache.row(i)?.id).toBe(source.ids[i]);
  }
  expect(source.jumps).toEqual([3_000]);
  expect(source.calls).toHaveLength(1);

  // Scrolling on reads each page from the one before, and keeps 10 at most.
  source.jumps = [];
  for (let first = 0; first <= 1_500; first += 50) {
    await cache.view(first, first + 20);
  }
  expect(source.jumps).toEqual([]);
  expect(cache.held).toBeLessThanOrEqual(10);
  expect(cache.row(0)).toBeUndefined();
  expect(cache.row(1_500)?.id).toBe(source.ids[1_500]);

  // The last page, short, and nothing past it.
  await cache.view(3_480, 3_499);
  expect(cache.row(3_499)?.id).toBe(source.ids[3_499]);
  expect(cache.row(3_500)).toBeUndefined();

  // Back to the top, read again; each page asked for once at a time.
  source.calls = [];
  await Promise.all([cache.view(0, 20), cache.view(0, 20)]);
  expect(cache.row(0)?.id).toBe("r0000000");
  expect(source.calls.filter((c) => c === null)).toHaveLength(1);
});

test("a_change_refetches_without_losing_the_place", async () => {
  const source = new Source(3_500);
  const cache = new PageCache(source, () => undefined, { pageRows: ROWS, keep: 10 });
  await cache.view(1_000, 1_020);

  // A row added near the top and one removed on screen: the screen stays at
  // row 1,000, which now holds the card one place up.
  source.ids.splice(1, 0, "r0000005");
  const gone = source.ids.splice(1_010, 1)[0];
  await cache.refresh(1_000, 1_020);
  expect(cache.total).toBe(3_500);
  expect(cache.row(1_000)?.id).toBe(source.ids[1_000]);
  const shown = Array.from({ length: 100 }, (_, i) => cache.row(1_000 + i)?.id);
  expect(shown).not.toContain(gone);
  expect(shown.every((id) => id !== undefined)).toBe(true);

  // An answer from before the change never lands after it.
  source.holding = true;
  const late = cache.view(2_000, 2_020);
  await Promise.resolve();
  source.ids = source.ids.slice(0, 500);
  source.holding = false;
  const refreshed = cache.refresh(0, 20);
  for (const release of source.held) {
    release();
  }
  await Promise.all([late, refreshed]);
  expect(cache.total).toBe(500);
  // No row past the 500 left, from any page asked for before the change.
  for (let i = 500; i < 3_500; i += 50) {
    expect(cache.row(i)).toBeUndefined();
  }
});

/** Every row from the top to the end, as the list would draw it, a screen at a time. */
async function walk(cache: PageCache, from: number, to: number): Promise<(string | undefined)[]> {
  const seen: (string | undefined)[] = [];
  const step = from <= to ? 20 : -20;
  for (let i = from; step > 0 ? i < to : i > to; i += step) {
    const first = step > 0 ? i : Math.max(0, i + step);
    await cache.view(first, first + 19);
    for (let k = first; k < first + 20 && k < (cache.total ?? 0); k += 1) {
      seen[k] = cache.row(k)?.id;
    }
  }
  return seen;
}

test("after_a_change_every_row_shows_once", async () => {
  for (const change of ["added", "removed"] as const) {
    const source = new Source(3_500);
    const cache = new PageCache(source, () => undefined, { pageRows: ROWS, keep: 10 });
    // Scrolled down to row 1,000, so where each page starts is known.
    await walk(cache, 0, 1_020);
    if (change === "added") {
      source.ids.splice(150, 0, "r0001505", "r0001506");
    } else {
      source.ids.splice(150, 3);
    }
    await cache.refresh(1_000, 1_020);
    expect(cache.total, change).toBe(source.ids.length);
    // Up from the place, then down past it to the end.
    const up = await walk(cache, 1_000, 0);
    const down = await walk(cache, 1_000, source.ids.length);
    const seen = up.map((id, i) => id ?? down[i]);
    for (let i = 1_000; i < source.ids.length; i += 1) {
      seen[i] = down[i];
    }
    expect(seen, change).toEqual(source.ids);
  }
});

test("a_change_reads_every_page_the_screen_spans", async () => {
  const source = new Source(500);
  const cache = new PageCache(source, () => undefined, { pageRows: ROWS, keep: 10 });
  await cache.view(87, 122);
  await cache.refresh(87, 122);
  // Rows on both sides of the page edge are back without a scroll.
  expect(cache.row(95)?.id).toBe(source.ids[95]);
  expect(cache.row(115)?.id).toBe(source.ids[115]);
});
