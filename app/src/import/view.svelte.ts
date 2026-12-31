// SPDX-License-Identifier: AGPL-3.0-or-later
// What the import page shows of its plan: which tab, the decks opened, the
// type and card looked at. None of it changes what is imported.
import { SvelteSet } from "svelte/reactivity";
import type { ImportPlan, RowAsks, SkipWhy, SourceType } from "../core/api";
import { rowId, type Choices } from "./choices";
import type { GroupRef } from "./settle";
import { deckTree, rowsWith } from "./tree";

export type Tab = "decks" | "types" | "check";

/** A card of the file, and the deck it is in. */
export interface CardAt {
  readonly key: string;
  readonly path: readonly string[];
}

/** A card listed to check, among those of its group. */
export interface Checking extends CardAt {
  readonly group: GroupRef;
}

/** What is being given to a card, not yet said: a field by its place, or words of one's own. */
export interface Draft {
  readonly picked: number | "own" | null;
  readonly typed: string;
}

/** A draft is kept by its card and what that lacks: its other side has another. */
export const draftId = (key: string, why: SkipWhy): string => `${why} ${key}`;

/** What was just settled, and how to take it back. */
export interface Settled {
  readonly words: string;
  readonly back: (choices: Choices) => Choices;
  readonly card: Checking;
}

/** The types with cards in the file and fields to place. */
export function typesShown(plan: ImportPlan): SourceType[] {
  return plan.types.filter((t) => t.notes > 0 && t.fields.length > 0);
}

export class ImportView {
  tab = $state<Tab>("decks");
  /** Whether there was ever a card to check: its tab stays once there was. */
  hadChecks = $state(false);
  /** The decks opened in the table of decks, by `rowId`. */
  readonly open = new SvelteSet<string>();
  /** Those opened in the table of one type's cards. */
  readonly openOfType = new SvelteSet<string>();
  /** The type shown. */
  type = $state<string | null>(null);
  /** The card of that type its preview shows. */
  example = $state.raw<CardAt | null>(null);
  checking = $state.raw<Checking | null>(null);
  /** The deck whose count opened the first of its cards: the rest of them come next. */
  deck: readonly string[] | null = null;
  /** On a phone the list and the card open from it take turns. */
  isCardOpen = $state(false);
  /** Asked for from another tab: its heading takes the focus once it shows. */
  isWanted = false;
  /** What was picked or typed for cards since looked away from, by `draftId`; not shown but on a card opened. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- read once, as a card opens
  readonly drafts = new Map<string, Draft>();
  settled = $state.raw<Settled | null>(null);

  constructor(plan: ImportPlan) {
    this.hadChecks = plan.checks.length > 0;
    // A file of one deck opens on what is in it.
    const [only, ...others] = deckTree(plan.rows);
    if (only !== undefined && others.length === 0 && only.inside.length > 0) this.open.add(only.id);
  }

  show(tab: Tab, plan: ImportPlan): void {
    this.settled = null;
    this.isCardOpen = false;
    this.tab = tab;
    const types = typesShown(plan);
    // The type with something to put right comes first.
    if (tab === "types") this.showType((types.find((t) => t.lacks !== null) ?? types.find((t) => t.id === this.type) ?? types[0])?.id ?? null, plan);
  }

  /** Shows the type `id`, its first cards in view. */
  showType(id: string | null, plan: ImportPlan): void {
    this.settled = null;
    this.tab = "types";
    if (id === this.type) return;
    this.type = id;
    this.example = null;
    this.openOfType.clear();
    if (id === null) return;
    const { path } = firstWith(plan, id);
    for (let depth = 1; depth <= path.length; depth += 1) this.openOfType.add(rowId({ path: path.slice(0, depth), card: null }));
  }
}

/** The card a deck's count opens. */
export const firstOf = ({ key, path, type, why }: RowAsks["first"]): Checking => ({ key, path, group: { type, why } });

/** The first card still to settle of the deck at `path` and those inside it. */
export function firstIn(plan: ImportPlan, path: readonly string[]): Checking | null {
  const asks = plan.rows.find((row) => row.path.length === path.length && row.path.every((name, i) => name === path[i]))?.asks;
  return asks ? firstOf(asks.first) : null;
}

/** The first deck that itself holds cards of the type `id`. */
export function firstWith(plan: ImportPlan, id: string): { path: readonly string[] } {
  return rowsWith(plan.rows, id).find((row) => row.types.some((t) => t.id === id && t.own > 0)) ?? { path: [] };
}
