// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core organises decks as the core does: Browse over a tree,
// the Archived list, and how long Recently deleted keeps a delete.
import { afterEach, expect, test, vi } from "vitest";
import { todayHere } from "../nav/day";
import type { CardInput } from "./api";
import { FakeCore } from "./fake";
import { KEPT_DAYS } from "./api";
import { inheritedDates, recent, subtree } from "./fake-organise";
import { placeDecks } from "./fake-tree";

const EMPTY = { decks: 0, cards: 0 };
const ALL = { text: "", state: null, deck: null };

function basic(front: string): CardInput {
  return { kind: "basic", front, back: "b", extra: "", choices: [] };
}

afterEach(() => {
  vi.useRealTimers();
});

test("browse_in_a_parent_lists_its_sub_decks_cards_in_tree_order", async () => {
  const core = new FakeCore(EMPTY);
  const course = await core.createDeck("Course", null);
  const zoo = await core.createDeck("Zoo", null);
  const apples = await core.createDeck("apples", null);
  await core.moveDeck(zoo, course, null);
  await core.moveDeck(apples, course, null);
  await core.addCards(zoo, [basic("z")]);
  await core.addCards(course, [basic("c")]);
  await core.addCards(apples, [basic("a")]);
  await core.addCards(await core.createDeck("Elsewhere", null), [basic("e")]);
  const page = await core.browse({ ...ALL, deck: course }, null, 10);
  expect(page.rows.map((r) => r.front)).toEqual(["c", "a", "z"]);
  const first = await core.browse({ ...ALL, deck: course }, null, 2);
  expect(first.rows.map((r) => r.front)).toEqual(["c", "a"]);
  const rest = await core.browse({ ...ALL, deck: course }, first.next, 2);
  expect(rest.rows.map((r) => r.front)).toEqual(["z"]);
});

test("archived_lists_what_was_archived_and_how_much_it_holds", async () => {
  const core = new FakeCore(EMPTY);
  const course = await core.createDeck("Course", null);
  const topic = await core.createDeck("Topic", null);
  await core.moveDeck(topic, course, null);
  await core.addCards(topic, [basic("q")]);
  const uni = await core.createCollection("Uni");
  await core.createDeck("Maths", uni);
  expect(await core.archived()).toEqual([]);
  await core.setArchived("deck", course, true);
  await core.setArchived("collection", uni, true);
  expect((await core.archived()).map((a) => [a.name, a.decks, a.cards])).toEqual([
    ["Course", 2, 1],
    ["Uni", 1, 0],
  ]);
  expect((await core.decks(todayHere())).decks.map((d) => d.name)).toEqual([]);
});

test("a_delete_leaves_the_list_after_30_days", () => {
  const day = 86_400_000;
  const now = 100 * day;
  const binned = (at: number) => ({ what: { kind: "deck" as const, id: String(at) }, at, name: "D", decks: [], cards: [], members: [] });
  const listed = recent([binned(now - KEPT_DAYS * day), binned(now - KEPT_DAYS * day + 1), binned(now)], now);
  expect(listed.map((d) => d.at)).toEqual([now, now - KEPT_DAYS * day + 1]);
});

test("a_topic_takes_its_nearest_dated_parent_s_dates", () => {
  const deck = (id: string, parent: string | null) => ({ id: `00000000-0000-4000-8000-00000000000${id}`, name: id, collection: null, parent: parent === null ? null : `00000000-0000-4000-8000-00000000000${parent}`, archived: false, parentSet: 0 });
  const decks = [deck("1", null), deck("2", "1"), deck("3", "2")];
  const places = placeDecks(decks, new Set());
  const [course, topic, week] = decks.map((d) => d.id) as [string, string, string];
  const own = new Map<string, string[]>([
    [course, ["2026-06-01"]],
    [topic, []],
    [week, []],
  ]);
  expect(inheritedDates(own, places).get(week)).toEqual(["2026-06-01"]);
  own.set(topic, ["2026-03-01"]);
  expect(inheritedDates(own, places).get(week)).toEqual(["2026-03-01"]);
  expect(subtree(places, topic)).toEqual([topic, week]);
});
