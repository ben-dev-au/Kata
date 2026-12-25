// SPDX-License-Identifier: AGPL-3.0-or-later
// The page stack. Each of the four places has its own page at the bottom;
// opening something pushes a page on top, and back pops it. Choosing a
// place starts its stack again.
import { tick } from "svelte";
import type { SettingsPageName } from "./settings-pages";

export const PLACES = ["home", "browse", "stats", "settings"] as const;
export type Place = (typeof PLACES)[number];

/** Every page the stack can hold: the four places, and what they open. */
export type PageName = Place | SettingsPageName | "deck" | "collection" | "deck-settings" | "card" | "editor";

export type Params = Readonly<Record<string, string>>;

export interface Entry {
  /** Unique for the app's life, so a page reopened is a new page. */
  readonly key: number;
  readonly page: PageName;
  readonly params: Params;
  /** The control that opened the page: focus goes back to it. */
  readonly opener: HTMLElement | null;
  /** Where the opener was drawn, to find it again if its page is drawn afresh. */
  readonly openerAt: readonly number[] | null;
  /** The page it was opened over, which back returns to; null for a place's own. */
  readonly over: Entry | null;
}

export type Move = "go" | "push" | "back";

function focused(): HTMLElement | null {
  const active = document.activeElement;
  return active instanceof HTMLElement && active !== document.body ? active : null;
}

/** `el`'s place in the document: its index among its parent's elements, from the body down. */
export function placeOf(el: HTMLElement | null): number[] | null {
  const at: number[] = [];
  for (let node: Element | null = el; node !== null && node !== document.body; node = node.parentElement) {
    const parent: Element | null = node.parentElement;
    if (parent === null) return null;
    at.unshift(Array.prototype.indexOf.call(parent.children, node));
  }
  return el === null ? null : at;
}

/**
 * What a control is known by when drawn again: its id and data names. Counts
 * it shows (a deck's due cards) are left out, as they may have changed.
 */
export function namesOf(control: Element): Attr[] {
  return [...control.attributes].filter(({ name, value }) => (name === "id" || name.startsWith("data-")) && !/^\d+$/.test(value));
}

/**
 * Whether `drawn` is `control` drawn again: same kind, same names. A control
 * with no name to know it by is never taken for another.
 */
function sameControl(drawn: Element, control: HTMLElement): boolean {
  const naming = namesOf(control);
  return drawn.tagName === control.tagName && naming.length > 0 && naming.every(({ name, value }) => drawn.getAttribute(name) === value);
}

/**
 * The control that opened `entry`. A place left and come back to draws its
 * pages afresh, so its opener is then the same control drawn in its place.
 */
function openerOf(entry: Entry): HTMLElement | null {
  return drawnAgain(entry.opener, entry.openerAt);
}

/** `opener`, or the same control drawn again at `openerAt` once it has gone; `null` when neither is there. */
export function drawnAgain(opener: HTMLElement | null, openerAt: readonly number[] | null): HTMLElement | null {
  if (opener === null || opener.isConnected || openerAt === null) {
    return opener;
  }
  let found: Element | undefined = document.body;
  for (const i of openerAt) {
    found = found?.children[i];
  }
  return found instanceof HTMLElement && sameControl(found, opener) ? found : null;
}

/**
 * Asked before a page is left: `false` refuses, and `retry` makes the same
 * move once the holder lets go (an editor with work not yet saved).
 */
export type Hold = (retry: () => void) => boolean;

export class Router {
  #next = 0;
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- asked, never drawn: nothing on screen reads it.
  #holds = new Set<Hold>();
  #place = $state<Place>("home");
  // Raw: entries are replaced whole, never changed in place.
  #entries = $state.raw<readonly Entry[]>([]);
  #leaving = $state.raw<readonly Entry[]>([]);
  #lastMove = $state<Move>("go");
  // The place and pages last left for another place, so Settings can go back to them.
  #previous = $state.raw<{ readonly place: Place; readonly entries: readonly Entry[] } | null>(null);

  constructor() {
    this.#entries = [this.#entry("home", {}, null)];
  }

  get place(): Place {
    return this.#place;
  }

  /** Bottom first; the last is on screen. */
  get entries(): readonly Entry[] {
    return this.#entries;
  }

  /** Pages closed by back that may still be on screen, sliding away. */
  get leaving(): readonly Entry[] {
    return this.#leaving;
  }

