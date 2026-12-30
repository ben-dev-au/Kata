// SPDX-License-Identifier: AGPL-3.0-or-later
// What each press on the import's table sends the core: only what was set,
// with a row's choice taking the place of those inside it where it must.
import { expect, test } from "vitest";
import type { DeckRow, ImportPlan, PlanOptions } from "../core/api";
import { addTag, asPlanned, heldBy, EVERYTHING, namedCollections, NONE, oneForEach, set, setAbove, setOn, tick, tickTag, toOptions, type RowRef } from "./choices";

const deck = (...path: string[]): RowRef => ({ path, card: null });
const card = (key: string, ...path: string[]): RowRef => ({ path, card: key });

function decks(options: PlanOptions): Record<string, unknown> {
  return Object.fromEntries((options.decks ?? []).map(({ path, row }) => [path.join("/"), row]));
}

test("nothing chosen sends nothing", () => {
  expect(toOptions(NONE)).toEqual({ decks: [], cards: {}, fields: {}, types: {}, settled: {}, groups: [] });
});

test("a choice is sent for its own row, and going back sends nothing", () => {
  const typed = set(NONE, deck("Spanish"), "kind", "typed");
  const both = set(typed, card("anki:a", "Spanish", "Verbs"), "kind", "basic");
  expect(decks(toOptions(both))).toEqual({ Spanish: { kind: "typed" } });
  expect(toOptions(both).cards).toEqual({ "anki:a": { kind: "basic" } });
  expect(toOptions(set(typed, deck("Spanish"), "kind", undefined))).toEqual(toOptions(NONE));
});

test("a row follows the nearest one above with something set", () => {
  const all = set(NONE, EVERYTHING, "text", "plain");
  const some = set(all, deck("A"), "text", "markdown");
  expect(setAbove(some, card("k", "A", "B"), "text")).toEqual({ ref: deck("A"), value: "markdown" });
  expect(setAbove(some, deck("A"), "text")).toEqual({ ref: EVERYTHING, value: "plain" });
  expect(setAbove(some, EVERYTHING, "text")).toBeNull();
  expect(setAbove(some, deck("Ab"), "text")?.ref).toEqual(EVERYTHING);
});

test("leaving a deck out leaves out all in it, and one inside can come back alone", () => {
  const out = tick(tick(NONE, card("k", "A", "B"), false), deck("A"), false);
  expect(decks(toOptions(out))).toEqual({ A: { include: false } });
  expect(toOptions(out).cards).toEqual({});
  const back = tick(out, deck("A", "B"), true);
  expect(decks(toOptions(back))).toEqual({ A: { include: false }, "A/B": { include: true } });
  // Ticked again above, all of it follows.
  expect(toOptions(tick(back, deck("A"), true))).toEqual(toOptions(NONE));
});

test("ticking a deck keeps what else was set inside it", () => {
  const inside = tick(set(NONE, deck("A", "B"), "kind", "typed"), deck("A", "B"), false);
  expect(decks(toOptions(tick(inside, deck("A"), true)))).toEqual({ "A/B": { kind: "typed" } });
});

test("a tag added to a deck reaches every card in it, whatever was said inside", () => {
  const out = tickTag(NONE, card("k", "A"), "verb", false);
  const added = addTag(out, deck("A"), "verb");
  expect(decks(toOptions(added))).toEqual({ A: { tags: { verb: "add" } } });
  expect(toOptions(added).cards).toEqual({});
});

test("a tag left out above can be kept inside, and ticking above clears both", () => {
  const out = tickTag(NONE, deck("A"), "verb", false);
  const kept = tickTag(out, deck("A", "B"), "verb", true);
  expect(decks(toOptions(kept))).toEqual({ A: { tags: { verb: "out" } }, "A/B": { tags: { verb: "keep" } } });
  expect(toOptions(tickTag(kept, deck("A"), "verb", true))).toEqual(toOptions(NONE));
  // Kept already by the nearest row: nothing more to say further in.
  expect(setOn(tickTag(kept, deck("A", "B", "C"), "verb", true), deck("A", "B", "C"))).toEqual({});
});

