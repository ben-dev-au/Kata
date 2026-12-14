// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { DeckSummary } from "../core/api";
import { buildTree, decksInside, findNode, sortTree, wholeDeck } from "./tree";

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
  // A deck alone in its tree: the core gives its own count.
  treeNewCards: more.newCards ?? 0,
  codeLanguage: "",
  assessments: [],
  nice: false,
  ...more,
});

const TODAY = "2026-12-14";

test("totals_add_up_through_every_level", () => {
  const tree = buildTree(
    [
      deck("uni", null, { dueCards: 1, due: 2, total: 4, mastered: 1, learning: 1, unreviewed: 2, changed: 5, treeNewCards: 2 }),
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

test("new_cards_through_a_stack_never_pass_the_days_slots", () => {
  // Twenty new a day, ten topics each offering twenty: studying the course gives twenty, not 200.
  const topics = Array.from({ length: 10 }, (_, i) => deck(`t${String(i)}`, "course", { newCards: 20, newLeft: 20, startedCards: i === 0 ? 3 : 0, unreviewed: 30, total: 30 }));
  const [course] = buildTree([deck("course", null, { newLeft: 20, treeNewCards: 20 }), ...topics], TODAY);
  // Cards begun today ask their new side without a slot.
  expect(course?.totals.fresh).toBe(23);
});

test("the_whole_deck_counts_everything_inside_for_studying_it", () => {
  const [course] = buildTree(
    [
      deck("course", null, { newLeft: 20, treeNewCards: 20 }),
      deck("bio", "course", { due: 6, dueCards: 5, new: 30, newCards: 15, newLeft: 20, treeNewCards: 20, total: 40, unreviewed: 30, learning: 5, mastered: 5, nextDue: null }),
      deck("chem", "bio", { due: 9, dueCards: 9, new: 10, newCards: 10, newLeft: 20, total: 20, unreviewed: 10, mastered: 10, startedCards: 2 }),
    ],
    TODAY,
  );
  if (!course) throw new Error("no course");
  const whole = wholeDeck(course);
  expect(whole.id).toBe("course");
  expect(whole.name).toBe("course");
  expect([whole.due, whole.dueCards, whole.new, whole.total, whole.unreviewed, whole.learning, whole.mastered]).toEqual([15, 14, 40, 60, 40, 5, 15]);
  // The day's slots are shared: 25 offered across the tree, 20 can begin.
  expect([whole.newCards, whole.startedCards]).toEqual([20, 2]);
});

test("a_stack_offers_the_new_cards_the_core_counts_for_its_tree", () => {
  // Two new a day. Alpha's first card is due as well as new, so it counts as
  // due; Beta offers two of its own, but studying Course begins only one.
  const [course] = buildTree(
    [
      deck("course", null, { newLeft: 2, treeNewCards: 1 }),
      deck("alpha", "course", { dueCards: 1, newLeft: 2 }),
      deck("beta", "course", { newCards: 2, newLeft: 2 }),
    ],
    TODAY,
  );
  if (!course) throw new Error("no course");
  expect(course.totals.fresh).toBe(1);
  expect(wholeDeck(course).newCards).toBe(1);
});