  /** Every page to draw: the stack, then those leaving over it. */
  get rendered(): readonly Entry[] {
    return this.#leaving.length === 0 ? this.#entries : [...this.#entries, ...this.#leaving];
  }

  get current(): Entry {
    // The place's own page is never popped, so there is always one.
    return this.#entries[this.#entries.length - 1] as Entry;
  }

  /** How many pages sit above the place's own. */
  get depth(): number {
    return this.#entries.length - 1;
  }

  get lastMove(): Move {
    return this.#lastMove;
  }

  /** The page last on screen in the place left for this one, or null: Settings offers to go back to it. */
  get previous(): Entry | null {
    return this.#previous?.entries.at(-1) ?? null;
  }

  /** Show the place last left for this one again, with the pages it had open. */
  returnToPrevious(): boolean {
    const previous = this.#previous;
    if (previous === null || this.#held(() => void this.returnToPrevious())) {
      return false;
    }
    this.#place = previous.place;
    this.#entries = previous.entries;
    this.#leaving = [];
    this.#lastMove = "go";
    this.#previous = null;
    // What had focus went with the page left: the title takes it, as for back.
    void tick().then(() => {
      if (focused() === null) document.querySelector<HTMLElement>("[data-top] h1")?.focus({ preventScroll: true });
    });
    return true;
  }

  /** Remember what is on screen before moving to another place. */
  #leave(place: Place): void {
    if (place !== this.#place) {
      this.#previous = { place: this.#place, entries: this.#entries };
    }
  }

  /** Ask `hold` before leaving a page; call what it returns to stop asking. */
  hold(hold: Hold): () => void {
    this.#holds.add(hold);
    return () => this.#holds.delete(hold);
  }

  /** Whether a hold refuses this move. */
  #held(retry: () => void): boolean {
    return [...this.#holds].some((hold) => !hold(retry));
  }

  /** Show `place` from its own page. Already there at the bottom: nothing changes. */
  go(place: Place): void {
    if (place === this.#place && this.depth === 0) {
      return;
    }
    if (this.#held(() => this.go(place))) {
      return;
    }
    this.#leave(place);
    this.#place = place;
    this.#entries = [this.#entry(place, {}, null)];
    this.#leaving = [];
    this.#lastMove = "go";
  }

  /** Show `place` with `page` open over it, as one move: a hold refuses both, and its retry does both. */
  open(place: Place, page: PageName, params: Params = {}, opener: HTMLElement | null = focused()): void {
    if (this.#held(() => this.open(place, page, params, opener))) {
      return;
    }
    // Already at the place's root, as `go` keeps it: its page isn't drawn again.
    const root = place === this.#place && this.depth === 0 ? this.#entries[0] : undefined;
    this.#leave(place);
    this.#place = place;
    const under = root ?? this.#entry(place, {}, null);
    this.#entries = [under, this.#entry(page, params, opener, under)];
    this.#leaving = [];
    this.#lastMove = "push";
  }

  /** Open `page` over the current one. */
  push(page: PageName, params: Params = {}, opener: HTMLElement | null = focused()): void {
    this.#entries = [...this.#entries, this.#entry(page, params, opener, this.current)];
    this.#lastMove = "push";
  }

  /** Close the top page, if one is open over the place's own; give focus back to its opener. */
  back(): boolean {
    if (this.depth === 0 || this.#held(() => void this.back())) {
      return false;
    }
    const leaving = this.current;
    this.#entries = this.#entries.slice(0, -1);
    this.#leaving = [...this.#leaving, leaving];
    this.#lastMove = "back";
    // After the page below is interactive again; its scroll is already where it was.
    // An opener no longer on the page gives way to the page's title, as opening one does.
    void tick().then(() => {
      const to = openerOf(leaving) ?? document.querySelector<HTMLElement>("[data-top] h1");
      to?.focus({ preventScroll: true });
    });
    return true;
  }

  /** A leaving page is out of sight: stop drawing it. */
  forget(key: number): void {
    this.#leaving = this.#leaving.filter((e) => e.key !== key);
  }

  #entry(page: PageName, params: Params, opener: HTMLElement | null, over: Entry | null = null): Entry {
    this.#next += 1;
    return { key: this.#next, page, params, opener, openerAt: placeOf(opener), over };
  }
}
