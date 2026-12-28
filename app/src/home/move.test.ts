// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { moveTargets } from "./move";

const deck = (id: string, parent: string | null, collection: string | null, more: Partial<DeckSummary> = {}): DeckSummary => ({
  id,
  name: id,
  collection,
  parent,
  archived: false,
  hidden: false,
  lastStudied: null,
  changed: 0,
  nextDue: null,
  due: 0,
  dueCards: 0,
  new: 0,
  total: 0,
  mastered: 0,
  learning: 0,
  unreviewed: 0,
  reviewedToday: 0,
  newCards: 0,
  newLeft: 0,
  startedCards: 0,
  newTaken: 0,
  treeNewCards: 0,
  codeLanguage: "",
  assessments: [],
  nice: false,
  ...more,
});

const COLLECTIONS = [
  { id: "uni", name: "Uni" },
  { id: "work", name: "Work" },
];
const DECKS = [
  deck("Biology", null, "uni"),
  deck("Week 2", "Biology", "uni"),
  deck("Week 10", "Biology", "uni"),
  deck("Deep", "Week 2", "uni"),
  deck("Chemistry", null, "uni"),
  deck("Rust", null, "work"),
  deck("Loose", null, null),
];
const named = (id: string): DeckSummary => {
  const found = DECKS.find((d) => d.id === id);
  if (!found) throw new Error(id);
  return found;
};
const rows = (moving: string, query = "") => moveTargets([named(moving)], DECKS, COLLECTIONS, query).map((t) => `${"  ".repeat(t.depth)}${t.name}${t.tag ? ` (${t.tag})` : ""}`);

test("a_deck_can_go_anywhere_but_inside_itself", () => {
  expect(rows("Week 2")).toEqual([
    "Uni",
    "  Biology (Now here)",
    "    Week 2 (This deck)",
    "    Week 10",
    "  Chemistry",
    "Work",
    "  Rust",
    "Not in a collection",
    "  Loose",
  ]);
});

test("a_top_deck_is_now_here_at_its_collection_s_top", () => {
  expect(rows("Rust").filter((r) => r.includes("Now here"))).toEqual(["Work (Now here)"]);
  expect(rows("Loose").filter((r) => r.includes("Now here"))).toEqual(["Not in a collection (Now here)"]);
});

test("typing_finds_decks_by_name_with_where_they_are", () => {
  const found = moveTargets([named("Chemistry")], DECKS, COLLECTIONS, "  WEEK ");
  expect(found.map((t) => [t.name, t.path])).toEqual([
    ["Week 2", "Uni › Biology"],
    ["Week 10", "Uni › Biology"],
  ]);
  // Not the deck itself, nor what is inside it.
  expect(moveTargets([named("Biology")], DECKS, COLLECTIONS, "e").map((t) => t.name)).toEqual(["Chemistry", "Loose"]);
});

test("typing_finds_a_greek_deck_whichever_sigma_is_typed", () => {
  const decks = [...DECKS, deck("ΝΟΣΟΣ", null, null)];
  for (const typed of ["ΝΟΣ", "νοσος"]) expect(moveTargets([named("Rust")], decks, COLLECTIONS, typed).map((t) => t.name), typed).toEqual(["ΝΟΣΟΣ"]);
});

test("several_decks_go_anywhere_but_inside_one_of_them", () => {
  const several = (...moving: string[]) => moveTargets(moving.map(named), DECKS, COLLECTIONS, "").map((t) => `${"  ".repeat(t.depth)}${t.name}${t.tag ? ` (${t.tag})` : ""}`);
  expect(several("Biology", "Rust")).toEqual(["Uni", "  Biology (Moving)", "  Chemistry", "Work", "  Rust (Moving)", "Not in a collection", "  Loose"]);
  // Where some of them are is still somewhere to go; where all are isn't.
  expect(several("Biology", "Chemistry")[0]).toBe("Uni (Now here)");
  expect(several("Week 2", "Week 10")[1]).toBe("  Biology (Now here)");
});

test("now_here_is_where_the_decks_are_now_not_where_they_were", () => {
  const was = [named("Rust"), named("Loose")];
  const tagged = (decks: readonly DeckSummary[]) => moveTargets(was, decks, COLLECTIONS, "").filter((t) => t.tag === "Now here").map((t) => t.name);
  const others = DECKS.filter((d) => !was.includes(d));
  // Another device put both in one place.
  expect(tagged([...others, deck("Rust", null, "uni"), deck("Loose", null, "uni")])).toEqual(["Uni"]);
  expect(tagged([...others, deck("Rust", "Biology", "uni"), deck("Loose", "Biology", "uni")])).toEqual(["Biology"]);
  // One of them deleted leaves where the other is; with none left, nowhere is.
  expect(tagged([...others, deck("Rust", null, "work")])).toEqual(["Work"]);
  expect(tagged(others)).toEqual([]);
  // An archived deck isn't among those listed: it is where its page has it.
  const old = moveTargets([deck("Old", null, "work", { archived: true, hidden: true })], DECKS, COLLECTIONS, "");
  expect(old.filter((t) => t.tag === "Now here").map((t) => t.name)).toEqual(["Work"]);
});
