// SPDX-License-Identifier: AGPL-3.0-or-later
// Cards that lack something: how one is settled, alone or with every other
// of its type that lacks the same, and how that is taken back. A type's
// fields and kind are chosen here too: filling a side settles its cards.
import type { CardKind, CardRow, CheckGroup, DeckRow, FieldHeld, FieldSide, GroupChoice, ImportNote, ImportPlan, SettleChoice, SidesGiven, SkipWhy, SourceType, WithChoice } from "../core/api";
import { rowAt, rowId, setOn, tick, type Choices, type RowRef } from "./choices";

/** Cards of one type that lack the same. */
export type GroupRef = Pick<CheckGroup, "type" | "why">;

/** A card settled by itself, with what it lacks and the deck it's in. */
export interface SettledCard extends GroupRef {
  readonly path: readonly string[];
  readonly settle: SettleChoice;
  /** What each of its fields held then. */
  readonly held?: readonly FieldHeld[];
}

/** The side a card must be given to be kept; none for one kept as it is. */
export function sideOf(why: SkipWhy): "front" | "back" | null {
  return why === "imageOcclusion" ? null : why === "emptyFront" ? "front" : "back";
}

const isSame = (one: unknown, other: unknown) => JSON.stringify(one) === JSON.stringify(other);

const isOf = (group: GroupRef) => (other: GroupRef) => other.type === group.type && other.why === group.why;

/** Whether the deck at `path` is the one at `deck`, or inside it. */
const isInside = (path: readonly string[], deck: readonly string[]) => deck.every((name, i) => path[i] === name);

/** Whether `said` is said of the cards of the deck at `path`: not once that, or a deck around it, was ticked. */
const reaches = ({ except = [] }: GroupChoice, path: readonly string[]) => !except.some((deck) => isInside(path, deck));

/** The cards of the type of `group` that don't come in for want of their other side. */
export function waiting(plan: ImportPlan, group: GroupRef): number {
  const others = plan.checks.filter((g) => g.type === group.type && sideOf(g.why) !== null && sideOf(g.why) !== sideOf(group.why));
  return others.reduce((sum, g) => sum + g.cards - g.kept, 0);
}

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

/** What a card is kept with once `settle` is said of it too: a side given before stays given. */
function both(before: SettleChoice | undefined, settle: SettleChoice): SettleChoice {
  return typeof before === "object" && typeof settle === "object" ? { keep: { ...before.keep, ...settle.keep } } : settle;
}

/** What `before` gave of what the plan has it given: a side its file has since filled is the file's. */
function stillGiven(before: SettleChoice | undefined, given: SidesGiven | null): SettleChoice | undefined {
  if (typeof before !== "object") return before;
  return { keep: Object.fromEntries(Object.entries(before.keep).filter(([side, mine]) => isSame(given?.[side as keyof SidesGiven], mine))) };
}

/** The card at `path`, settled by itself when it lacked what `group` does and its fields held `held`; `given`, what the plan had `before` give it. */
function settledAs(path: readonly string[], group: GroupRef, before: SettledCard | undefined, settle: SettleChoice, { held, given }: Pick<CheckGroup["alone"][number], "held" | "given">): SettledCard {
  return { path, type: group.type, why: group.why, settle: both(stillGiven(before?.settle, given), settle), held };
}

/** The card `ref`, which lacks what `group` does, settled by itself; `note`, as the plan has it. */
export function settleOne(choices: Choices, ref: RowRef & { card: string }, group: GroupRef, settle: SettleChoice, note?: Pick<ImportNote, "fields" | "given">): Choices {
  // Left out by its box in the table, it is no longer said there.
  const ticked = setOn(choices, ref).include === false ? tick(choices, ref, true) : choices;
  const before = choices.settled.get(ref.card);
  if (note === undefined) return withCard(ticked, ref.card, { path: ref.path, type: group.type, why: group.why, settle: both(before?.settle, settle) });
  return withCard(ticked, ref.card, settledAs(ref.path, group, before, settle, { held: note.fields.map((field) => field.held), given: note.given }));
}

/** Whether `settle` names a field, by its place. */
export const isByPlace = (settle: SettleChoice): boolean => typeof settle === "object" && Object.values(settle.keep).some((given) => "field" in given);

