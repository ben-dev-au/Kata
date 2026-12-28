// SPDX-License-Identifier: AGPL-3.0-or-later
// Choosing decks on a page that lists them (decision 194). A chosen deck takes what is inside
// it, so nothing inside one is chosen again by itself. What is chosen is
// told from the decks there are now: one deleted elsewhere drops out.
import type { DeckSummary, Tick } from "../core/api";
import type { TreeNode } from "./tree";

export interface Mark {
  readonly tick: Tick;
  /** The chosen deck this one is inside, and goes with. */
  readonly goesWith: string | null;
}

const OFF: Mark = { tick: "off", goesWith: null };

const setOf = (ids: readonly string[]): ReadonlySet<string> => new Set(ids);

export class Choosing {
  #on = $state(false);
  #ids = $state.raw(setOf([]));
  /** What the last move, archive or delete did, until something is chosen again. */
  #said = $state("");
  /** Why the last one asked for couldn't be, until something is chosen again. */
  #problem = $state("");
  readonly #tops: () => readonly TreeNode[];
  readonly #read = $derived.by(() => this.#marked());

  constructor(tops: () => readonly TreeNode[]) {
    this.#tops = tops;
  }

  get on(): boolean {
    return this.#on;
  }

  get said(): string {
    return this.#said;
  }

  get problem(): string {
    return this.#problem;
  }

  /** The decks chosen, none inside another. */
  get chosen(): readonly DeckSummary[] {
    return this.#read.chosen;
  }

  mark(id: string): Mark {
    return this.#read.marks.get(id) ?? OFF;
  }

  /** How many of `nodes` are chosen: all, some of them or of what is inside them, or none. */
  among(nodes: readonly TreeNode[]): Tick {
    const ticks = nodes.map((node) => this.mark(node.deck.id).tick);
    if (ticks.length > 0 && ticks.every((tick) => tick === "on")) return "on";
    return ticks.some((tick) => tick !== "off") ? "some" : "off";
  }

  start(): void {
    this.#clear("");
    this.#on = true;
  }

  stop(): void {
    this.#clear("");
    this.#on = false;
  }

  /** `ids` chosen, or not; those inside them follow. */
  choose(ids: readonly string[], on: boolean): void {
    const asked = setOf(ids);
    this.#said = "";
    this.#problem = "";
    // From those counted, not all once chosen: a deck unticked doesn't bring back one that has moved into it since.
    this.#ids = setOf([...this.chosen.map((deck) => deck.id).filter((id) => !asked.has(id)), ...(on ? ids : [])]);
    this.#ids = setOf(this.chosen.map((deck) => deck.id));
  }

  /** Done with those chosen, which `said` tells; more can be. */
  finish(said: string): void {
    this.#clear(said);
  }

  /** What was asked for couldn't be, as `problem` tells; those chosen still are. */
  refuse(problem: string): void {
    this.#said = "";
    this.#problem = problem;
  }

  #clear(said: string): void {
    this.#problem = "";
    this.#ids = setOf([]);
    this.#said = said;
  }

  #marked(): { marks: ReadonlyMap<string, Mark>; chosen: readonly DeckSummary[] } {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- made and let go in one pass
    const marks = new Map<string, Mark>();
    const chosen: DeckSummary[] = [];
    const walk = ({ deck, children }: TreeNode, goesWith: string | null): Tick => {
      const own = goesWith === null && this.#ids.has(deck.id);
      if (own) chosen.push(deck);
      const inside = children.map((child) => walk(child, goesWith ?? (own ? deck.name : null)));
      const tick = own || goesWith !== null ? "on" : inside.some((t) => t !== "off") ? "some" : "off";
      marks.set(deck.id, { tick, goesWith });
      return tick;
    };
    if (this.#ids.size > 0) for (const top of this.#tops()) walk(top, null);
    return { marks, chosen };
  }
}
