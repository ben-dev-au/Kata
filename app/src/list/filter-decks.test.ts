// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import type { TreeNode } from "../home/tree";
import { filterDecks, filterDecksIn } from "./filter-decks";

const node = (name: string, children: TreeNode[] = []) => ({ deck: { id: name.toLowerCase(), name }, children, totals: {} }) as unknown as TreeNode;
const tree = node("Biology", [node("Plants"), node("Cells", [node("Membranes")])]);

test("every_deck_is_listed_by_name_with_those_inside_it_below", () => {
  expect(filterDecks([tree, node("Art")])).toEqual([
    { id: "art", name: "Art", depth: 0, takes: ["art"] },
    { id: "biology", name: "Biology", depth: 0, takes: expect.arrayContaining(["biology", "cells", "membranes", "plants"]) as string[] },
    { id: "cells", name: "Cells", depth: 1, takes: ["cells", "membranes"] },
    { id: "membranes", name: "Membranes", depth: 2, takes: ["membranes"] },
    { id: "plants", name: "Plants", depth: 1, takes: ["plants"] },
  ]);
});

test("a_deck_s_own_page_offers_its_own_cards_and_each_deck_inside", () => {
  expect(filterDecksIn(tree).map((d) => [d.name, d.takes])).toEqual([
    ["Biology only", ["biology"]],
    ["Cells", ["cells", "membranes"]],
    ["Membranes", ["membranes"]],
    ["Plants", ["plants"]],
  ]);
});

test("a_deck_with_none_inside_offers_nothing_to_choose", () => {
  expect(filterDecksIn(node("Alone"))).toEqual([]);
});