/** Whether something chosen for its whole type may settle a card of `group` in the deck at `path`. */
function isCovered(choices: Choices, group: GroupRef, path: readonly string[]): boolean {
  return choices.groups.some((g) => isOf(group)(g) && reaches(g, path)) || choices.fields[group.type] !== undefined;
}

/** The card asked about again, whatever the rest of its type is settled as. */
export function askAgain(choices: Choices, ref: RowRef & { card: string }, group: GroupRef): Choices {
  return isCovered(choices, group, ref.path) ? settleOne(choices, ref, group, "asked") : withCard(settleOne(choices, ref, group, "asked"), ref.card, null);
}

/** The card `ref` asked again for the `side` it was given, by itself or with the others, while it waits for its other. */
export function askForSide(choices: Choices, ref: RowRef & { card: string }, type: string, side: "front" | "back"): Choices {
  const whys: readonly SkipWhy[] = side === "front" ? ["emptyFront"] : ["emptyBack", "noCloze"];
  const why = whys.find((why) => choices.groups.some((g) => isOf({ type, why })(g) && reaches(g, ref.path))) ?? whys[0] ?? "emptyFront";
  return askAgain(choices, ref, { type, why });
}

/** Every card of `group` settled that isn't yet, and no other. A field all of the type's cards lack a side for is that side's from now on. */
export function settleAll(choices: Choices, type: SourceType | undefined, group: GroupRef & Pick<CheckGroup, "alone">, settle: SettleChoice): Choices {
  const settled = new Map(choices.settled);
  const out = choices.groups.filter((g) => g.settle === "out" && isOf(group)(g));
  // Left out everywhere: in a deck ticked since, others are asked about too.
  const isLeft = out.some(({ except = [] }) => except.length === 0);
  // What is said of the others doesn't reach one settled by itself.
  for (const { key, path, ...now } of group.alone) {
    const card = settled.get(key);
    if (card === undefined) {
      // Given its other side since the others were left out: kept, it is so by itself.
      if (isLeft && settle !== "out") settled.set(key, settledAs(path, group, card, settle, now));
    } else if (card.settle === "asked" && !isCovered(choices, group, path)) settled.delete(key);
    else settled.set(key, settledAs(path, group, card, settle, now));
  }
  const rest = { ...choices, settled };
  // With the others left out, those were all there were.
  if (isLeft && settle !== "out") return rest;
  const side = sideOf(group.why);
  const chosen = typeof settle === "object" && side !== null ? settle.keep[side] : undefined;
  // The type's field would bring in those left out in other decks.
  if (out.length === 0 && type !== undefined && side !== null && type.lacks === side && chosen !== undefined && "field" in chosen) {
    return setField(rest, type, chosen.field, side);
  }
  return { ...rest, groups: [...rest.groups, { type: group.type, why: group.why, settle }] };
}

/** What settled the cards of `group` together, taken back: they are asked about again, and those settled by themselves stay so. */
export function undoAll(choices: Choices, type: SourceType | undefined, group: GroupRef): Choices {
  const rest = withoutAsked(withoutGroup(choices, group), group);
  const side = sideOf(group.why);
  if (type === undefined || side === null) return rest;
  // The side is filled by the fields that usually fill it, so no card that never lacked it does now.
  const now = sidesOf(rest, type);
  return type.fields.reduce((all, { usual }, at) => ((now[at] === side) !== (usual === side) ? setField(all, type, at, usual) : all), rest);
}

/** `now` with each entry that changed from `before` to `after` as it was. */
function entriesBack<K, V>(now: ReadonlyMap<K, V>, before: ReadonlyMap<K, V>, after: ReadonlyMap<K, V>): Map<K, V> {
  const back = new Map(now);
  for (const key of new Set([...before.keys(), ...after.keys()])) {
    const was = before.get(key);
    if (isSame(was, after.get(key))) continue;
    if (was === undefined) back.delete(key);
    else back.set(key, was);
  }
  return back;
}

/** The same for groups, each where it was among them: their order says what was settled when. */
function groupsBack(now: Choices["groups"], before: Choices["groups"], after: Choices["groups"]): GroupChoice[] {
  const of = (groups: Choices["groups"], group: GroupRef) => groups.filter(isOf(group));
  const isChanged = (group: GroupRef) => !isSame(of(before, group), of(after, group));
  const back = now.filter((g) => !isChanged(g));
  before.forEach((g, at) => {
    if (isChanged(g)) back.splice(at, 0, g);
  });
  return back;
}

