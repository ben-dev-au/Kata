// SPDX-License-Identifier: AGPL-3.0-or-later
// Cards that lack something: how one is settled, alone or with every other
// of its type that lacks the same, and how that is taken back. A type's
// fields and kind are chosen here too: filling a side settles its cards.
import type { CardKind, CardRow, CheckGroup, FieldSide, ImportPlan, SettleChoice, SkipWhy, SourceType, WithChoice } from "../core/api";
import { rowAt, rowId, setOn, tick, type Choices, type RowRef } from "./choices";

/** Cards of one type that lack the same. */
export type GroupRef = Pick<CheckGroup, "type" | "why">;

/** A card settled by itself, with what it lacks and the deck it's in. */
export interface SettledCard extends GroupRef {
  readonly path: readonly string[];
  readonly settle: SettleChoice;
}

/** The side a card must be given to be kept; none for one kept as it is. */
export function sideOf(why: SkipWhy): "front" | "back" | null {
  return why === "imageOcclusion" ? null : why === "emptyFront" ? "front" : "back";
}

const isOf = (group: GroupRef) => (other: GroupRef) => other.type === group.type && other.why === group.why;

/** Kept, with `given` for the side it lacks. */
export function kept(why: SkipWhy, given: WithChoice | null): SettleChoice {
  const side = sideOf(why);
  return { keep: side === null || given === null ? {} : { [side]: given } };
}

function withCard(choices: Choices, key: string, card: SettledCard | null): Choices {
  const settled = new Map(choices.settled);
  if (card === null) settled.delete(key);
  else settled.set(key, card);
  return { ...choices, settled };
}

/** `choices` with the cards of `group` taken back out of it back in. */
function withoutAsked(choices: Choices, group: GroupRef): Choices {
  return { ...choices, settled: new Map([...choices.settled].filter(([, card]) => card.settle !== "asked" || !isOf(group)(card))) };
}

function withoutGroup(choices: Choices, group: GroupRef): Choices {
  return { ...choices, groups: choices.groups.filter((other) => !isOf(group)(other)) };
}

/** The card `ref`, which lacks what `group` does, settled by itself. */
export function settleOne(choices: Choices, ref: RowRef & { card: string }, group: GroupRef, settle: SettleChoice): Choices {
  // Left out by its box in the table, it is no longer said there.
  const ticked = setOn(choices, ref).include === false ? tick(choices, ref, true) : choices;
  return withCard(ticked, ref.card, { path: ref.path, type: group.type, why: group.why, settle });
}

/** Whether something chosen for its whole type may settle a card of `group`. */
function isCovered(choices: Choices, group: GroupRef): boolean {
  return choices.groups.some(isOf(group)) || choices.fields[group.type] !== undefined;
}

/** The card asked about again, whatever the rest of its type is settled as. */
export function askAgain(choices: Choices, ref: RowRef & { card: string }, group: GroupRef): Choices {
  return isCovered(choices, group) ? settleOne(choices, ref, group, "asked") : withCard(settleOne(choices, ref, group, "asked"), ref.card, null);
}

/** Every card of `group` settled that isn't yet. A field all of the type's cards lack a side for is that side's from now on. */
export function settleAll(choices: Choices, type: SourceType | undefined, group: GroupRef, settle: SettleChoice): Choices {
  const rest = withoutAsked(withoutGroup(choices, group), group);
  const side = sideOf(group.why);
  const given = typeof settle === "object" && side !== null ? settle.keep[side] : undefined;
  if (type !== undefined && side !== null && type.lacks === side && given !== undefined && "field" in given) {
    return setField(rest, type, given.field, side);
  }
  return { ...rest, groups: [...rest.groups, { type: group.type, why: group.why, settle }] };
}

/** What settled the cards of `group` together, taken back: they are asked about again. */
export function undoAll(choices: Choices, type: SourceType | undefined, group: GroupRef): Choices {
  const rest = withoutAsked(withoutGroup(choices, group), group);
  const side = sideOf(group.why);
  if (type === undefined || side === null) return rest;
  // A side none of its fields usually fill was filled by one chosen for it.
  const now = sidesOf(rest, type);
  return type.fields.reduce((all, { usual }, at) => (now[at] === side && usual !== side ? setField(all, type, at, usual) : all), rest);
}

/** What `now` says of how cards are settled, put back as `before` had it. */
export function asBefore(now: Choices, before: Choices): Choices {
  return { ...now, settled: before.settled, groups: before.groups, fields: before.fields, rows: before.rows };
}

function sidesOf(choices: Choices, type: SourceType): FieldSide[] {
  return [...(choices.fields[type.id] ?? type.fields.map((f) => f.usual))];
}

/** The type's field `at` going to `side`. */
export function setField(choices: Choices, type: SourceType, at: number, side: FieldSide): Choices {
  const sides = sidesOf(choices, type).map((now, i) => (i === at ? side : now));
  const others = Object.entries(choices.fields).filter(([id]) => id !== type.id);
  const isUsual = type.fields.every((f, i) => f.usual === sides[i]);
  return { ...choices, fields: Object.fromEntries(isUsual ? others : [...others, [type.id, sides]]) };
}

/** The type's field `at` ticked for `side`, or unticked: then it goes nowhere. */
export function toggleField(choices: Choices, type: SourceType, at: number, side: FieldSide): Choices {
  return setField(choices, type, at, sidesOf(choices, type)[at] === side ? "out" : side);
}

/** The type's cards all coming in as `kind`, or all left out. */
export function setTypeKind(choices: Choices, type: string, kind: CardKind | "out"): Choices {
  const now = choices.types[type] ?? {};
  return { ...choices, types: { ...choices.types, [type]: kind === "out" ? { ...now, out: true } : { kind } } };
}

/** Brought in outright: a type left out gives way to a row that is ticked. */
function forced(choices: Choices, ref: RowRef): Choices {
  return { ...choices, rows: new Map(choices.rows).set(rowId(ref), { path: ref.path, card: ref.card, row: { ...setOn(choices, ref), include: true } }) };
}

/** A deck's box pressed, or everything's. Ticked, no card inside stays left out by how it was settled: each is asked about again. */
export function tickDeck(choices: Choices, plan: ImportPlan, path: readonly string[], on: boolean): Choices {
  const ref: RowRef = { path, card: null };
  const ticked = tick(choices, ref, on);
  if (!on) return ticked;
  const row = rowAt(plan.rows, path);
  const hasTypeOut = plan.types.some((t) => t.out && row?.types.some(({ id }) => id === t.id));
  const isInside = (deck: readonly string[]) => path.every((name, i) => deck[i] === name);
  const settled = new Map([...ticked.settled].filter(([, card]) => card.settle !== "out" || !isInside(card.path)));
  return (row?.left ?? []).reduce(withoutGroup, { ...(hasTypeOut ? forced(ticked, ref) : ticked), settled });
}

/** A card's box pressed. Ticked, one left out by how it was settled is asked about again. */
export function tickCard(choices: Choices, plan: ImportPlan, path: readonly string[], card: Pick<CardRow, "key" | "type" | "check">, on: boolean): Choices {
  const ref = { path, card: card.key };
  if (on && card.check?.stands === "left") return askAgain(choices, ref, { type: card.type, why: card.check.why });
  const ticked = tick(choices, ref, on);
  return on && plan.types.some((t) => t.out && t.id === card.type) ? forced(ticked, ref) : ticked;
}
