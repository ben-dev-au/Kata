// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { buildTree, decksInside, findNode, sortTree } from "./tree";

const deck = (id: string, parent: string | null, more: Partial<DeckSummary> = {}): DeckSummary => ({
  id,
  name: id,
  collection: null,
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
  codeLanguage: "",
  assessments: [],
  nice: false,
  ...more,
});

const TODAY = "2026-12-14";

test("totals_add_up_through_every_level", () => {
  const tree = buildTree(
    [
      deck("uni", null, { dueCards: 1, due: 2, total: 4, mastered: 1, learning: 1, unreviewed: 2, changed: 5 }),
      deck("bio", "uni", { dueCards: 2, due: 3, total: 10, mastered: 4, learning: 3, unreviewed: 3, newCards: 2, lastStudied: 40, assessments: ["2027-03-01"] }),
      deck("week", "bio", { dueCards: 3, due: 3, total: 6, mastered: 1, learning: 2, unreviewed: 3, startedCards: 1, reviewedToday: 7, lastStudied: 90, changed: 70, assessments: ["2026-12-01", "2027-02-10"] }),
      deck("chem", "uni", { total: 2, mastered: 2, nextDue: 500 }),
    ],
    TODAY,
  );
  expect(tree.map((n) => n.deck.id)).toEqual(["uni"]);
  const [uni] = tree;
  expect(uni?.children.map((n) => n.deck.id)).toEqual(["bio", "chem"]);
  expect(uni?.totals).toMatchObject({ dueCards: 6, due: 8, fresh: 3, reviewedToday: 7, total: 22, mastered: 8, learning: 6, unreviewed: 8, lastStudied: 90, changed: 70, learnBy: "2027-02-10", nextDue: 500 });
  expect(uni?.children[0]?.totals).toMatchObject({ dueCards: 5, total: 16, learnBy: "2027-02-10" });
  expect(uni ? decksInside(uni) : 0).toBe(3);
});

test("a_deck_whose_parent_is_hidden_is_not_shown", () => {
  // "gone" is hidden, so the core left it out; what was inside it goes too.
  const tree = buildTree([deck("top", null), deck("inside", "gone", { dueCards: 9, total: 9 }), deck("deeper", "inside")], TODAY);
  expect(tree.map((n) => n.deck.id)).toEqual(["top"]);
  expect(findNode(tree, "inside")).toBeNull();
  expect(tree[0]?.totals.dueCards).toBe(0);
});

test("every_level_sorts_the_same_way", () => {
  const tree = buildTree([deck("a", null), deck("a2", "a", { dueCards: 1 }), deck("a1", "a", { dueCards: 5 }), deck("b", null, { dueCards: 2 })], TODAY);
  const sorted = sortTree(tree, { key: "due", way: "usual" });
  expect(sorted.map((n) => n.deck.id)).toEqual(["a", "b"]);
  expect(sorted[0]?.children.map((n) => n.deck.id)).toEqual(["a1", "a2"]);
  // The tree it was given is left as it was.
  expect(tree[0]?.children.map((n) => n.deck.id)).toEqual(["a2", "a1"]);
});

test("a_deck_is_found_with_its_path_from_the_top", () => {
  const tree = buildTree([deck("uni", null), deck("bio", "uni"), deck("week", "bio")], TODAY);
  expect(findNode(tree, "week")?.path.map((n) => n.deck.id)).toEqual(["uni", "bio", "week"]);
  expect(findNode(tree, "nope")).toBeNull();
});
