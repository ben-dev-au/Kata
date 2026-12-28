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
const ALL = { text: "", deck: null };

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
  await core.moveDecks([zoo], course, null);
  await core.moveDecks([apples], course, null);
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

test("browse_pages_through_decks_that_share_a_tree_key", async () => {
  // Deep enough that two decks side by side share a tree-order key.
  const core = new FakeCore(EMPTY);
  let parent: string | null = null;
  for (let level = 0; level < 14; level += 1) {
    const deck: string = await core.createDeck(`${String(level).padStart(2, "0")}${"n".repeat(62)}`, null);
    if (parent !== null) await core.moveDecks([deck], parent, null);
    parent = deck;
  }
  const first = await core.createDeck("x", null);
  const second = await core.createDeck("y", null);
  await core.moveDecks([first], parent, null);
  await core.moveDecks([second], parent, null);
  // The second deck's cards are made first, so their ids sort before the first's.
  await core.addCards(second, [basic("y1"), basic("y2")]);
  await core.addCards(first, [basic("x1"), basic("x2")]);
  const seen: string[] = [];
  let after: string | null = null;
  do {
    const page = await core.browse(ALL, after, 1);
    seen.push(...page.rows.map((r) => r.front));
    after = page.next;
  } while (after !== null);
  expect([...seen].sort()).toEqual(["x1", "x2", "y1", "y2"]);
});

test("archived_lists_what_was_archived_and_how_much_it_holds", async () => {
  const core = new FakeCore(EMPTY);
  const course = await core.createDeck("Course", null);
  const topic = await core.createDeck("Topic", null);
  await core.moveDecks([topic], course, null);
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
  const listed = recent([binned(now - KEPT_DAYS * day), binned(now - KEPT_DAYS * day + 1), binned(now)], now, () => null);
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

const kind = (p: Promise<unknown>) => p.then(() => "saved", (e: { detail?: { kind?: string } }) => e.detail?.kind);
const MISSING = "01938a6d-0000-7000-8000-0000000000ff";

async function summaryOf(core: FakeCore, deck: string) {
  return (await core.decks(todayHere())).decks.find((d) => d.id === deck);
}

test("a_new_empty_deck_was_changed_when_made", async () => {
  const core = new FakeCore(EMPTY);
  const before = Date.now();
  const deck = await core.createDeck("New", null);
  expect((await summaryOf(core, deck))?.changed).toBeGreaterThanOrEqual(before);
});

test("a_move_to_a_missing_collection_changes_nothing", async () => {
  const core = new FakeCore(EMPTY);
  const course = await core.createDeck("Course", null);
  const topic = await core.createDeck("Topic", null);
  await core.moveDecks([topic], course, null);
  expect(await kind(core.moveDecks([topic], null, MISSING))).toBe("gone");
  expect((await summaryOf(core, topic))?.parent).toBe(course);
});

test("a_deck_inside_one_in_no_collection_is_in_none", async () => {
  const core = new FakeCore(EMPTY);
  const uni = await core.createCollection("Uni");
  const course = await core.createDeck("Course", null);
  const topic = await core.createDeck("Topic", uni);
  await core.moveDecks([topic], course, null);
  expect((await summaryOf(core, topic))?.collection).toBe(null);
});

test("restoring_a_collection_keeps_a_later_move_out_of_it", async () => {
  const core = new FakeCore(EMPTY);
  const uni = await core.createCollection("Uni");
  const work = await core.createCollection("Work");
  const deck = await core.createDeck("Course", uni);
  await core.deleteCollection(uni, true);
  await core.moveDecks([deck], null, work);
  await core.moveDecks([deck], null, null);
  await core.restoreDeleted({ kind: "collection", id: uni });
  expect((await summaryOf(core, deck))?.collection).toBe(null);
});

test("restoring_a_card_whose_deck_was_deleted_after_it_brings_the_deck_back", async () => {
  const core = new FakeCore(EMPTY);
  const deck = await core.createDeck("Course", null);
  const [card = ""] = await core.addCards(deck, [basic("q")]);
  core.deleteCard(card);
  await core.deleteDecks([deck]);
  await core.restoreDeleted({ kind: "card", id: card });
  expect(await core.card(card)).not.toBe(null);
  expect((await summaryOf(core, deck))?.total).toBe(1);
});

test("an_answer_undone_while_its_deck_is_deleted_stays_undone_on_restore", async () => {
  const core = new FakeCore(EMPTY);
  const deck = await core.createDeck("Course", null);
  const [card = ""] = await core.addCards(deck, [basic("q")]);
  const { ticket } = await core.review({ card, key: "front" }, "good", "flip", 1_000);
  await core.deleteDecks([deck]);
  await core.retract(ticket);
  await core.settleWrites();
  await core.restoreDeleted({ kind: "deck", id: deck });
  expect((await core.card(card))?.state).toBe("new");
});

test("undoing_the_answer_to_a_box_since_removed_never_brings_it_back", async () => {
  const core = new FakeCore(EMPTY);
  const deck = await core.createDeck("Cells", null);
  const box = (n: number) => `{{c${String(n)}::image-occlusion:rect:left=.${String(n)}:top=.2:width=.1:height=.1}}`;
  const front = (...boxes: string[]) => `![](media/a.png)\n${boxes.join("\n")}`;
  const [card = ""] = await core.addCards(deck, [{ ...basic(front(box(1), box(2))), kind: "picture" }]);
  const { ticket } = await core.review({ card, key: "c2" }, "good", "flip", 1_000);
  const open = await core.cardForEdit(card);
  await core.editCard(card, open?.seen ?? "", { front: front(box(1)) });
  expect((await core.cardForEdit(card))?.studied).toEqual(["c2"]);
  await core.retract(ticket);
  await core.settleWrites();
  expect((await core.cardForEdit(card))?.studied).toEqual([]);
  expect((await core.today(todayHere())).offered).toEqual([{ card, key: "c1" }]);
});

test("changing_a_decks_code_language_counts_as_a_change", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(1_800_000_000_000);
  const core = new FakeCore(EMPTY);
  const deck = await core.createDeck("Course", null);
  vi.setSystemTime(1_800_000_060_000);
  await core.setDeckLanguage(deck, "rust");
  expect((await summaryOf(core, deck))?.changed).toBe(1_800_000_060_000);
  vi.setSystemTime(1_800_000_120_000);
  await core.setDeckLanguage(deck, "rust");
  expect((await summaryOf(core, deck))?.changed, "the same language is no change").toBe(1_800_000_060_000);
});
