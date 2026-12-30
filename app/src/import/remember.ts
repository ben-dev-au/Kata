// SPDX-License-Identifier: AGPL-3.0-or-later
// What was chosen for a file, kept on this device, so importing it again
// starts from there instead of undoing it.
import type { GroupChoice, ImportPlan, IntoChoice, IntoCollection, RowChoice, SettleChoice, WentInto } from "../core/api";
import { readSetting, writeSetting } from "../settings/stored";
import { intoNamed, isAny, isNumbered, namedCollections, newName, NONE, rowAt, rowId, type Choices, type RowRef } from "./choices";
import { isByPlace, type SettledCard } from "./settle";

const KEY = "kata.import.choices";
/** Files kept, the latest first. */
const MOST = 20;

interface Kept {
  file: string;
  /** `made`: the name its collection was asked by, for one a stopped import made. */
  rows: (RowRef & { row: RowChoice; made?: string })[];
  fields: Choices["fields"];
  /** Kept only where chosen, as by an earlier Kata that had none of these. */
  types?: Choices["types"];
  settled?: [string, SettledCard][];
  groups?: Choices["groups"];
  /** The fields of each type whose cards' fields are chosen, by its id: they are chosen by their places, which a type changed since has otherwise. */
  named?: Record<string, string[]>;
  /** What each column holds, by its heading: another file of the same name may have others. */
  columns?: { names: string[]; roles: NonNullable<Choices["roles"]> };
  /** Its import was set up and hasn't come in whole: these still count though none of its cards are here. */
  begun?: true;
}

/** The file's name without what each export or download of it changes: a date and time, or "(1)". */
function lasting(file: string): string {
  return file.replace(/\d{4}-\d{2}-\d{2}(?:[@ _T-]\d{2}[-.:]?\d{2}[-.:]?\d{2})?/g, "").replace(/ ?\(\d+\)(?=\.[^.]*$|$)/, "");
}

/** What a card can lack and still be settled. */
const CAN_SETTLE: ReadonlySet<string> = new Set(["emptyFront", "emptyBack", "noCloze", "imageOcclusion"]);

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);
const isWords = (value: unknown): value is string[] => Array.isArray(value) && value.every((one) => typeof one === "string");

function isInto(value: unknown): boolean {
  return value === undefined || value === "nowhere" || (isObject(value) && (typeof value["id"] === "string" || typeof value["name"] === "string"));
}

function isRow(value: unknown): boolean {
  return isObject(value) && isWords(value["path"]) && (value["card"] === null || typeof value["card"] === "string") && isObject(value["row"]) && isInto(value["row"]["collection"]) && (value["made"] === undefined || typeof value["made"] === "string");
}

function isWith(value: unknown): boolean {
  return value === undefined || (isObject(value) && (typeof value["words"] === "string" || (typeof value["field"] === "number" && Number.isInteger(value["field"]) && value["field"] >= 0)));
}

function isSettle(value: unknown): value is SettleChoice {
  if (!isObject(value)) return value === "out" || value === "asked";
  const keep = value["keep"];
  return isObject(keep) && isWith(keep["front"]) && isWith(keep["back"]);
}

/** Whether `value` says what the cards of a type lack, and how that was settled. */
function isSettled(value: unknown): boolean {
  return isObject(value) && typeof value["type"] === "string" && typeof value["why"] === "string" && CAN_SETTLE.has(value["why"]) && isSettle(value["settle"]);
}

const isListOf = (value: unknown, is: (one: unknown) => boolean) => value === undefined || (Array.isArray(value) && value.every(is));

const isGroup = (value: unknown) => isSettled(value) && isListOf((value as Record<string, unknown>)["except"], isWords);

function isTypes(value: unknown): boolean {
  return value === undefined || (isObject(value) && Object.values(value).every((t) => isObject(t) && (t["kind"] === undefined || typeof t["kind"] === "string") && (t["out"] === undefined || typeof t["out"] === "boolean")));
}

const isHeld = (value: unknown) => value === undefined || (Array.isArray(value) && value.every((held) => held === "nothing" || held === "words" || held === "cloze"));
const isSettledCard = (value: unknown) => Array.isArray(value) && typeof value[0] === "string" && isSettled(value[1]) && isWords((value[1] as Record<string, unknown>)["path"]) && isHeld((value[1] as Record<string, unknown>)["held"]);

