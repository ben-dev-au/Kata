// SPDX-License-Identifier: AGPL-3.0-or-later
// The cards listed to check, group by group, read again after each plan;
// and which comes next once one is settled.
import { MAX_IMPORT_CARDS, type CheckGroup, type ImportNote, type ImportNotes, type ImportPlan, type NotesOf } from "../core/api";
import type { ImportFlow } from "./flow.svelte";
import type { GroupRef } from "./settle";
import type { Checking } from "./view.svelte";

/** Cards of a group listed at first, and added each time more are asked for. */
export const FIRST = 8;
const MORE = 100;

export interface Listed {
  readonly group: CheckGroup;
  readonly notes: readonly ImportNote[];
  /** Some from further down than those: the one looked at, and the first still to settle. */
  readonly beyond: readonly ImportNote[];
  /** Those still to settle with something in each field. */
  readonly holding: readonly number[];
}

export const groupId = ({ type, why }: GroupRef): string => `${why} ${type}`;
const isGroup = (group: GroupRef) => (other: GroupRef) => groupId(other) === groupId(group);
const isAsking = (note: ImportNote) => note.check?.stands === "asks";

const at = (group: GroupRef, { key, path }: ImportNote): Checking => ({ key, path, group: { type: group.type, why: group.why } });

/** Groups that lack the same one after the other, in the order the first of each comes. */
function together(groups: readonly CheckGroup[]): CheckGroup[] {
  return [...new Set(groups.map((g) => g.why))].flatMap((why) => groups.filter((g) => g.why === why));
}

export class Checks {
  lists = $state.raw<readonly Listed[] | null>(null);
  failed = $state(false);
  /** The plan the lists are of. */
  readFor = $state<number>();
  readonly #flow: ImportFlow;
  #asked = 0;
  /** How many of each group are listed, for those with more asked for. */
  #most: Readonly<Record<string, number>> = {};

  constructor(flow: ImportFlow) {
    this.#flow = flow;
  }

  /** Reads the cards of `plan`'s groups, `wanted` among them. `false` when they can't be read, or others were asked for since. */
  async read(plan: ImportPlan, wanted: Checking | null): Promise<boolean> {
    this.#asked += 1;
    const mine = this.#asked;
    try {
      const lists = await Promise.all(together(plan.checks).map((group) => this.#list(group, wanted)));
      if (mine !== this.#asked) return false;
      this.lists = lists;
      this.readFor = plan.version;
      this.failed = false;
      return true;
    } catch {
      if (mine === this.#asked) this.failed = true;
      return false;
    }
  }

  cancel(): void {
    this.#asked += 1;
  }

  async #list(group: CheckGroup, wanted: Checking | null): Promise<Listed> {
    const { notes: top, holding } = await this.#pages(group, 0, this.#most[groupId(group)] ?? FIRST);
    let notes: readonly ImportNote[] = top;
    let beyond: { from: number; notes: readonly ImportNote[] } = { from: Infinity, notes: [] };
    const isListed = (is: (note: ImportNote) => boolean) => notes.some(is) || beyond.notes.some(is);

    /** Lists `sought` too: with everything down to it where it is near enough, and with the few after it where it isn't. */
    const list = async (sought: NonNullable<NotesOf["seek"]>) => {
      const found = await this.#page(group, sought === "asks" ? notes.length : 0, FIRST, sought);
      if (found.notes.length === 0) return;
      if (found.from >= notes.length + MORE) {
        const more = found.notes.filter(({ key }) => !isListed((note) => note.key === key));
        beyond = found.from < beyond.from ? { from: found.from, notes: [...more, ...beyond.notes] } : { ...beyond, notes: [...beyond.notes, ...more] };
        return;
      }
      this.#most = { ...this.#most, [groupId(group)]: notes.length + MORE };
      const rest = await this.#pages(group, notes.length, MORE);
      notes = [...notes, ...rest.notes];
    };

    if (wanted !== null && isGroup(group)(wanted.group) && !isListed((note) => note.key === wanted.key)) await list({ card: wanted.key });
    // One still to settle is never left out of sight under "Show more".
    if (group.asks > 0 && !isListed(isAsking)) await list("asks");
    return { group, notes, beyond: beyond.notes, holding };
  }

  async #pages(group: CheckGroup, from: number, count: number): Promise<Pick<ImportNotes, "notes" | "holding">> {
    const to = Math.min(group.cards, from + count);
    const starts = Array.from({ length: Math.ceil((to - from) / MAX_IMPORT_CARDS) }, (_, i) => from + i * MAX_IMPORT_CARDS);
    const pages = await Promise.all(starts.map((start) => this.#page(group, start, Math.min(MAX_IMPORT_CARDS, to - start))));
    return { notes: pages.flatMap((page) => page.notes), holding: pages[0]?.holding ?? [] };
  }

  #page(group: GroupRef, from: number, count: number, seek?: NotesOf["seek"]): Promise<ImportNotes> {
    return this.#flow.notes({ type: group.type, within: { lacking: group.why }, ...(seek === undefined ? {} : { seek }) }, from, count);
  }

  /** How many of `list` aren't shown, and how many of them are shown next. */
  rest({ group, notes, beyond }: Listed): { hidden: number; next: number } {
    const hidden = group.cards - notes.length - beyond.length;
    return { hidden, next: Math.min(MORE, group.cards - notes.length) };
  }

  /** Lists more of a group. */
  more({ group, notes }: Listed, plan: ImportPlan, wanted: Checking | null): Promise<boolean> {
    this.#most = { ...this.#most, [groupId(group)]: notes.length + MORE };
    return this.read(plan, wanted);
  }

  /** The card `wanted` wherever it is listed now, which may be under something else its type's cards lack; `null` when it's nowhere. */
  async find(wanted: Checking, plan: ImportPlan): Promise<{ card: Checking; asks: boolean } | null> {
    const own = plan.checks.filter(isGroup(wanted.group));
    for (const group of [...own, ...plan.checks.filter((g) => g.type === wanted.group.type && !own.includes(g))]) {
      const [note] = (await this.#page(group, 0, 1, { card: wanted.key })).notes;
      if (note !== undefined) return { card: at(group, note), asks: isAsking(note) };
    }
    return null;
  }

  /** The first card still to settle after `from`: further down its own group, then up from its top, then in the others. */
  async after(from: Checking | null, plan: ImportPlan): Promise<Checking | null> {
    const groups = together(plan.checks);
    const own = from === null ? undefined : groups.find(isGroup(from.group));
    if (from !== null && own !== undefined && own.asks > 0) {
      const place = (await this.#page(own, 0, 1, { card: from.key })).from;
      const found = (await this.#firstAsking(own, place)) ?? (await this.#firstAsking(own, 0));
      if (found !== null) return found;
    }
    for (const group of groups) {
      const found = group === own || group.asks === 0 ? null : await this.#firstAsking(group, 0);
      if (found !== null) return found;
    }
    return null;
  }

  async #firstAsking(group: CheckGroup, from: number): Promise<Checking | null> {
    const [note] = (await this.#page(group, from, 1, "asks")).notes;
    return note === undefined ? null : at(group, note);
  }
}
