// SPDX-License-Identifier: AGPL-3.0-or-later
// How Home shows decks on this device: the main number (cards or minutes,
// decision 128), the sort (decision 120), stacks or a table, which decks are
// expanded (decision 113) and which collections are folded (decision 175),
// shared by both views. Read once at start;
// each change is kept at once.
import { SvelteSet } from "svelte/reactivity";
import { readSetting, writeSetting } from "../settings/stored";
import { MAIN_NUMBER_KEY, readMain, type MainNumber } from "./card";
import { readSort, writeSort, type SortChoice } from "./sort";

export const SORT_KEY = "kata.home.sort";
export const LAYOUT_KEY = "kata.home.layout";
export const EXPANDED_KEY = "kata.home.expanded";
export const FOLDED_KEY = "kata.home.folded";

export type Layout = "stacks" | "table";

function readIds(text: string | null): Set<string> {
  try {
    const kept: unknown = JSON.parse(text ?? "[]");
    return new Set(Array.isArray(kept) ? kept.filter((id): id is string => typeof id === "string") : []);
  } catch {
    return new Set();
  }
}

export class HomeView {
  #main = $state<MainNumber>("cards");
  #sort = $state<SortChoice>(readSort(null));
  #layout = $state<Layout>("stacks");
  /** The pages decks are being chosen on, by their keys: a bar then stands where a phone's tabs do (decision 194). */
  readonly choosing = new SvelteSet<number>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
  #expanded = $state.raw<ReadonlySet<string>>(new Set());
  /** Kept as those folded, so a collection is open until someone folds it. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
  #folded = $state.raw<ReadonlySet<string>>(new Set());
  /** The deck a move last revealed and the decks above it, shown even past their levels' first few. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
  #revealed = $state.raw<ReadonlySet<string>>(new Set());
  readonly #storage: Storage | undefined;

  constructor(storage?: Storage) {
    this.#storage = storage;
    this.#main = readMain(readSetting(MAIN_NUMBER_KEY, storage));
    this.#sort = readSort(readSetting(SORT_KEY, storage));
    this.#layout = readSetting(LAYOUT_KEY, storage) === "table" ? "table" : "stacks";
    this.#expanded = readIds(readSetting(EXPANDED_KEY, storage));
    this.#folded = readIds(readSetting(FOLDED_KEY, storage));
  }

  get layout(): Layout {
    return this.#layout;
  }

  set layout(value: Layout) {
    this.#layout = value;
    writeSetting(LAYOUT_KEY, value === "stacks" ? null : value, this.#storage);
  }

  isExpanded(id: string): boolean {
    return this.#expanded.has(id);
  }

  /** Expand the deck, or fold it back. */
  toggle(id: string): void {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
    const next = new Set(this.#expanded);
    if (!next.delete(id)) next.add(id);
    this.#keep(next);
  }

  isFolded(collection: string): boolean {
    return this.#folded.has(collection);
  }

  /** Fold the collection's decks away, or show them again. */
  fold(collection: string): void {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
    const next = new Set(this.#folded);
    if (!next.delete(collection)) next.add(collection);
    this.#folded = next;
    writeSetting(FOLDED_KEY, next.size === 0 ? null : JSON.stringify([...next]), this.#storage);
  }

  /** Expand every deck on the way to `deck` (`ids`), and the collection it is in, so it shows (after a move). */
  reveal(ids: readonly string[], deck: string, collection?: string): void {
    if (collection !== undefined && this.isFolded(collection)) this.fold(collection);
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
    this.#keep(new Set([...this.#expanded, ...ids]));
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
    this.#revealed = new Set([...ids, deck]);
  }

  /** The deck a move last revealed and the decks above it. */
  get revealed(): ReadonlySet<string> {
    return this.#revealed;
  }

  /** Forget decks that are gone, so the kept list doesn't grow for ever. */
  forgetAllBut(live: ReadonlySet<string>): void {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- replaced whole, never changed in place
    const next = new Set([...this.#expanded].filter((id) => live.has(id)));
    if (next.size !== this.#expanded.size) this.#keep(next);
  }

  #keep(next: Set<string>): void {
    this.#expanded = next;
    writeSetting(EXPANDED_KEY, next.size === 0 ? null : JSON.stringify([...next]), this.#storage);
  }

  get main(): MainNumber {
    return this.#main;
  }

  set main(value: MainNumber) {
    this.#main = value;
    writeSetting(MAIN_NUMBER_KEY, value, this.#storage);
  }

  get sort(): SortChoice {
    return this.#sort;
  }

  set sort(value: SortChoice) {
    this.#sort = value;
    writeSetting(SORT_KEY, writeSort(value), this.#storage);
  }
}
