// SPDX-License-Identifier: AGPL-3.0-or-later
// The rows of a long list, held a page at a time. Scrolling on reads each
// page from where the one before ended (its `next`), which is cheap; a page
// with no known start (a jump, or any page after the library changed) is
// read by its row number. Only the pages near the screen are kept.
import type { BrowsePage, BrowseQuery, BrowseRow, CoreApi } from "../core/api";

/** Where a list's pages come from. */
export interface PageSource {
  /** The page after `after` (a page's `next`), or the first. */
  after(after: string | null): Promise<BrowsePage>;
  /** The page starting at row `index`, with the count. */
  at(index: number): Promise<BrowsePage>;
}

export interface CacheOptions {
  /** Rows a page holds; the fetch must give pages of this size. */
  pageRows?: number;
  /** The most pages held. */
  keep?: number;
}

export const PAGE_ROWS = 100;

/** The pages of the cards `query` matches. */
export function listOf(core: CoreApi, query: BrowseQuery): PageSource {
  return {
    after: (after) => core.browse(query, after, PAGE_ROWS),
    at: (index) => core.browseAt(query, index, PAGE_ROWS),
  };
}

export class PageCache {
  readonly #source: PageSource;
  readonly #changed: () => void;
  readonly #rows: number;
  readonly #keep: number;
  readonly #pages = new Map<number, readonly BrowseRow[]>();
  readonly #pending = new Map<number, Promise<void>>();
  /** Where each page starts: `null` for the first, `undefined` until known. */
  #starts: (string | null | undefined)[] = [null];
  /** The page with no page after it, once known. */
  #last: number | undefined;
  #total: number | null = null;
  /** The page the screen is on: pages are dropped farthest from it first. */
  #focus = 0;
  /** Bumped on each change; an answer for an older one is dropped. */
  #generation = 0;

  constructor(source: PageSource, changed: () => void, options: CacheOptions = {}) {
    this.#source = source;
    this.#changed = changed;
    this.#rows = options.pageRows ?? PAGE_ROWS;
    this.#keep = options.keep ?? 10;
  }

  /** How many rows match, once the first page has come. */
  get total(): number | null {
    return this.#total;
  }

  /** How many pages are held. */
  get held(): number {
    return this.#pages.size;
  }

  row(index: number): BrowseRow | undefined {
    return this.#pages.get(Math.floor(index / this.#rows))?.[index % this.#rows];
  }

  /** Rows `first` to `last` are on screen: fetch their pages and the one after. */
  async view(first: number, last: number): Promise<void> {
    const from = Math.floor(Math.max(0, first) / this.#rows);
    const to = Math.floor(Math.max(0, last) / this.#rows) + 1;
    this.#focus = from;
    const wanted: Promise<void>[] = [];
    for (let k = from; k <= to; k += 1) {
      wanted.push(this.#load(k));
    }
    await Promise.all(wanted);
  }

  /** The library changed: read the count again, and the rows from the page holding `first`. */
  async refresh(first: number): Promise<void> {
    this.#generation += 1;
    this.#pages.clear();
    this.#pending.clear();
    const page = Math.floor(Math.max(0, first) / this.#rows);
    // Rows may have come or gone anywhere, so where any page but the first
    // starts is no longer known: each is read again by its row number.
    this.#starts = [null];
    this.#last = undefined;
    this.#focus = page;
    await this.#load(page);
    this.#changed();
  }

  #load(page: number): Promise<void> {
    if (this.#pages.has(page) || (this.#last !== undefined && page > this.#last)) {
      return Promise.resolve();
    }
    const pending = this.#pending.get(page);
    if (pending) {
      return pending;
    }
    const generation = this.#generation;
    const loading = this.#fetchPage(page, generation).finally(() => {
      if (this.#generation === generation) {
        this.#pending.delete(page);
      }
    });
    this.#pending.set(page, loading);
    return loading;
  }

  async #fetchPage(page: number, generation: number): Promise<void> {
    if (this.#starts[page] === undefined && (this.#pages.has(page - 1) || this.#pending.has(page - 1))) {
      // The page before is here or coming, and tells where this one starts.
      await this.#load(page - 1);
      if (this.#generation !== generation || (this.#last !== undefined && page > this.#last)) {
        return;
      }
    }
    const start = this.#starts[page];
    const answer = await (start === undefined ? this.#source.at(page * this.#rows) : this.#source.after(start));
    if (this.#generation !== generation) {
      return;
    }
    if (answer.total !== null) {
      this.#total = answer.total;
    }
    this.#pages.set(page, answer.rows);
    if (answer.next === null) {
      this.#last = page;
    } else {
      this.#starts[page + 1] = answer.next;
    }
    this.#trim();
    this.#changed();
  }

  /** Keep the pages nearest the screen. */
  #trim(): void {
    if (this.#pages.size <= this.#keep) {
      return;
    }
    const far = [...this.#pages.keys()].sort((a, b) => Math.abs(b - this.#focus) - Math.abs(a - this.#focus));
    for (const page of far.slice(0, this.#pages.size - this.#keep)) {
      this.#pages.delete(page);
    }
  }
}