/** Whether `value`, read from the device, is what was kept for a file: it may be damaged. */
function isKept(value: unknown): value is Kept {
  if (!isObject(value) || typeof value["file"] !== "string") return false;
  const { rows, fields, columns, types, settled, groups, named } = value;
  return (named === undefined || (isObject(named) && Object.values(named).every(isWords))) && isTypes(types) && isListOf(settled, isSettledCard) && isListOf(groups, isGroup) && Array.isArray(rows) && rows.every(isRow) && isObject(fields) && Object.values(fields).every(isWords) && (columns === undefined || (isObject(columns) && isWords(columns["names"]) && isWords(columns["roles"])));
}

function all(storage?: Storage): Kept[] {
  try {
    const kept: unknown = JSON.parse(readSetting(KEY, storage) ?? "[]");
    return Array.isArray(kept) ? kept.filter(isKept) : [];
  } catch {
    return [];
  }
}

function keep(kept: readonly Kept[], storage?: Storage): void {
  writeSetting(KEY, kept.length === 0 ? null : JSON.stringify(kept.slice(0, MOST)), storage);
}

/** The id of the collection `row` sends to, where it is by id. */
function idOf({ collection }: RowChoice): string | null {
  return typeof collection === "object" && "id" in collection ? collection.id : null;
}

/** Keeps `choices` for the file `plan` read, whose import has started or which is left for now, in place of any kept before. Pasted text has no name to keep them by. */
export function remember(plan: ImportPlan, choices: Choices, storage?: Storage): void {
  if (plan.file === "") return;
  const name = lasting(plan.file);
  const others = all(storage).filter((k) => k.file !== name);
  const { rows, fields, types, settled, groups, roles } = choices;
  const before = new Map(all(storage).find((k) => k.file === name)?.rows.map((r) => [rowId(r), r]));
  const asked = [...rows.values()].map((r) => {
    const was = before.get(rowId(r));
    // Still the collection a stopped import made: what it was asked by is kept.
    return was?.made !== undefined && idOf(was.row) === idOf(r.row) ? { ...r, made: was.made } : r;
  });
  // Fields are settled by their places, which another file of the name may have otherwise.
  const held = roles ?? (settled.size + groups.length > 0 ? plan.columns?.roles : undefined);
  const byPlace = new Set([...Object.keys(fields), ...[...settled.values(), ...groups].map(({ type }) => type)]);
  const named = Object.fromEntries(plan.types.filter(({ id }) => byPlace.has(id)).map((t) => [t.id, t.fields.map((f) => f.name)]));
  const mine: Kept = { file: name, begun: true, rows: asked, fields, ...(Object.keys(named).length === 0 ? {} : { named }), ...(Object.keys(types).length === 0 ? {} : { types }), ...(settled.size === 0 ? {} : { settled: [...settled] }), ...(groups.length === 0 ? {} : { groups }), ...(held === undefined || plan.columns === null ? {} : { columns: { names: plan.columns.names, roles: held } }) };
  keep(isAny(choices) ? [mine, ...others] : others, storage);
}

/** Lets go of what was chosen for `file`. */
export function letGo(file: string, storage?: Storage): void {
  const name = lasting(file);
  keep(all(storage).filter((k) => k.file !== name), storage);
}

/** The place in the plan's list of the collection a deck was sent `into`. A new one may have a number there, its name taken. */
function placeOf(into: IntoChoice, { collections }: ImportPlan, named: ReadonlySet<string>): number {
  if (into === "nowhere") return collections.findIndex((c) => c.name === null);
  if ("id" in into) return collections.findIndex((c) => c.id === into.id);
  const made = (is: (name: string) => boolean) => collections.findIndex((c) => c.id === null && c.name !== null && is(c.name));
  const own = made((name) => name === into.name);
  return own >= 0 ? own : made((name) => isNumbered(name, into.name) && !named.has(name));
}

/** Whether the deck at `path` has no card here though its file is in: none was here before, and none was brought in or none of those could be, `ids` being where the others went. */
function isStillOut(path: readonly string[], { rows }: ImportPlan, ids: ReadonlyMap<number, string | null>): boolean {
  const deck = rowAt(rows, path);
  if (deck === undefined || deck.fresh !== deck.total) return false;
  const inside = rows.filter((row) => path.every((name, i) => row.path[i] === name));
  return deck.cards === 0 || !inside.some(({ collection: { value } }) => value !== null && ids.has(value));
}

