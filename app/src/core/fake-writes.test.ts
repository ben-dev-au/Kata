// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up library's write queue keeps the order things were queued in,
// holds what it was given as it was given, and writes everything queued,
// as the core's queue does (crates/kata-app/tests/writes.rs).
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { EDIT_DELAY_MS, type CardInput } from "./api";
import { FakeCore } from "./fake";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

async function withCards(count: number): Promise<{ core: FakeCore; cards: string[] }> {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Capitals", null);
  const cards = Array.from({ length: count }, (_, i) => core.addCard(deck, "basic", `Country ${String(i)}`, `City ${String(i)}`));
  return { core, cards };
}

async function seenOf(core: FakeCore, card: string): Promise<string> {
  const read = await core.cardForEdit(card);
  if (!read) throw new Error("no card");
  return read.seen;
}

test("an edit queued after an answer is written after it", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, seen, { front: "France", back: "Paris" });
  await core.review({ card, key: "front" }, "good", "flip", 4_000);
  // Made a cloze while the first edit still waits: the front prompt goes,
  // but only after the answer to it, as queued.
  await core.editCardLater(card, seen, { kind: "cloze", front: "{{c1::France}}" });
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 3);
  expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
  expect(core.answersWritten).toEqual([`${card}/front:good`]);
  expect((await core.flushEdit(card))?.outcome.kind).toBe("saved");
  expect(core.stored(card)).toMatchObject({ front: "{{c1::France}}", back: "Paris" });
});

test("an edit from an older read is not written with a newer stamp", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const old = await seenOf(core, card);
  const first = await core.editCard(card, old, { front: "Elsewhere" });
  if (first.kind !== "saved") throw new Error("the first edit saves");
  // A window that read the change edits from it; one that read before it
  // edits too, while the first still waits.
  await core.editCardLater(card, first.seen, { front: "Mine" });
  await core.editCardLater(card, old, { front: "Stale" });
  const settled = core.flushEdit(card);
  await vi.advanceTimersByTimeAsync(0);
  expect((await settled)?.outcome.kind).toBe("changedElsewhere");
  expect(core.stored(card)?.front).toBe("Mine");
});

test("what is queued is kept as it was given, whatever the caller changes later", async () => {
  const { core, cards } = await withCards(2);
  const [a = "", b = ""] = cards;
  const seen = await seenOf(core, b);
  core.slowWrites(100);
  const prompt = { card: a, key: "front" };
  await core.review(prompt, "good", "flip", 4_000);
  prompt.card = b;
  const choices = ["Lyon", "Nice"];
  const edit = { back: "One", choices };
  await core.editCardLater(b, seen, edit);
  edit.back = "Two";
  choices.push("Marseille");
  const settled = core.flushEdit(b);
  await vi.advanceTimersByTimeAsync(1_000);
  await settled;
  expect(core.answersWritten).toEqual([`${a}/front:good`]);
  expect(core.stored(b)).toMatchObject({ back: "One", choices: ["Lyon", "Nice"] });
});

test("answers queued together are all written", async () => {
  const { core, cards } = await withCards(2);
  const [a = "", b = ""] = cards;
  await Promise.all([core.review({ card: a, key: "front" }, "good", "flip", 4_000), core.review({ card: b, key: "front" }, "easy", "flip", 4_000)]);
  await vi.advanceTimersByTimeAsync(0);
  expect(core.answersWritten).toEqual([`${a}/front:good`, `${b}/front:easy`]);
});

test("a direct write waits for a failed answer before it, and is refused while it still fails", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const deck = core.stored(card)?.deck ?? "";
  core.failWrites(true);
  await core.review({ card, key: "front" }, "good", "flip", 4_000);
  expect((await core.settleWrites()).failed).not.toBeNull();
  const input: CardInput = { kind: "basic", front: "Spain", back: "Madrid", extra: "", choices: [] };
  await expect(core.addCards(deck, [input])).rejects.toMatchObject({ detail: { kind: "failed" } });
  expect(core.answersWritten).toEqual([]);
  core.failWrites(false);
  // Adding a card follows the answer queued before it, which is written
  // first now the library is free again.
  const [added = ""] = await core.addCards(deck, [input]);
  expect(core.answersWritten).toEqual([`${card}/front:good`]);
  expect(core.stored(added)?.front).toBe("Spain");
  expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
});

test("discarding a failed edit lets the answer behind it write", async () => {
  const { core, cards } = await withCards(2);
  const [a = "", b = ""] = cards;
  const seen = await seenOf(core, a);
  core.failWrites(true);
  const mine = await core.editCardLater(a, seen, { front: "Mine" });
  await expect(core.flushEdit(a)).rejects.toMatchObject({ detail: { kind: "failed" } });
  await core.review({ card: b, key: "front" }, "good", "flip", 4_000);
  core.failWrites(false);
  // The failed head goes, and the answer behind it is written with no retry.
  await core.discardEdit(a, [mine]);
  await vi.advanceTimersByTimeAsync(0);
  expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
  expect(core.answersWritten).toEqual([`${b}/front:good`]);
  expect(await core.settleEdit(b)).toBeNull();
  expect(core.stored(a)?.front).toBe("Country 0");
});

test("an edit written before a later failure settles as written", async () => {
  const { core, cards } = await withCards(2);
  const [a = "", b = ""] = cards;
  const mine = await core.editCardLater(a, await seenOf(core, a), { front: "Mine" });
  const written = core.flushEdit(a);
  await vi.advanceTimersByTimeAsync(0);
  expect((await written)?.outcome.kind).toBe("saved");
  // An answer queued after it fails before the edit's page asks again.
  core.failWrites(true);
  await core.review({ card: b, key: "front" }, "good", "flip", 4_000);
  expect((await core.settleWrites()).failed).not.toBeNull();
  expect(await core.settleEdit(a)).toMatchObject({ edit: mine, outcome: { kind: "saved" } });
  // The card's own edit held behind the failure still reports it.
  await core.editCardLater(a, await seenOf(core, a), { front: "Again" });
  await expect(core.settleEdit(a)).rejects.toMatchObject({ detail: { kind: "failed" } });
});

test("discarding keeps another window's edits of the card", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const first = await seenOf(core, card);
  await core.editCardLater(card, first, { back: "One" });
  const saved = await core.flushEdit(card);
  if (saved?.outcome.kind !== "saved") throw new Error("the first edit saves");
  // A window opened before that save edits the card; this one edits it
  // again, then leaves without saving.
  const theirs = await core.editCardLater(card, first, { front: "Theirs" });
  const mine = await core.editCardLater(card, saved.outcome.seen, { back: "Two" });
  await core.discardEdit(card, [mine]);
  const settled = core.flushEdit(card);
  await vi.advanceTimersByTimeAsync(0);
  expect(await settled).toMatchObject({ edit: theirs, outcome: { kind: "saved" } });
  expect(core.stored(card)).toMatchObject({ front: "Theirs", back: "One" });
});
