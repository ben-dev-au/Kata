// SPDX-License-Identifier: AGPL-3.0-or-later
// What has been chosen for an import, row by row: for everything, for a
// deck, or for one card. A row holds only what was set on it; the core
// follows the rows above for the rest.
import type { AgainChoice, ColumnRole, DeckRow, FieldSide, GroupChoice, ImportPlan, IntoChoice, IntoCollection, PlanOptions, RowChoice, TagChoice, TypeChoice } from "../core/api";
import type { SettledCard } from "./settle";

/** A row of the table: the deck at `path` (none for everything), or the card in it with the key `card`. */
export interface RowRef {
  readonly path: readonly string[];
  readonly card: string | null;
}

export interface Choices {
  readonly again?: AgainChoice;
  readonly restore?: boolean;
  readonly roles?: ColumnRole[];
  /** The rows with something set on them, by `rowId`. */
  readonly rows: ReadonlyMap<string, RowRef & { readonly row: RowChoice }>;
  /** Where each source type's fields go, by the type's id, for those changed. */
  readonly fields: Readonly<Record<string, FieldSide[]>>;
  /** What each source type's cards come in as, by the type's id, for those changed. */
  readonly types: Readonly<Record<string, TypeChoice>>;
  /** How each card that lacks something was settled by itself, by its key. */
  readonly settled: ReadonlyMap<string, SettledCard>;
  /** How those of a type that lack the same were settled together. */
  readonly groups: readonly GroupChoice[];
}

export const NONE: Choices = { rows: new Map(), fields: {}, types: {}, settled: new Map(), groups: [] };

/** The row for everything. */
export const EVERYTHING: RowRef = { path: [], card: null };

/** One name for each row: no deck's name holds a control character. A card goes by its key, wherever the file has it. */
export function rowId(ref: RowRef): string {
  return ref.card === null ? ref.path.join("\u0000") : `\u0001${ref.card}`;
}

/** What is set on `ref` itself. */
export function setOn(choices: Choices, ref: RowRef): RowChoice {
  return choices.rows.get(rowId(ref))?.row ?? {};
}

function isInside(ref: RowRef, other: RowRef): boolean {
  if (ref.card !== null || other.path.length < ref.path.length) return false;
  return (other.card !== null || other.path.length > ref.path.length) && ref.path.every((name, i) => other.path[i] === name);
}

/** The rows above `ref`, nearest first. */
export function above(ref: RowRef): RowRef[] {
  const from = ref.card === null ? ref.path.length - 1 : ref.path.length;
  return Array.from({ length: from + 1 }, (_, i) => ({ path: ref.path.slice(0, from - i), card: null }));
}

/** The nearest row above `ref` with `key` set, if one has. */
export function setAbove<K extends keyof RowChoice>(choices: Choices, ref: RowRef, key: K): { ref: RowRef; value: NonNullable<RowChoice[K]> } | null {
  for (const row of above(ref)) {
    const value = setOn(choices, row)[key];
    if (value !== undefined) return { ref: row, value };
  }
  return null;
}

/** `row` without what is unset, so a row back to following the others isn't kept. */
function trimmed(row: RowChoice): RowChoice {
  const tags = row.tags !== undefined && Object.keys(row.tags).length > 0 ? row.tags : undefined;
  return Object.fromEntries(Object.entries({ ...row, tags }).filter(([, value]) => value !== undefined));
}

/** `choices` with the rows `which` picks changed by `change`. */
function changed(choices: Choices, refs: Iterable<RowRef>, change: (row: RowChoice) => RowChoice): Choices {
  const rows = new Map(choices.rows);
  for (const ref of refs) {
    const id = rowId(ref);
    const row = trimmed(change(rows.get(id)?.row ?? {}));
    if (Object.keys(row).length === 0) rows.delete(id);
    else rows.set(id, { path: ref.path, card: ref.card, row });
  }
  return { ...choices, rows };
}

function inside(choices: Choices, ref: RowRef): RowRef[] {
  return [...choices.rows.values()].filter((row) => isInside(ref, row));
}

/** `key` set to `value` on `ref`; `undefined` goes back to following the rows above. */
export function set<K extends "collection" | "kind" | "text">(choices: Choices, ref: RowRef, key: K, value: RowChoice[K] | undefined): Choices {
  return changed(choices, [ref], (row) => ({ ...row, [key]: value }) as RowChoice);
}

/** Every card in `ref` brought in, or left out: what the rows inside said goes. */
export function tick(choices: Choices, ref: RowRef, on: boolean): Choices {
  const cleared = changed(choices, inside(choices, ref), (row) => ({ ...row, include: undefined }) as unknown as RowChoice);
  const follows = (setAbove(cleared, ref, "include")?.value ?? true) === on;
  return changed(cleared, [ref], (row) => ({ ...row, include: follows ? undefined : on }) as RowChoice);
}

/** What `row` says of `tag`, which may be named as something every object has. */
function saysOf(row: RowChoice, tag: string): TagChoice | undefined {
  return row.tags !== undefined && Object.hasOwn(row.tags, tag) ? row.tags[tag] : undefined;
}

function without(row: RowChoice, tag: string): RowChoice {
  return { ...row, tags: Object.fromEntries(Object.entries(row.tags ?? {}).filter(([name]) => name !== tag)) };
}

