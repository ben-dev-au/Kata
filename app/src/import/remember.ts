// SPDX-License-Identifier: AGPL-3.0-or-later
// What was chosen for a file, kept on this device, so importing it again
// starts from there instead of undoing it.
import type { ImportPlan, IntoChoice, IntoCollection, RowChoice } from "../core/api";
import { readSetting, writeSetting } from "../settings/stored";
import { intoNamed, isAny, isNumbered, namedCollections, NONE, rowId, type Choices, type RowRef } from "./choices";

const KEY = "kata.import.choices";
/** Files kept, the latest first. */
const MOST = 20;

interface Kept {
  file: string;
  rows: (RowRef & { row: RowChoice })[];
  fields: Choices["fields"];
  /** What each column holds, by its heading: another file of the same name may have others. */
  columns?: { names: string[]; roles: NonNullable<Choices["roles"]> };
  /** Its import was started and hasn't come in whole: these still count though none of its cards are here. */
  begun?: true;
}

/** The file's name without what each export or download of it changes: a date and time, or "(1)". */
function lasting(file: string): string {
  return file.replace(/\d{4}-\d{2}-\d{2}(?:[@ _T-]\d{2}[-.:]?\d{2}[-.:]?\d{2})?/g, "").replace(/ ?\(\d+\)(?=\.[^.]*$|$)/, "");
}

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);
const isWords = (value: unknown): value is string[] => Array.isArray(value) && value.every((one) => typeof one === "string");

function isRow(value: unknown): boolean {
  return isObject(value) && isWords(value["path"]) && (value["card"] === null || typeof value["card"] === "string") && isObject(value["row"]);
}

/** Whether `value`, read from the device, is what was kept for a file: it may be damaged. */
function isKept(value: unknown): value is Kept {
  if (!isObject(value) || typeof value["file"] !== "string") return false;
  const { rows, fields, columns } = value;
  return Array.isArray(rows) && rows.every(isRow) && isObject(fields) && Object.values(fields).every(isWords) && (columns === undefined || (isObject(columns) && isWords(columns["names"]) && isWords(columns["roles"])));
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

/** Keeps `choices` for the file `plan` read, whose import has started, in place of any kept before. Pasted text has no name to keep them by. */
export function remember(plan: ImportPlan, choices: Choices, storage?: Storage): void {
  if (plan.file === "") return;
  const name = lasting(plan.file);
  const others = all(storage).filter((k) => k.file !== name);
  const { rows, fields, roles } = choices;
  const mine: Kept = { file: name, begun: true, rows: [...rows.values()], fields, ...(roles === undefined || plan.columns === null ? {} : { columns: { names: plan.columns.names, roles } }) };
  keep(isAny(choices) ? [mine, ...others] : others, storage);
}

/** Lets go of what was chosen for `file`. */
export function letGo(file: string, storage?: Storage): void {
  const name = lasting(file);
  keep(all(storage).filter((k) => k.file !== name), storage);
}

/** Which of `made`, the collections new cards went to, a deck sent to `into` went to: a new one may have got a number since, its name taken. */
function wentTo(into: IntoChoice, made: readonly IntoCollection[], named: ReadonlySet<string>): string | null {
  if ("id" in into) return made.find((c) => c.id === into.id)?.id ?? null;
  const found = made.find((c) => c.name === into.name) ?? made.find((c) => isNumbered(c.name, into.name) && !named.has(c.name));
  return found?.id ?? null;
}

/** The file's import ended, its new cards in `made`. In `whole`, its decks are from now on where their cards are, wherever they are moved, so where those were sent is let go; stopped, they go on to the collections made for them. */
export function cameIn(file: string, made: readonly IntoCollection[], whole: boolean, storage?: Storage): void {
  const name = lasting(file);
  const kept = all(storage).map((k): Kept => {
    if (k.file !== name) return k;
    const named = new Set(namedCollections(k.rows));
    const rows = k.rows.flatMap((r) => {
      const { collection, ...rest } = r.row;
      const id = collection === undefined ? null : wentTo(collection, made, named);
      if (id === null) return [r];
      if (!whole) return [{ ...r, row: { ...rest, collection: { id } } }];
      return Object.keys(rest).length > 0 ? [{ ...r, row: rest }] : [];
    });
    const { begun, ...others } = k;
    return { ...others, ...(whole || begun === undefined ? {} : { begun }), rows };
  });
  keep(kept.filter((k) => k.rows.length > 0 || Object.keys(k.fields).length > 0 || k.columns !== undefined), storage);
}

/** What was chosen last time for the file `plan` read, where it still fits; `null` for nothing. Where its cards are now is for the next plan to say (`asPlanned`). A package counts only when its cards are here, or its import was begun and not finished. `here`: the library's collections, archived ones too. */
export function recall(plan: ImportPlan, here: readonly IntoCollection[], storage?: Storage): Choices | null {
  if (plan.file === "") return null;
  const kept = all(storage).find((k) => k.file === lasting(plan.file));
  if (kept === undefined || (plan.columns === null && plan.again === null && kept.begun !== true)) return null;
  const decks = new Set(plan.rows.map((row) => rowId({ path: row.path, card: null })));
  const rows = kept.rows
    .filter((r) => r.card !== null || decks.has(rowId({ path: r.path, card: null })))
    .map(({ path, card, row }) => {
      const { collection } = row;
      // Made by the import that was stopped, it's here by its name now.
      const into = collection !== undefined && "name" in collection ? intoNamed(collection.name, here) : collection;
      return { path, card, row: into === undefined ? row : { ...row, collection: into } };
    });
  const fields = Object.fromEntries(Object.entries(kept.fields).filter(([id, sides]) => plan.types.find((t) => t.id === id)?.fields.length === sides.length));
  const headings = plan.columns?.names;
  const same = kept.columns?.names.length === headings?.length && kept.columns?.names.every((name, i) => headings?.[i] === name);
  const choices: Choices = { ...NONE, rows: new Map(rows.map((r) => [rowId(r), r])), fields, ...(same === true && kept.columns !== undefined ? { roles: kept.columns.roles } : {}) };
  return isAny(choices) ? choices : null;
}
