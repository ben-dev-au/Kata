// SPDX-License-Identifier: AGPL-3.0-or-later
// The cards listed to check, group by group, read again after each plan;
// and which comes next once one is settled.
import { MAX_IMPORT_CARDS, type CheckGroup, type ImportNote, type ImportPlan } from "../core/api";
import type { ImportFlow } from "./flow.svelte";
import { Latest } from "./latest";
import type { GroupRef } from "./settle";
import type { CardAt, Checking } from "./view.svelte";

/** Cards of a group listed at first, and added each time more are asked for. */
export const FIRST = 8;
const MORE = 100;

export interface Listed {
  readonly group: CheckGroup;
  readonly notes: readonly ImportNote[];
  /** Those still to settle with something in each field. */
  readonly holding: readonly number[];
}

export const groupId = ({ type, why }: GroupRef): string => `${why} ${type}`;

export class Checks {
  lists = $state.raw<readonly Listed[] | null>(null);
  failed = $state(false);
  /** The plan the lists are of. */
  readFor = $state<number>();
  readonly #flow: ImportFlow;
  readonly #latest = new Latest();
  /** How many of each group are listed, for those with more asked for. */
  #most: Readonly<Record<string, number>> = {};

  constructor(flow: ImportFlow) {
    this.#flow = flow;
  }

  /** Reads the cards of `plan`'s groups; settled once they show. */
  read(plan: ImportPlan): Promise<void> {
    return new Promise((resolve) => {
      this.#latest.run(
        Promise.all(plan.checks.map((group) => this.#list(group))),
        (lists) => {
          this.lists = lists;
          this.readFor = plan.version;
          this.failed = false;
          resolve();
        },
        () => {
          this.failed = true;
          resolve();
        },
      );
    });
  }

  cancel(): void {
    this.#latest.cancel();
  }

  async #list(group: CheckGroup): Promise<Listed> {
    const count = Math.min(group.cards, this.#most[groupId(group)] ?? FIRST);
    const starts = Array.from({ length: Math.ceil(count / MAX_IMPORT_CARDS) }, (_, i) => i * MAX_IMPORT_CARDS);
    const pages = await Promise.all(starts.map((from) => this.#page(group, from, Math.min(MAX_IMPORT_CARDS, count - from))));
    return { group, notes: pages.flatMap((page) => page.notes), holding: pages[0]?.holding ?? [] };
  }

  #page(group: GroupRef, from: number, count: number) {
    return this.#flow.notes({ type: group.type, within: { lacking: group.why } }, from, count);
  }

  /** How many more of `list` are shown next. */
  next(list: Listed): number {
    return Math.min(MORE, list.group.cards - list.notes.length);
  }

  /** Lists more of a group: enough to hold its `least`th, where that is said. */
  more(list: Pick<Listed, "group" | "notes">, plan: ImportPlan, least = 0): Promise<void> {
    this.#most = { ...this.#most, [groupId(list.group)]: Math.max(least + 1, list.notes.length + MORE) };
    return this.read(plan);
  }

  /** Where `card` is among those of its group; `null` when it is there no more. */
  async find(card: CardAt & { group: GroupRef }, plan: ImportPlan): Promise<Checking | null> {
    const group = plan.checks.find((g) => groupId(g) === groupId(card.group));
    for (let from = 0; group !== undefined && from < group.cards; from += MAX_IMPORT_CARDS) {
      const { notes } = await this.#page(group, from, Math.min(MAX_IMPORT_CARDS, group.cards - from));
      const i = notes.findIndex((note) => note.key === card.key);
      if (i >= 0) return { key: card.key, path: card.path, group: { type: group.type, why: group.why }, at: from + i };
    }
    return null;
  }

  /** The first card still to settle after `from`: further down its own group, then up from its top, then in the others. */
  async after(from: Checking | null, plan: ImportPlan): Promise<Checking | null> {
    const own = from === null ? undefined : plan.checks.find((g) => groupId(g) === groupId(from.group));
    const start = from === null ? 0 : from.at + 1;
    if (own !== undefined && own.asks > 0) {
      const found = (await this.#firstAsking(own, start, own.cards)) ?? (await this.#firstAsking(own, 0, start));
      if (found !== null) return found;
    }
    for (const group of plan.checks) {
      if (group === own || group.asks === 0) continue;
      const found = await this.#firstAsking(group, 0, group.cards);
      if (found !== null) return found;
    }
    return null;
  }

  async #firstAsking(group: CheckGroup, from: number, to: number): Promise<Checking | null> {
    for (let at = from; at < to; at += MAX_IMPORT_CARDS) {
      const { notes } = await this.#page(group, at, Math.min(MAX_IMPORT_CARDS, to - at));
      const i = notes.findIndex((note) => note.check?.stands === "asks");
      const note: CardAt | undefined = notes[i];
      if (note !== undefined) return { key: note.key, path: note.path, group: { type: group.type, why: group.why }, at: at + i };
    }
    return null;
  }
}
