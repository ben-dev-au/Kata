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

  fetch = async (after: string | null): Promise<BrowsePage> => {
    this.calls.push(after);
    // Answer from the rows as they are when asked, however late the answer comes.
    const answer = this.#page(after);
    if (this.holding) {
      await new Promise<void>((resolve) => this.held.push(resolve));
    }
    return answer;
  };

  #page(after: string | null): BrowsePage {
    const start = after === null ? 0 : this.ids.findIndex((id) => id > after);
    const slice = start < 0 ? [] : this.ids.slice(start, start + ROWS + 1);
    const rows: BrowseRow[] = slice.slice(0, ROWS).map((id) => ({ id, deck: "d", kind: "basic", front: id, state: "new" }));
    return { total: after === null ? this.ids.length : null, rows, next: slice.length > ROWS ? (rows.at(-1)?.id ?? null) : null };
  }
}

test("pages_are_fetched_ahead_and_dropped_behind", async () => {
  const source = new Source(3_500);
  let changes = 0;
  const cache = new PageCache(source.fetch, () => (changes += 1), { pageRows: ROWS, keep: 10 });
  expect(cache.total).toBeNull();
  await cache.view(0, 20);
  expect(cache.total).toBe(3_500);
  expect(cache.row(0)?.id).toBe("r0000000");
  // The page after the one on screen is fetched ahead.
  expect(cache.row(150)?.id).toBe(source.ids[150]);
  expect(cache.row(250)).toBeUndefined();
  expect(changes).toBeGreaterThan(0);

  // Far down: every row on screen is there, and at most 10 pages are held.
  await cache.view(3_020, 3_040);
  for (let i = 3_020; i <= 3_040; i += 1) {
    expect(cache.row(i)?.id).toBe(source.ids[i]);
  }
  expect(cache.held).toBeLessThanOrEqual(10);
  expect(cache.row(0)).toBeUndefined();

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
  const cache = new PageCache(source.fetch, () => undefined, { pageRows: ROWS, keep: 10 });
  await cache.view(1_000, 1_020);
  const before = cache.row(1_000)?.id;

  // A row added near the top and one removed on screen.
  source.ids.splice(1, 0, "r0000005");
  const gone = source.ids.splice(1_010, 1)[0];
  await cache.refresh(1_000);
  expect(cache.total).toBe(3_500);
  expect(cache.row(1_000)?.id).toBe(before);
  const shown = Array.from({ length: 100 }, (_, i) => cache.row(1_000 + i)?.id);
  expect(shown).not.toContain(gone);
  expect(shown.every((id) => id !== undefined)).toBe(true);

  // An answer from before the change never lands after it.
  source.holding = true;
  const late = cache.view(2_000, 2_020);
  await Promise.resolve();
  source.ids = source.ids.slice(0, 500);
  source.holding = false;
  const refreshed = cache.refresh(0);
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
