// SPDX-License-Identifier: AGPL-3.0-or-later
// The page stack. Each of the four places has its own page at the bottom;
// opening something pushes a page on top, and back pops it. Choosing a
// place starts its stack again.
import { tick } from "svelte";

export const PLACES = ["home", "browse", "stats", "you"] as const;
export type Place = (typeof PLACES)[number];

/** Every page the stack can hold: the four places, and what they open. */
export type PageName = Place | "deck" | "collection";

export type Params = Readonly<Record<string, string>>;

export interface Entry {
  /** Unique for the app's life, so a page reopened is a new page. */
  readonly key: number;
  readonly page: PageName;
  readonly params: Params;
  /** The control that opened the page: focus goes back to it. */
  readonly opener: HTMLElement | null;
}

export type Move = "go" | "push" | "back";

function focused(): HTMLElement | null {
  const active = document.activeElement;
  return active instanceof HTMLElement && active !== document.body ? active : null;
}

export class Router {
  #next = 0;
  #place = $state<Place>("home");
  // Raw: entries are replaced whole, never changed in place.
  #entries = $state.raw<readonly Entry[]>([]);
  #lastMove = $state<Move>("go");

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

  /** Show `place` from its own page. Already there at the bottom: nothing changes. */
  go(place: Place): void {
    if (place === this.#place && this.depth === 0) {
      return;
    }
    this.#place = place;
    this.#entries = [this.#entry(place, {}, null)];
    this.#lastMove = "go";
  }

  /** Open `page` over the current one. */
  push(page: PageName, params: Params = {}, opener: HTMLElement | null = focused()): void {
    this.#entries = [...this.#entries, this.#entry(page, params, opener)];
    this.#lastMove = "push";
  }

  /** Close the top page, if one is open over the place's own; give focus back to its opener. */
  back(): boolean {
    if (this.depth === 0) {
      return false;
    }
    const leaving = this.current;
    this.#entries = this.#entries.slice(0, -1);
    this.#lastMove = "back";
    // After the page below is interactive again.
    void tick().then(() => leaving.opener?.focus());
    return true;
  }

  #entry(page: PageName, params: Params, opener: HTMLElement | null): Entry {
    this.#next += 1;
    return { key: this.#next, page, params, opener };
  }
}