test("a tag added on a row and then unticked is left out, and ticking an added one keeps it added", () => {
  const added = addTag(NONE, deck("A"), "mine");
  expect(setOn(tickTag(added, deck("A"), "mine", false), deck("A"))).toEqual({ tags: { mine: "out" } });
  const some = tickTag(added, deck("A", "B"), "mine", false);
  expect(decks(toOptions(tickTag(some, deck("A"), "mine", true)))).toEqual({ A: { tags: { mine: "add" } } });
});

test("one collection for each top deck joins one here by its name", () => {
  const rows = [[], ["A"], ["A", "B"], ["C"]].map((path) => ({ path }) as unknown as DeckRow);
  const each = oneForEach(NONE, rows, [{ id: "7", name: "C" }]);
  expect(decks(toOptions(each))).toEqual({ A: { collection: { name: "A" } }, C: { collection: { id: "7" } } });
  expect(namedCollections(set(each, deck("A", "B"), "collection", { name: "A" }).rows.values())).toEqual(["A"]);
});

test("a new collection is kept under the name it was given, but for the number told apart by", () => {
  const row = (path: string[], value: number) => ({ path, fresh: 1, collection: { value } }) as unknown as DeckRow;
  const chosen = set(set(NONE, EVERYTHING, "collection", { name: "Z" }), deck("A"), "collection", { name: "Study" });
  const plan = { rows: [row([], 0), row(["A"], 0)], collections: [{ id: null, name: "Study 2" }], cardsAt: [] } as unknown as ImportPlan;
  const now = asPlanned(chosen, plan);
  expect(setOn(now, EVERYTHING), "every deck goes elsewhere").toEqual({ collection: { name: "Z" } });
  expect(setOn(now, deck("A"))).toEqual({ collection: { name: "Study 2" } });
});

test("a card's choice is its own wherever the file has it", () => {
  const kept = set(NONE, card("anki:a", "Old"), "kind", "typed");
  const plan = { rows: [], collections: [], cardsAt: [{ key: "anki:a", path: ["New", "Verbs"] }] } as unknown as ImportPlan;
  const now = asPlanned(kept, plan);
  expect(setOn(now, card("anki:a", "New", "Verbs"))).toEqual({ kind: "typed" });
  expect(toOptions(now).cards).toEqual({ "anki:a": { kind: "typed" } });
  // Its new deck is above it: ticking that one off and on clears what the card said.
  const out = tick(tick(now, card("anki:a", "New", "Verbs"), false), deck("New"), true);
  expect(toOptions(out).cards).toEqual({ "anki:a": { kind: "typed" } });
  expect(toOptions(set(now, card("anki:a", "New", "Verbs"), "kind", undefined))).toEqual(toOptions(NONE));
});

test("a card with no row keeps its choice, until the file is one that lacks it", () => {
  const kept = set(tick(NONE, card("row:a", "Words"), false), deck("Words"), "kind", "typed");
  const plan = { rows: [], collections: [], cardsAt: [] } as unknown as ImportPlan;
  const now = asPlanned(kept, plan);
  expect(toOptions(now).cards).toEqual({ "row:a": { include: false } });
  expect([...heldBy(now, plan).rows.values()].map((r) => r.card)).toEqual([null]);
});

test("a tag named as something every object has is kept apart from it", () => {
  const deck: RowRef = { path: ["A"], card: null };
  const inner: RowRef = { path: ["A", "B"], card: null };
  for (const tag of ["constructor", "toString", "__proto__"]) {
    const out = tickTag(addTag(NONE, deck, "mine"), EVERYTHING, tag, false);
    expect(Object.entries(setOn(tickTag(out, inner, tag, true), inner).tags ?? {})).toEqual([[tag, "keep"]]);
  }
});
