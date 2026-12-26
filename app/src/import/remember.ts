// SPDX-License-Identifier: AGPL-3.0-or-later
// What was chosen for a file, kept on this device, so importing it again
// starts from there instead of undoing it.
import type { CollectionSummary, ImportPlan, RowChoice } from "../core/api";
import { readSetting, writeSetting } from "../settings/stored";
import { intoNamed, isAny, NONE, rowId, type Choices, type RowRef } from "./choices";

const KEY = "kata.import.choices";
/** Files kept, the latest first. */
const MOST = 20;

interface Kept {
  file: string;
  rows: (RowRef & { row: RowChoice })[];
  fields: Choices["fields"];
  /** What each column holds, by its heading: another file of the same name may have others. */
  columns?: { names: string[]; roles: NonNullable<Choices["roles"]> };
}

/** The file's name without what each export or download of it changes: a date and time, or "(1)". */
function lasting(file: string): string {
  return file.replace(/\d{4}-\d{2}-\d{2}(?:[@ _T-]\d{2}[-.:]?\d{2}[-.:]?\d{2})?/g, "").replace(/ ?\(\d+\)(?=\.[^.]*$|$)/, "");
}

function all(storage?: Storage): Kept[] {
  try {
    const kept: unknown = JSON.parse(readSetting(KEY, storage) ?? "[]");
    return Array.isArray(kept) ? kept.filter((k: Partial<Kept> | null): k is Kept => typeof k?.file === "string" && Array.isArray(k.rows) && typeof k.fields === "object") : [];
  } catch {
    return [];
  }
}

function keep(kept: readonly Kept[], storage?: Storage): void {
  writeSetting(KEY, kept.length === 0 ? null : JSON.stringify(kept.slice(0, MOST)), storage);
}

/** Keeps `choices` for the file `plan` read, in place of any kept before. Pasted text has no name to keep them by. */
export function remember(plan: ImportPlan, choices: Choices, storage?: Storage): void {
  if (plan.file === "") return;
  const name = lasting(plan.file);
  const others = all(storage).filter((k) => k.file !== name);
  const { rows, fields, roles } = choices;
  const mine: Kept = { file: name, rows: [...rows.values()], fields, ...(roles === undefined || plan.columns === null ? {} : { columns: { names: plan.columns.names, roles } }) };
  keep(isAny(choices) ? [mine, ...others] : others, storage);
}

/** The file came in whole: from now on its decks are where its cards are, wherever they are moved, so where they were sent is let go. */
export function cameIn(file: string, storage?: Storage): void {
  const name = lasting(file);
  const kept = all(storage).map((k) => {
    if (k.file !== name) return k;
    const rows = k.rows.map((r) => ({ ...r, row: { ...r.row } })).filter(({ row }) => {
      delete row.collection;
      return Object.keys(row).length > 0;
    });
    return { ...k, rows };
  });
  keep(kept.filter((k) => k.rows.length > 0 || Object.keys(k.fields).length > 0 || k.columns !== undefined), storage);
}

/** What was chosen last time for the file `plan` read, where it still fits; `null` for nothing. Where its cards are now is for the next plan to say (`asPlanned`). A package counts only when its cards are here. */
export function recall(plan: ImportPlan, here: readonly CollectionSummary[], storage?: Storage): Choices | null {
  if (plan.file === "" || (plan.columns === null && plan.again === null)) return null;
  const kept = all(storage).find((k) => k.file === lasting(plan.file));
  if (kept === undefined) return null;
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
