// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { readSort, sortDecks, writeSort, type Sortable, type SortKey } from "./sort";
import type { Totals } from "./totals";

const TOTALS: Totals = { dueCards: 0, due: 0, fresh: 0, started: 0, newCards: 0, newLeft: 0, reviewedToday: 0, total: 10, mastered: 0, learning: 0, unreviewed: 10, lastStudied: null, changed: 0, learnBy: null, nextDue: null };

function node(name: string, more: Partial<Totals>): Sortable {
  return { deck: { id: name, name } as DeckSummary, totals: { ...TOTALS, ...more } };
}

const names = (nodes: readonly Sortable[]) => nodes.map((n) => n.deck.name);
const both = (nodes: readonly Sortable[], key: SortKey) => [names(sortDecks(nodes, { key, way: "usual" })), names(sortDecks(nodes, { key, way: "reversed" }))];

test("cards_due_puts_the_most_first_or_the_fewest", () => {
  const nodes = [node("A", { dueCards: 2 }), node("B", { dueCards: 9 }), node("C", { dueCards: 5 })];
  expect(both(nodes, "due")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("new_cards_puts_the_most_offered_first_or_the_fewest", () => {
  const nodes = [node("A", { fresh: 2 }), node("B", { fresh: 20 }), node("C", { fresh: 5 })];
  expect(both(nodes, "new")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("decks_offering_as_many_new_cards_go_by_how_many_wait", () => {
  // The day's new cards are shared, so most decks can offer all of them.
  const nodes = [node("A", { fresh: 20, unreviewed: 20 }), node("B", { fresh: 20, unreviewed: 900 }), node("C", { fresh: 3, unreviewed: 3 })];
  expect(both(nodes, "new")).toEqual([
    ["B", "A", "C"],
    ["C", "A", "B"],
  ]);
});

test("cards_puts_the_biggest_deck_first_or_the_smallest", () => {
  const nodes = [node("A", { total: 3 }), node("B", { total: 30 }), node("C", { total: 12 })];
  expect(both(nodes, "cards")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("mastered_puts_the_least_mastered_share_first_or_the_most", () => {
  const nodes = [node("A", { total: 10, mastered: 9 }), node("B", { total: 100, mastered: 20 }), node("C", { total: 4, mastered: 2 })];
  expect(both(nodes, "mastered")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("last_studied_puts_the_newest_first_or_the_oldest", () => {
  const nodes = [node("A", { lastStudied: 100 }), node("B", { lastStudied: 300 }), node("C", { lastStudied: 200 })];
  expect(both(nodes, "studied")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("last_changed_puts_the_newest_first_or_the_oldest", () => {
  const nodes = [node("A", { changed: 100 }), node("B", { changed: 300 }), node("C", { changed: 200 })];
  expect(both(nodes, "changed")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("learn_by_puts_the_soonest_first_or_the_latest", () => {
  const nodes = [node("A", { learnBy: "2026-11-02" }), node("B", { learnBy: "2026-03-10" }), node("C", { learnBy: "2026-09-30" })];
  expect(both(nodes, "learnBy")).toEqual([
    ["B", "C", "A"],
    ["A", "C", "B"],
  ]);
});

test("name_goes_a_to_z_or_z_to_a_in_the_librarys_order", () => {
  // The core's key: case and accents dropped, then byte order, so "~" comes after letters.
  const nodes = [node("~Notes", {}), node("Étude", {}), node("anatomy", {}), node("Week 2", {})];
  expect(both(nodes, "name")).toEqual([
    ["anatomy", "Étude", "Week 2", "~Notes"],
    ["~Notes", "Week 2", "Étude", "anatomy"],
  ]);
});

test("decks_without_a_value_go_last_both_ways", () => {
  const nodes = [node("Empty", { total: 0 }), node("Half", { total: 10, mastered: 5 }), node("Nothing yet", {}), node("Some", { total: 10, mastered: 1 })];
  expect(both(nodes, "mastered")).toEqual([
    ["Nothing yet", "Some", "Half", "Empty"],
    ["Half", "Some", "Nothing yet", "Empty"],
  ]);
  const dated = [node("Undated", {}), node("Soon", { learnBy: "2026-01-01" }), node("Later", { learnBy: "2026-06-01" })];
  expect(both(dated, "learnBy")).toEqual([
    ["Soon", "Later", "Undated"],
    ["Later", "Soon", "Undated"],
  ]);
});

test("ties_go_by_name", () => {
  const nodes = [node("b", { dueCards: 1 }), node("A", { dueCards: 1 }), node("c", { dueCards: 4 })];
  expect(names(sortDecks(nodes, { key: "due", way: "usual" }))).toEqual(["c", "A", "b"]);
});

test("a_kept_choice_reads_back_and_anything_else_is_the_default", () => {
  expect(readSort(writeSort({ key: "learnBy", way: "reversed" }))).toEqual({ key: "learnBy", way: "reversed" });
  expect(readSort(writeSort({ key: "name", way: "usual" }))).toEqual({ key: "name", way: "usual" });
  expect(readSort(null)).toEqual({ key: "due", way: "usual" });
  expect(readSort("toString")).toEqual({ key: "due", way: "usual" });
  expect(readSort("")).toEqual({ key: "due", way: "usual" });
});