/** The import of `plan` ended, its new cards in `went`. In `whole`, its decks are from now on where their cards are, wherever they are moved, so where they were sent is let go, but for a deck none of whose cards could come in; stopped, they go on to the collections made for them. */
export function cameIn(plan: ImportPlan, went: readonly WentInto[], whole: boolean, storage?: Storage): void {
  const name = lasting(plan.file);
  const ids = new Map(went.map(({ at, id }) => [at, id]));
  const kept = all(storage).map((k): Kept => {
    if (k.file !== name) return k;
    const named = new Set(namedCollections(k.rows));
    const rows = k.rows.flatMap((r) => {
      const { collection, ...rest } = r.row;
      if (collection === undefined) return [r];
      if (!whole) {
        const made = newName(collection);
        const id = ids.get(placeOf(collection, plan, named)) ?? null;
        return [id === null || made === null ? r : { ...r, row: { ...rest, collection: { id } }, made }];
      }
      if (isStillOut(r.path, plan, ids)) return [r];
      return Object.keys(rest).length > 0 ? [{ path: r.path, card: r.card, row: rest }] : [];
    });
    const { begun, ...others } = k;
    return { ...others, ...(whole || begun === undefined ? {} : { begun }), rows };
  });
  keep(kept.filter((k) => k.rows.length > 0 || Object.keys(k.fields).length > 0 || [k.columns, k.types, k.settled, k.groups].some((one) => one !== undefined)), storage);
}

/** The collection a kept row sends its deck to, of those `here`; by name, of those `free`. */
function sentTo({ row: { collection }, made }: Kept["rows"][number], here: readonly IntoCollection[], free: readonly IntoCollection[]): IntoChoice | undefined {
  if (collection === undefined || collection === "nowhere") return collection;
  if ("name" in collection) return intoNamed(collection.name, free);
  // Made by an import that was stopped, and deleted since: it's made again.
  return made === undefined || here.some((c) => c.id === collection.id) ? collection : intoNamed(made, free);
}

/** What was chosen last time for the file `plan` read, where it still fits; `null` for nothing. Where its cards are now is for the next plan to say (`asPlanned`). A package counts only when its cards are here, or its import was begun and not finished. `here`: the library's collections, archived ones too. */
export function recall(plan: ImportPlan, here: readonly IntoCollection[], storage?: Storage): Choices | null {
  if (plan.file === "") return null;
  const kept = all(storage).find((k) => k.file === lasting(plan.file));
  if (kept === undefined || (plan.columns === null && plan.again === null && kept.begun !== true)) return null;
  const decks = new Set(plan.rows.map((row) => rowId({ path: row.path, card: null })));
  // Made for another deck, one may have the name asked for this.
  const others = new Set(kept.rows.map(({ row, made }) => (made === undefined ? null : idOf(row))));
  const free = here.filter(({ id }) => !others.has(id));
  const rows = kept.rows
    .filter((r) => r.card !== null || decks.has(rowId({ path: r.path, card: null })))
    .map((kept) => {
      const { path, card, row } = kept;
      const into = sentTo(kept, here, free);
      return { path, card, row: into === undefined ? row : { ...row, collection: into } };
    });
  const hasType = (id: string) => plan.types.some((t) => t.id === id);
  /** Whether the type `id` has the fields it had. */
  const isAsItWas = (id: string) => {
    const now = plan.types.find((t) => t.id === id)?.fields.map((f) => f.name);
    const was = kept.named?.[id];
    return now !== undefined && (was === undefined || (was.length === now.length && was.every((name, i) => name === now[i])));
  };
  const fields = Object.fromEntries(Object.entries(kept.fields).filter(([id, sides]) => isAsItWas(id) && plan.types.find((t) => t.id === id)?.fields.length === sides.length));
  const headings = plan.columns?.names;
  const same = kept.columns?.names.length === headings?.length && kept.columns?.names.every((name, i) => headings?.[i] === name);
  // Its fields are named by their places, so a type or column list that changed since says something else.
  const fits = ({ type, settle }: GroupChoice | SettledCard) => (isByPlace(settle) ? (type === "" ? same : isAsItWas(type)) : type === "" || hasType(type));
  const types = Object.fromEntries(Object.entries(kept.types ?? {}).filter(([id]) => hasType(id)));
  const settled = new Map((kept.settled ?? []).filter(([, card]) => fits(card) === true));
  const groups = (kept.groups ?? []).filter((group) => fits(group) === true);
  const choices: Choices = { ...NONE, rows: new Map(rows.map((r) => [rowId(r), r])), fields, types, settled, groups, ...(same === true && kept.columns !== undefined ? { roles: kept.columns.roles } : {}) };
  return isAny(choices) ? choices : null;
}