const entries = <V>(record: Readonly<Record<string, V>>) => new Map(Object.entries(record));

/** Takes back what settling cards changed `before` to `after`; anything chosen since stays. */
export function takeBack(before: Choices, after: Choices): (now: Choices) => Choices {
  return (now) => ({
    ...now,
    settled: entriesBack(now.settled, before.settled, after.settled),
    rows: entriesBack(now.rows, before.rows, after.rows),
    fields: Object.fromEntries(entriesBack(entries(now.fields), entries(before.fields), entries(after.fields))),
    groups: groupsBack(now.groups, before.groups, after.groups),
  });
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

/** The type's cards all coming in as `kind`, or all left out; `null` for as the file has them. */
export function setTypeKind(choices: Choices, type: string, kind: CardKind | "out" | null): Choices {
  const now = choices.types[type] ?? {};
  if (kind === null) return { ...choices, types: Object.fromEntries(Object.entries(choices.types).filter(([id]) => id !== type)) };
  return { ...choices, types: { ...choices.types, [type]: kind === "out" ? { ...now, out: true } : { kind } } };
}

/** Brought in outright: a type left out gives way to a row that is ticked. */
function forced(choices: Choices, ref: RowRef): Choices {
  return { ...choices, rows: new Map(choices.rows).set(rowId(ref), { path: ref.path, card: ref.card, row: { ...setOn(choices, ref), include: true } }) };
}

/** Whether the deck of `row` itself has cards of `type`. */
const holdsType = (row: DeckRow, type: string) => (type === "" ? row.own > 0 : row.types.some(({ id, own }) => id === type && own > 0));

/** Whether the deck of `row`, or one inside it, has cards of `type`; those of text have none. */
const hasType = (row: DeckRow, type: string) => type === "" || row.types.some(({ id }) => id === type);

/** `choices` with none of `group` in the deck at `path` left out together; any kept together stay so, and any left out in another deck. */
function withoutOut(choices: Choices, plan: ImportPlan, group: GroupRef, path: readonly string[]): Choices {
  // By the types elsewhere, not by what is left out there: a deck unticked says nothing of that, and still is to keep it.
  const elsewhere = plan.rows.filter((row) => !isInside(row.path, path) && holdsType(row, group.type));
  const groups = choices.groups.flatMap((g) => {
    if (g.settle !== "out" || !isOf(group)(g) || !reaches(g, path)) return [g];
    return elsewhere.some((row) => reaches(g, row.path)) ? [{ ...g, except: [...(g.except ?? []).filter((deck) => !isInside(deck, path)), [...path]] }] : [];
  });
  return { ...choices, groups };
}

/** A deck's box pressed, or everything's. Ticked, no card inside stays left out by how it was settled: each is asked about again, or kept as its type's others are. */
export function tickDeck(choices: Choices, plan: ImportPlan, path: readonly string[], on: boolean): Choices {
  const ref: RowRef = { path, card: null };
  const ticked = tick(choices, ref, on);
  const row = rowAt(plan.rows, path);
  if (!on || row === undefined) return ticked;
  const hasTypeOut = plan.types.some((t) => t.out && hasType(row, t.id));
  const left = choices.groups.filter((g) => g.settle === "out" && hasType(row, g.type));
  const now = left.reduce((all, group) => withoutOut(all, plan, group, path), hasTypeOut ? forced(ticked, ref) : ticked);
  const isStillOut = (card: SettledCard) => now.groups.some((g) => g.type === card.type && g.settle === "out" && reaches(g, card.path));
  // One left out by itself isn't left out with those of another deck instead.
  const settled = [...now.settled].flatMap(([key, card]): [string, SettledCard][] => (card.settle !== "out" || !isInside(card.path, path) ? [[key, card]] : isStillOut(card) ? [[key, { ...card, settle: "asked" }]] : []));
  return { ...now, settled: new Map(settled) };
}

/** A card's box pressed. Ticked, one left out by how it was settled is asked about again. */
export function tickCard(choices: Choices, plan: ImportPlan, path: readonly string[], card: Pick<CardRow, "key" | "type" | "check">, on: boolean): Choices {
  const ref = { path, card: card.key };
  if (on && card.check?.stands === "left") return askAgain(choices, ref, { type: card.type, why: card.check.why });
  const ticked = tick(choices, ref, on);
  return on && plan.types.some((t) => t.out && t.id === card.type) ? forced(ticked, ref) : ticked;
}