function withTag(choices: Choices, ref: RowRef, tag: string, choice: TagChoice | null): Choices {
  const cleared = changed(choices, inside(choices, ref), (row) => without(row, tag));
  return changed(cleared, [ref], (row) => {
    const rest = without(row, tag);
    return choice === null ? rest : { ...rest, tags: { ...rest.tags, [tag]: choice } };
  });
}

/** `tag` given to every card in `ref`. */
export function addTag(choices: Choices, ref: RowRef, tag: string): Choices {
  return withTag(choices, ref, tag, "add");
}

/** `tag` kept on the cards in `ref` that have it, or left off them all. */
export function tickTag(choices: Choices, ref: RowRef, tag: string, on: boolean): Choices {
  if (!on) return withTag(choices, ref, tag, "out");
  if (saysOf(setOn(choices, ref), tag) === "add") return withTag(choices, ref, tag, "add");
  // The nearest row above to say anything of it: left out there, it's kept here.
  const said = above(ref).map((row) => saysOf(setOn(choices, row), tag)).find((choice) => choice !== undefined);
  return withTag(choices, ref, tag, said === "out" ? "keep" : null);
}

/** Each of the file's top decks in a collection of its own name: the one here with that name, or a new one. */
export function oneForEach(choices: Choices, rows: readonly DeckRow[], here: readonly IntoCollection[]): Choices {
  const tops = rows.filter((row) => row.path.length === 1).map((row): RowRef => ({ path: row.path, card: null }));
  return tops.reduce((all, ref) => set(all, ref, "collection", intoNamed(ref.path[0] ?? "", here)), choices);
}

/** The collection called `name`: one here, else a new one. */
export function intoNamed(name: string, here: readonly IntoCollection[]): IntoChoice {
  const found = here.find((c) => c.name === name);
  return found !== undefined && found.id !== null ? { id: found.id } : { name };
}

/** The name of the new collection `into` asks for, if it asks for one. */
export function newName(into: IntoChoice | undefined): string | null {
  return typeof into === "object" && "name" in into ? into.name : null;
}

/** The new collections named on any of `rows`, once each. */
export function namedCollections(rows: Iterable<{ readonly row: RowChoice }>): string[] {
  return [...new Set([...rows].map(({ row }) => newName(row.collection)).filter((name) => name !== null))];
}

/** The deck's row at `path`. */
export function rowAt(rows: readonly DeckRow[], path: readonly string[]): DeckRow | undefined {
  return rows.find((row) => row.path.length === path.length && row.path.every((name, i) => path[i] === name));
}

/** Whether `name` is `chosen`, or that with the number a taken name gets. */
export function isNumbered(name: string, chosen: string): boolean {
  return name === chosen || (name.startsWith(`${chosen} `) && /^\d+$/.test(name.slice(chosen.length + 1)));
}

/** `choices` as `plan`, made with them, has them: each new collection by the name it will get, and each card in the deck the file has it in now. A card with no row, as when the columns make it one with another, keeps what was said of it. */
export function asPlanned(choices: Choices, plan: ImportPlan): Choices {
  const at = new Map(plan.cardsAt.map((card) => [card.key, card]));
  const rows = [...choices.rows.values()].flatMap((ref) => {
    if (ref.card !== null) {
      return [{ ...ref, path: at.get(ref.card)?.path ?? ref.path }];
    }
    const asked = newName(ref.row.collection);
    const shown = rowAt(plan.rows, ref.path);
    if (asked === null || shown === undefined || shown.fresh === 0) return [ref];
    const into = shown.collection.value === null ? undefined : plan.collections[shown.collection.value];
    return into?.id === null && into.name !== null && isNumbered(into.name, asked) ? [{ ...ref, row: { ...ref.row, collection: { name: into.name } } }] : [ref];
  });
  const settled = new Map(
    [...choices.settled].map(([key, card]) => {
      const { path = card.path, reads = card.reads } = at.get(key) ?? {};
      return [key, { ...card, path, ...(reads === undefined ? {} : { reads }) }];
    }),
  );
  return { ...choices, rows: new Map(rows.map((ref) => [rowId(ref), ref])), settled };
}

/** Whether anything is set on any row, field, type, card or column. */
export function isAny({ rows, fields, types, settled, groups, roles }: Choices): boolean {
  return rows.size + settled.size + groups.length + Object.keys(fields).length + Object.keys(types).length > 0 || roles !== undefined;
}

/** What the core is sent. */
export function toOptions(choices: Choices): PlanOptions {
  const { again, restore, roles, fields, types, settled, groups } = choices;
  const rows = [...choices.rows.values()];
  return {
    ...(again === undefined ? {} : { again }),
    ...(restore === undefined ? {} : { restore }),
    ...(roles === undefined ? {} : { roles }),
    decks: rows.filter((r) => r.card === null).map(({ path, row }) => ({ path: [...path], row })),
    cards: Object.fromEntries(rows.flatMap(({ card, row }) => (card === null ? [] : [[card, row]]))),
    fields: { ...fields },
    types: { ...types },
    settled: Object.fromEntries([...settled].map(([key, { why, settle, reads }]) => [key, { why, settle, ...(reads === undefined ? {} : { reads }) }])),
    groups: [...groups],
  };
}

/** `choices` without those of cards the file no longer has. */
export function heldBy(choices: Choices, plan: ImportPlan): Choices {
  const has = new Set(plan.cardsAt.map(({ key }) => key));
  const settled = new Map([...choices.settled].filter(([key]) => has.has(key)));
  return { ...choices, rows: new Map([...choices.rows].filter(([, { card }]) => card === null || has.has(card))), settled };
}
