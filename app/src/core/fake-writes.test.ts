// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up library's write queue keeps the order things were queued in,
// holds what it was given as it was given, and writes everything queued,
// as the core's queue does (crates/kata-app/tests/writes.rs).
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { CoreError, EDIT_DELAY_MS, type CardInput, type EditOutcome, type OpeningNotice, type SettledEdit } from "./api";
import { FakeCore, type DeckSpec } from "./fake";
import { FakeWrites, type KeptWrite } from "./fake-writes";
import { todayHere } from "../nav/day";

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

/** Two editor pages' labels. */
const A = "editor-a";
const B = "editor-b";

/** What came of an edit written; it fails the test if the edit was refused. */
function outcomeOf(settled: SettledEdit | null): EditOutcome | null {
  if (settled === null) return null;
  if ("refused" in settled) throw new Error(`refused: ${settled.refused.kind}`);
  return settled.outcome;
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
  await core.editCardLater(card, A, seen, { front: "France", back: "Paris" });
  await core.review({ card, key: "front" }, "good", "flip", 4_000);
  // Made a cloze while the first edit still waits: the front prompt goes,
  // but only after the answer to it, as queued.
  await core.editCardLater(card, A, seen, { kind: "cloze", front: "{{c1::France}}" });
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 3);
  expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
  expect(core.answersWritten).toEqual([`${card}/front:good`]);
  expect(outcomeOf(await core.flushEdit(card, A))?.kind).toBe("saved");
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
  await core.editCardLater(card, A, first.seen, { front: "Mine" });
  await core.editCardLater(card, A, old, { front: "Stale" });
  const settled = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await settled)?.kind).toBe("changedElsewhere");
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
  await core.editCardLater(b, A, seen, edit);
  edit.back = "Two";
  choices.push("Marseille");
  const settled = core.flushEdit(b, A);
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
  await core.editCardLater(a, A, seen, { front: "Mine" });
  await expect(core.flushEdit(a, A)).rejects.toMatchObject({ detail: { kind: "failed" } });
  await core.review({ card: b, key: "front" }, "good", "flip", 4_000);
  core.failWrites(false);
  // The failed head goes, and the answer behind it is written with no retry.
  await core.discardEdit(a, A);
  await vi.advanceTimersByTimeAsync(0);
  expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
  expect(core.answersWritten).toEqual([`${b}/front:good`]);
  expect(await core.settleEdit(b, A)).toBeNull();
  expect(core.stored(a)?.front).toBe("Country 0");
});

test("an edit written before a later failure settles as written", async () => {
  const { core, cards } = await withCards(2);
  const [a = "", b = ""] = cards;
  const mine = await core.editCardLater(a, A, await seenOf(core, a), { front: "Mine" });
  const written = core.flushEdit(a, A);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await written)?.kind).toBe("saved");
  // An answer queued after it fails before the edit's page asks again.
  core.failWrites(true);
  await core.review({ card: b, key: "front" }, "good", "flip", 4_000);
  expect((await core.settleWrites()).failed).not.toBeNull();
  expect(await core.settleEdit(a, A)).toMatchObject({ edit: mine, outcome: { kind: "saved" } });
  // The card's own edit held behind the failure still reports it. Its
  // editor is open already: no card opens while an answer can't be saved.
  await core.editCardLater(a, A, core.stored(a)?.seen ?? "", { front: "Again" });
  await expect(core.settleEdit(a, A)).rejects.toMatchObject({ detail: { kind: "failed" } });
});

test("discarding keeps another window's edits of the card", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const first = await seenOf(core, card);
  await core.editCardLater(card, A, first, { back: "One" });
  const saved = await core.flushEdit(card, A);
  const savedOutcome = outcomeOf(saved);
  if (savedOutcome?.kind !== "saved") throw new Error("the first edit saves");
  // A window opened before that save edits the card; this one edits it
  // again, then leaves without saving.
  const theirs = await core.editCardLater(card, B, first, { front: "Theirs" });
  await core.editCardLater(card, A, savedOutcome.seen, { back: "Two" });
  await core.discardEdit(card, A);
  const settled = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(await settled).toMatchObject({ edit: theirs, outcome: { kind: "saved" } });
  expect(core.stored(card)).toMatchObject({ front: "Theirs", back: "One" });
});

/** A deck made and deleted: moving a card into it is refused when written. */
async function deletedDeck(core: FakeCore): Promise<string> {
  const deck = await core.createDeck("Old", null);
  core.deleteDeck(deck);
  return deck;
}

test("two editors on one card each keep their own fields", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  // Two editors open on the card from the same read, each changing its own field.
  await core.editCardLater(card, A, seen, { back: "Mine" });
  await core.editCardLater(card, B, seen, { front: "Theirs" });
  const mine = core.flushEdit(card, A);
  const theirs = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await mine)?.kind).toBe("saved");
  expect(outcomeOf(await theirs)?.kind).toBe("saved");
  expect(core.stored(card)).toMatchObject({ front: "Theirs", back: "Mine" });
});

test("two editors changing one field from one read never lose either", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { front: "Mine" });
  await core.editCardLater(card, B, seen, { front: "Theirs" });
  const mine = core.flushEdit(card, A);
  const theirs = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await mine)?.kind).toBe("saved");
  // B read the card before A's save, and changes the same field: B hears of A's change, which stands.
  expect(outcomeOf(await theirs)).toMatchObject({ kind: "changedElsewhere", card: { front: "Mine" } });
  expect(core.stored(card)?.front).toBe("Mine");
});

test("an editor keeps its own later edits past another editor's other field", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { front: "Fran" });
  const first = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  await first;
  await core.editCardLater(card, B, seen, { back: "Paris" });
  const other = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  await other;
  // A hadn't heard of its own save, and goes on typing in the same field.
  await core.editCardLater(card, A, seen, { front: "France" });
  const later = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await later)?.kind).toBe("saved");
  expect(core.stored(card)).toMatchObject({ front: "France", back: "Paris" });
});

test("an editor's own save never hands it another editor's change", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { front: "A front" });
  const first = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  await first;
  await core.editCardLater(card, B, seen, { back: "B back" });
  const other = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  const saved = outcomeOf(await other);
  if (saved?.kind !== "saved") throw new Error(`not saved: ${String(saved?.kind)}`);
  // B heard of its own save, never of A's: its front edit meets A's.
  await core.editCardLater(card, B, saved.seen, { front: "B front" });
  const later = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await later)?.kind).toBe("changedElsewhere");
  expect(core.stored(card)).toMatchObject({ front: "A front", back: "B back" });
});

test("another editor's change of kind meets an edit of the text", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { kind: "reversed" });
  const first = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  await first;
  await core.editCardLater(card, B, seen, { front: "B front" });
  const later = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await later)).toMatchObject({ kind: "changedElsewhere", card: { kind: "reversed", front: "Country 0" } });
});

test("a kept edit never goes on from another editor's change of kind when replayed", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const seen = await seenOf(first, a);
  first.failWrites(true);
  await first.editCardLater(a, A, seen, { kind: "reversed" });
  await first.editCardLater(a, B, seen, { front: "B front" });
  await first.requestQuit();
  await first.quitAnyway();
  const next = new FakeCore({ specs, unsaved: first.kept ?? [] });
  expect(next.stored(a)?.kind).toBe("reversed");
  expect(next.stored(a)?.front).not.toBe("B front");
  expect(await next.openingNotices()).toMatchObject([{ kind: "editNotApplied", why: "changedElsewhere" }]);
});

test("an editor writes on from its own save after another editor's edit is refused", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { front: "Fran" });
  const first = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  await first;
  await core.editCardLater(card, B, seen, { front: "Theirs" });
  const theirs = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await theirs)?.kind).toBe("changedElsewhere");
  // Nothing but A's own save changed the card: A writes on from it.
  await core.editCardLater(card, A, seen, { front: "France" });
  const later = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await later)?.kind).toBe("saved");
  expect(core.stored(card)?.front).toBe("France");
});

test("an editor's edit kept after another editor's refusal is kept from its own save", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const seen = await seenOf(first, a);
  await first.editCardLater(a, A, seen, { front: "Fran" });
  const saved = first.flushEdit(a, A);
  await vi.advanceTimersByTimeAsync(0);
  await saved;
  await first.editCardLater(a, B, seen, { front: "Theirs" });
  const theirs = first.flushEdit(a, B);
  await vi.advanceTimersByTimeAsync(0);
  await theirs;
  const now = await seenOf(first, a);
  first.failWrites(true);
  await first.editCardLater(a, A, seen, { front: "France" });
  await first.requestQuit();
  await first.quitAnyway();
  // Kept from A's own save, which only A's own write changed since.
  expect(first.kept).toMatchObject([{ kind: "edit", card: a, seen: now, editor: A }]);
});

test("two editors' edits kept from one read never overwrite each other when replayed", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const seen = await seenOf(first, a);
  first.failWrites(true);
  await first.editCardLater(a, A, seen, { front: "Mine" });
  await first.editCardLater(a, B, seen, { front: "Theirs" });
  await first.requestQuit();
  await first.quitAnyway();
  // A's edit is written first; B's, from the same read and the same field, meets it as a change made since.
  const next = new FakeCore({ specs, unsaved: first.kept ?? [] });
  expect(next.stored(a)?.front).toBe("Mine");
  expect(await next.openingNotices()).toEqual([{ kind: "editNotApplied", front: "Mine", why: "changedElsewhere", keptIn: "unsaved-writes.not-applied.json" }]);
});

test("each editor settles only its own edits", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  const mine = await core.editCardLater(card, A, seen, { back: "Mine" });
  const theirs = await core.editCardLater(card, B, seen, { front: "Theirs" });
  const settledA = core.settleEdit(card, A);
  const settledB = core.settleEdit(card, B);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  expect((await settledA)?.edit).toBe(mine);
  expect((await settledB)?.edit).toBe(theirs);
  // An editor that queued nothing hears of nothing.
  expect(await core.settleEdit(card, "editor-c")).toBeNull();
});

test("a refused edit names itself and never reaches another editor", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  const refused = await core.editCardLater(card, A, seen, { deck: await deletedDeck(core), front: "Which?" });
  const theirs = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  // A later editor of the card never hears that old refusal: not before
  // it edits, nor after.
  expect(await core.settleEdit(card, B)).toBeNull();
  const later = await core.editCardLater(card, B, seen, { back: "Later" });
  const written = core.flushEdit(card, B);
  await vi.advanceTimersByTimeAsync(0);
  expect(await written).toMatchObject({ edit: later, outcome: { kind: "saved" } });
  // The refused editor hears which of its edits was refused, and why.
  expect(await theirs).toEqual({ edit: refused, refused: { kind: "gone" } });
});

test("discarding drops only that editor's edits", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { back: "Kept" });
  await core.editCardLater(card, B, seen, { front: "Dropped" });
  // B leaves without saving: A's edit, from the same read, is still written.
  await core.discardEdit(card, B);
  const settled = core.flushEdit(card, A);
  await vi.advanceTimersByTimeAsync(0);
  expect(outcomeOf(await settled)?.kind).toBe("saved");
  expect(core.stored(card)).toMatchObject({ front: "Country 0", back: "Kept" });
  expect(await core.settleEdit(card, B)).toBeNull();
});

test("quitting anyway keeps what is left; the next made-up library writes it first, in order", async () => {
  // Made-up libraries drawn alike have the same cards, as one library opened twice.
  const specs = [{ name: "Capitals", collection: null, cards: 2, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs });
  const [a = "", b = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 2)).rows.map((r) => r.id);
  const seen = await seenOf(core, a);
  core.failWrites(true);
  const queued = await core.review({ card: b, key: "front" }, "again", "flip", 1_000);
  await core.editCardLater(a, A, seen, { front: "La France" });
  await core.review({ card: a, key: "front" }, "good", "flip", 1_000);
  await core.retract(queued.ticket);
  await core.requestQuit();
  expect(await core.quitHeld()).toEqual({ answers: 2, edits: 1, undos: 1 });
  await core.quitAnyway();
  expect(core.gone).toBe(true);
  // Nothing more is queued once quitting.
  await expect(core.review({ card: a, key: "front" }, "hard", "flip", 1_000)).rejects.toMatchObject({ detail: { kind: "failed" } });
  expect(core.kept?.map((w) => w.kind)).toEqual(["review", "edit", "review", "retract"]);
  // It has no files: what was kept is handed to the next one, which writes it before anything is read.
  const next = new FakeCore({ specs, unsaved: core.kept ?? [] });
  expect(next.answersWritten).toEqual([`${b}/front:again`, `${a}/front:good`]);
  expect(next.stored(a)?.front).toBe("La France");
  expect((await next.card(b))?.state).toBe("new");
  expect(await next.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
});

test("a kept edit meeting a change made elsewhere is told once the library opens, and kept aside", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs });
  const [a = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const seen = await seenOf(core, a);
  core.failWrites(true);
  await core.editCardLater(a, A, seen, { front: "La France" });
  await core.requestQuit();
  await core.quitAnyway();
  // Another device changed the card before the next open: that change stands.
  const next = new FakeCore({ specs, unsaved: core.kept ?? [], changedElsewhere: { [a]: "Francia" } });
  expect(next.stored(a)?.front).toBe("Francia");
  const told = await next.openingNotices();
  expect(told).toEqual([{ kind: "editNotApplied", front: "Francia", why: "changedElsewhere", keptIn: "unsaved-writes.not-applied.json" }]);
  expect(await next.openingNotices()).toEqual([]);
});

test("a kept edit from a later session meets its own conflict check, as the core's kept batches do", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const before = first.stored(a)?.front;
  first.failWrites(true);
  await first.editCardLater(a, A, await seenOf(first, a), { front: "La France" });
  await first.requestQuit();
  await first.quitAnyway();
  // The next session can't write it yet; read before it is written, the card's front is as it was.
  const second = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  const seen = await seenOf(second, a);
  expect(second.stored(a)?.front).toBe(before);
  await second.editCardLater(a, B, seen, { front: "Gaul" });
  await second.requestQuit();
  await second.quitAnyway();
  // Each session's writes pair only with their own: the later edit meets the first as a change made since.
  const third = new FakeCore({ specs, unsaved: second.kept ?? [] });
  expect(third.stored(a)?.front).toBe("La France");
  expect(await third.openingNotices()).toEqual([{ kind: "editNotApplied", front: "La France", why: "changedElsewhere", keptIn: "unsaved-writes.not-applied.json" }]);
  // So it does written in the session that read it, once the kept edit is written there.
  const again = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  await again.editCardLater(a, B, await seenOf(again, a), { front: "Gaul" });
  again.failWrites(false);
  await again.retryWrites();
  await again.settleWrites();
  expect(again.stored(a)?.front).toBe("La France");
});

test("a change made elsewhere to another field lets an edit through, and is still met in its own field", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  core.editBack(card, "Elsewhere");
  // Saved directly, then through the queue, each from the read before it.
  const direct = await core.editCard(card, seen, { extra: "Mine" });
  expect(direct.kind).toBe("saved");
  await core.editCardLater(card, A, seen, { front: "Mine" });
  expect(outcomeOf(await core.flushEdit(card, A))?.kind).toBe("saved");
  expect(core.stored(card)).toMatchObject({ front: "Mine", back: "Elsewhere", extra: "Mine" });
  // Neither save saw that back: changing it from either stamp meets it.
  await core.editCardLater(card, A, seen, { back: "Mine too" });
  expect(outcomeOf(await core.flushEdit(card, A))?.kind).toBe("changedElsewhere");
  if (direct.kind !== "saved") throw new Error("not saved");
  expect((await core.editCard(card, direct.seen, { back: "Mine too" })).kind).toBe("changedElsewhere");
  expect(core.stored(card)?.back).toBe("Elsewhere");
});

test("an editor goes on from its own save past a change elsewhere and another editor's refusal", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  core.editBack(card, "Elsewhere");
  await core.editCardLater(card, A, seen, { front: "Fran" });
  await core.flushEdit(card, A);
  await core.editCardLater(card, B, seen, { front: "Theirs" });
  expect(outcomeOf(await core.flushEdit(card, B))?.kind).toBe("changedElsewhere");
  // A hadn't heard of its own save, and goes on typing: still its own.
  await core.editCardLater(card, A, seen, { front: "France" });
  expect(outcomeOf(await core.flushEdit(card, A))?.kind).toBe("saved");
  expect(core.stored(card)).toMatchObject({ front: "France", back: "Elsewhere" });
});

test("a kept edit of one field is written over a later session's change to another", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  first.failWrites(true);
  await first.editCardLater(a, A, await seenOf(first, a), { back: "Paris" });
  await first.requestQuit();
  await first.quitAnyway();
  const next = new FakeCore({ specs, unsaved: first.kept ?? [], changedElsewhere: { [a]: "Francia" } });
  expect(await next.openingNotices()).toEqual([]);
  expect(next.stored(a)).toMatchObject({ front: "Francia", back: "Paris" });
});

test("a change of kind meets an edit of the text, and the text a change of kind", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const seen = await seenOf(core, card);
  expect((await core.editCard(card, seen, { kind: "reversed" })).kind).toBe("saved");
  expect((await core.editCard(card, seen, { back: "Mine" })).kind).toBe("changedElsewhere");
  const now = await seenOf(core, card);
  expect((await core.editCard(card, now, { front: "Mine" })).kind).toBe("saved");
  expect((await core.editCard(card, now, { kind: "basic" })).kind).toBe("changedElsewhere");
  expect(core.stored(card)).toMatchObject({ kind: "reversed", front: "Mine" });
});

test("a kept file that can't be read is told as set aside, naming the file", async () => {
  const core = new FakeCore({ decks: 1, cards: 1, unsaved: "unreadable" });
  const [told] = await core.openingNotices();
  expect(told).toEqual({ kind: "setAside", file: expect.stringMatching(/^unsaved-writes\.unreadable-\d+\.json$/) as unknown });
  expect(await new FakeCore({ decks: 1, cards: 1 }).openingNotices()).toEqual([]);
});

test("a kept edit of a card deleted elsewhere is told by its last front", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs });
  const [a = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const before = core.stored(a)?.front;
  const seen = await seenOf(core, a);
  core.failWrites(true);
  await core.editCardLater(a, A, seen, { front: "La France" });
  await core.requestQuit();
  await core.quitAnyway();
  const next = new FakeCore({ specs, unsaved: core.kept ?? [], deletedElsewhere: [a] });
  expect(next.stored(a)).toBeNull();
  expect(await next.openingNotices()).toEqual([{ kind: "editNotApplied", front: before?.split("\n")[0], why: "cardDeleted", keptIn: "unsaved-writes.not-applied.json" }]);
});

test("a kept edit moving a card to a deck deleted elsewhere leaves the card as it was, and is told", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs });
  const [a = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const before = core.stored(a);
  const old = await core.createDeck("Old", null);
  const seen = await seenOf(core, a);
  core.failWrites(true);
  await core.editCardLater(a, A, seen, { front: "La France", deck: old });
  await core.requestQuit();
  await core.quitAnyway();
  // Drawn alike, the next made-up library has no "Old": deleted elsewhere.
  const next = new FakeCore({ specs, unsaved: core.kept ?? [] });
  expect(next.stored(a)).toEqual(before);
  expect(await next.openingNotices()).toEqual([{ kind: "editNotApplied", front: before?.front.split("\n")[0], why: "deckDeleted", keptIn: "unsaved-writes.not-applied.json" }]);
});

/** Two answers to the one card of a made-up library, kept on quitting anyway. */
async function twoAnswersKept(): Promise<{ specs: DeckSpec[]; card: string; kept: KeptWrite[] }> {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs });
  const [card = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  core.failWrites(true);
  await core.review({ card, key: "front" }, "again", "flip", 1_000);
  await core.review({ card, key: "front" }, "good", "flip", 1_000);
  await core.requestQuit();
  await core.quitAnyway();
  return { specs, card, kept: core.kept ?? [] };
}

test("kept writes the next made-up library can't write yet go before its own, told as still saving until written", async () => {
  const { specs, card, kept } = await twoAnswersKept();
  const next = new FakeCore({ specs, unsaved: kept, writesFail: true });
  expect(await next.openingNotices()).toEqual([{ kind: "stillSaving" }]);
  let found: OpeningNotice[] | null = null;
  void next.keptWritten().then((notices) => (found = notices));
  // This session answers the same card while they wait.
  await next.review({ card, key: "front" }, "hard", "flip", 1_000);
  expect(await next.settleWrites()).toMatchObject({ saving: true, failed: expect.any(String) as unknown });
  expect(next.answersWritten).toEqual([]);
  expect(found).toBeNull();
  next.failWrites(false);
  await next.retryWrites();
  expect(await next.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
  expect(next.answersWritten).toEqual([`${card}/front:again`, `${card}/front:good`, `${card}/front:hard`]);
  await vi.waitFor(() => expect(found).toEqual([]));
});

test("a kept answer dropped at the next open is never told as gone: the page never had its ticket", async () => {
  const { specs, card, kept } = await twoAnswersKept();
  const next = new FakeCore({ specs, unsaved: kept, deletedElsewhere: [card] });
  expect(next.answersWritten).toEqual([]);
  expect(await next.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
  // Nor once they waited for a retry first.
  const waited = new FakeCore({ specs, unsaved: kept, writesFail: true, deletedElsewhere: [card] });
  waited.failWrites(false);
  await waited.retryWrites();
  expect(await waited.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
});

test("while writes kept last time are still being saved, a read that shows answers at once, and one that offers cards waits", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 2, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = "", b = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 2)).rows.map((r) => r.id);
  first.failWrites(true);
  await first.review({ card: a, key: "front" }, "good", "flip", 1_000);
  await first.review({ card: b, key: "front" }, "hard", "flip", 1_000);
  await first.requestQuit();
  await first.quitAnyway();
  const core = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  core.slowWrites(1_000);
  core.failWrites(false);
  void core.retryWrites();
  let shown = false;
  let offered = false;
  void core.decks(todayHere()).then(() => (shown = true));
  void core.today(todayHere()).then(() => (offered = true));
  await vi.advanceTimersByTimeAsync(0);
  expect([shown, offered]).toEqual([true, false]);
  await vi.advanceTimersByTimeAsync(2_000);
  expect(offered).toBe(true);
  expect(core.answersWritten).toEqual([`${a}/front:good`, `${b}/front:hard`]);
});

test("leaving an edit unsaved leaves a failed kept write failed, as the core does", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 2, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = "", b = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 2)).rows.map((r) => r.id);
  first.failWrites(true);
  await first.review({ card: a, key: "front" }, "good", "flip", 1_000);
  await first.requestQuit();
  await first.quitAnyway();
  const core = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  const failed = (await core.settleWrites()).failed;
  expect(failed).not.toBeNull();
  // From an editor open already: no card opens while answers can't be saved.
  await core.editCardLater(b, A, core.stored(b)?.seen ?? "", { front: "Left unsaved" });
  await core.discardEdit(b, A);
  core.failWrites(false);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  // Not tried again until asked: the failure was the kept write's.
  expect((await core.settleWrites()).failed).toBe(failed);
  expect(core.answersWritten).toEqual([]);
});

test("while a write has failed, reads that offer cards say answers wait, and answer once Try again saves them", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 2, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs, writesFail: true });
  const [a = "", b = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 2)).rows.map((r) => r.id);
  await core.review({ card: a, key: "front" }, "good", "flip", 1_000);
  const day = todayHere();
  const query = { scope: { kind: "all" } as const, mode: "flip" as const, day, cards: null };
  const waiting = new CoreError({ kind: "answersWaiting", answers: 1, elsewhere: false, unlocked: 0 });
  await expect(core.study(query, null, 10)).rejects.toEqual(waiting);
  await expect(core.today(day)).rejects.toEqual(waiting);
  await expect(core.studyCard(b, "flip")).rejects.toEqual(waiting);
  await expect(core.cardForEdit(b)).rejects.toEqual(waiting);
  // Reads that only show the library answer all the same.
  expect((await core.decks(day)).decks).toHaveLength(1);
  core.failWrites(false);
  await core.retryWrites();
  const page = await core.study(query, null, 10);
  expect(page.prompts.map((p) => p.view.prompt.card)).toEqual([b]);
});

test("while kept answers stopped short, reads that offer cards say they wait, and answer once Try again saves them", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 2, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = "", b = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 2)).rows.map((r) => r.id);
  first.failWrites(true);
  await first.review({ card: a, key: "front" }, "good", "flip", 1_000);
  await first.requestQuit();
  await first.quitAnyway();
  const core = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  expect((await core.settleWrites()).failed).not.toBeNull();
  const day = todayHere();
  await expect(core.today(day)).rejects.toEqual(new CoreError({ kind: "answersWaiting", answers: 1, elsewhere: false, unlocked: 0 }));
  core.failWrites(false);
  await core.retryWrites();
  expect((await core.today(day)).offered.map((p) => p.card)).toEqual([b]);
});

test("a live editor's label never reaches a kept edit waiting to be written", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const seen = await seenOf(first, a);
  first.failWrites(true);
  await first.editCardLater(a, A, seen, { front: "La France" });
  await first.requestQuit();
  await first.quitAnyway();
  const next = new FakeCore({ specs, unsaved: first.kept ?? [], writesFail: true });
  expect((await next.settleWrites()).failed).not.toBeNull();
  // An editor that happens to be labelled "kept" leaves without saving: the kept edit is not its own.
  await next.discardEdit(a, "kept");
  next.failWrites(false);
  await next.retryWrites();
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  expect(next.stored(a)?.front).toBe("La France");
});

test("a kept undo of an answer saved before never undoes another answer the next made-up library writes", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 2, due: 0, mastered: 0, reviewedToday: 0 }];
  const first = new FakeCore({ specs });
  const [a = "", b = ""] = (await first.browse({ text: "", deck: null, state: null }, null, 2)).rows.map((r) => r.id);
  const saved = await first.review({ card: a, key: "front" }, "good", "flip", 1_000);
  await first.settleWrites();
  first.failWrites(true);
  await first.review({ card: b, key: "front" }, "easy", "flip", 1_000);
  await first.retract(saved.ticket);
  await first.requestQuit();
  await first.quitAnyway();
  // The next one writes the answer to b; the undo names a's review, which it never had.
  const next = new FakeCore({ specs, unsaved: first.kept ?? [] });
  expect(next.answersWritten).toEqual([`${b}/front:easy`]);
  expect((await next.card(b))?.state).not.toBe("new");
});

test("while the quit is held only trying the quit again writes, so what quitting anyway keeps is never written too", async () => {
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const core = new FakeCore({ specs });
  const [a = ""] = (await core.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  core.failWrites(true);
  await core.review({ card: a, key: "front" }, "good", "flip", 1_000);
  await core.requestQuit();
  expect(await core.quitHeld()).toEqual({ answers: 1, edits: 0, undos: 0 });
  core.failWrites(false);
  core.slowWrites(100);
  // An ordinary retry starts no write while the quit is held.
  await core.retryWrites();
  await core.quitAnyway();
  await vi.advanceTimersByTimeAsync(500);
  expect(core.kept?.map((w) => w.kind)).toEqual(["review"]);
  expect(core.answersWritten).toEqual([]);
});

test("keeping waits for a write under way, so nothing it keeps is written too", async () => {
  // The queue on its own: a held quit's writer has stopped by the time
  // anything is kept, so only a direct call meets a write under way.
  const written: string[] = [];
  const writes = new FakeWrites({
    review: (prompt, grade) => {
      written.push(`${prompt.card}:${grade}`);
      return `review-${String(written.length)}`;
    },
    retract: () => undefined,
    edit: () => {
      throw new Error("no edits are queued here");
    },
    delay: () => 100,
  });
  writes.review({ card: "first", key: "front" }, "good", "flip", 1_000);
  writes.review({ card: "second", key: "front" }, "easy", "flip", 1_000);
  // Kept while the first is being written, slowly.
  await vi.advanceTimersByTimeAsync(50);
  const keeping = writes.keep();
  await vi.advanceTimersByTimeAsync(100);
  const kept = await keeping;
  // The first is written and not kept; the second is kept and not written.
  expect(written).toEqual(["first:good"]);
  expect(kept.map((write) => (write.kind === "review" ? write.prompt.card : write.kind))).toEqual(["second"]);
});

test("an editor's own save still goes on after another editor's edit is refused", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const old = await core.createDeck("Old", null);
  core.deleteDeck(old);
  const seen = await seenOf(core, card);
  await core.editCardLater(card, A, seen, { front: "A1" });
  expect(outcomeOf(await core.flushEdit(card, A))?.kind).toBe("saved");
  // B moves the card to a deck deleted since: refused, nothing written.
  await core.editCardLater(card, B, seen, { deck: old });
  expect(await core.flushEdit(card, B)).toMatchObject({ refused: { kind: "gone" } });
  // A's page hasn't heard of its own save yet, so it still sends from the read.
  await core.editCardLater(card, A, seen, { front: "A2" });
  expect(outcomeOf(await core.flushEdit(card, A))?.kind).toBe("saved");
  expect((await core.cardForEdit(card))?.front).toBe("A2");
});

test("keeping or discarding drafts while writes fail changes nothing, and works once they recover", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Cells", null);
  const note = { by: "Claude Desktop", source: null, passage: null };
  const draft = core.addDraftCard(deck, "basic", "Ribosome", "Protein", note);
  core.failWrites(true);
  await expect(core.keepCards([draft], {})).rejects.toMatchObject({ detail: { kind: "failed" } });
  await expect(core.discardCards([draft], {})).rejects.toMatchObject({ detail: { kind: "failed" } });
  expect(await core.draftIds()).toEqual([draft]);
  core.failWrites(false);
  expect(await core.keepCards([draft], {})).toEqual({ drafts: 1, suggestions: 0, gone: 0 });
});

test("a rewind waits for answers still being written, and undoes them too, as the core does", async () => {
  const { core, cards } = await withCards(1);
  const [point] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  core.slowWrites(1_000);
  void core.review({ card: cards[0] ?? "", key: "front" }, "good", "flip", 1_000);
  const rewound = core.rewind(point?.key ?? "");
  await vi.advanceTimersByTimeAsync(2_000);
  expect((await rewound).undone).toBe(1);
  expect(core.answers()).toEqual([]);
});

test("an answer undone since on a card deleted at the point isn't counted as given back, as the core counts it", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const { ticket } = await core.review({ card, key: "front" }, "good", "flip", 1_000);
  core.deleteCard(card);
  const [point] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.retract(ticket);
  expect((await core.rewindPreview(point?.key ?? "")).restoredAnswers).toBe(0);
  expect((await core.rewind(point?.key ?? "")).restoredAnswers).toBe(0);
  expect(core.answers(), "it stays undone, as the report says").toEqual([]);
});

test("an answer an earlier rewind took away stays undone when rewinding to after it, as the core keeps it", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const [before] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.review({ card, key: "front" }, "good", "flip", 1_000);
  core.deleteCard(card);
  const [point] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.rewind(before?.key ?? "");
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  expect((await core.rewindPreview(point?.key ?? "")).restoredAnswers).toBe(0);
  await core.rewind(point?.key ?? "");
  expect(core.answers(), "undone by the first rewind, on a card deleted at the point").toEqual([]);
});

test("an answer a rewind leaves undone no longer counts in its card's schedule", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const { ticket } = await core.review({ card, key: "front" }, "good", "flip", 1_000);
  core.deleteCard(card);
  const [point] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.restoreDeleted({ kind: "card", id: card });
  await core.retract(ticket);
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.rewind(point?.key ?? "");
  await core.restoreDeleted({ kind: "card", id: card });
  const fresh = await core.browse({ text: "", deck: null, state: "new" }, null, 10);
  expect(fresh.rows.map((r) => r.id), "new again: its one answer is undone").toEqual([card]);
});

test("two answers a rewind leaves undone on one card both leave its schedule", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const first = await core.review({ card, key: "front" }, "good", "flip", 1_000);
  const second = await core.review({ card, key: "front" }, "good", "flip", 1_000);
  core.deleteCard(card);
  const [point] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.restoreDeleted({ kind: "card", id: card });
  await core.retract(second.ticket);
  await core.retract(first.ticket);
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.rewind(point?.key ?? "");
  await core.restoreDeleted({ kind: "card", id: card });
  const fresh = await core.browse({ text: "", deck: null, state: "new" }, null, 10);
  expect(fresh.rows.map((r) => r.id), "new again: both its answers are undone").toEqual([card]);
});

test("an answer undone since on a card there at the point comes back with the rewind", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  const { ticket } = await core.review({ card, key: "front" }, "good", "flip", 1_000);
  const [point] = await core.rewindPoints();
  vi.setSystemTime(Date.now() + 2 * 3_600_000);
  await core.retract(ticket);
  expect((await core.rewindPreview(point?.key ?? "")).restoredAnswers).toBe(1);
  await core.rewind(point?.key ?? "");
  expect(core.answers().map((a) => a.card)).toEqual([card]);
});

test("a deleted cloze card, and a notice about one, are named without the answer", async () => {
  const { core, cards } = await withCards(1);
  const card = cards[0] ?? "";
  await core.editCard(card, await seenOf(core, card), { kind: "cloze", front: "{{c1::Paris}} is a capital" });
  await core.deleteCard(card);
  expect(await core.recentlyDeleted()).toMatchObject([{ name: "[…] is a capital", deck: "Capitals" }]);
  const specs = [{ name: "Capitals", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }];
  const before = new FakeCore({ specs });
  const [a = ""] = (await before.browse({ text: "", deck: null, state: null }, null, 1)).rows.map((r) => r.id);
  const unsaved: KeptWrite[] = [{ batch: "kept", kind: "edit", card: a, seen: await seenOf(before, a), edit: { front: "Mine" } }];
  const next = new FakeCore({ specs, unsaved, changedElsewhere: { [a]: "{{c1::Paris}} is a capital" } });
  expect(await next.openingNotices()).toMatchObject([{ kind: "editNotApplied", front: "[…] is a capital" }]);
});

test("drafts discarded together name a deck only when they shared it", async () => {
  const core = new FakeCore({ specs: [] });
  const one = await core.createDeck("One", null);
  const two = await core.createDeck("Two", null);
  const note = { by: "Assistant", source: null, passage: null };
  const add = (deck: string) => core.addDraftCard(deck, "basic", "Q", "A", note);
  const [a, b, c, d] = [add(one), add(one), add(one), add(two)];
  core.discardDrafts([a, b]);
  core.discardDrafts([c, d]);
  const said = (await core.recentlyDeleted()).map((x) => ({ cards: x.cards, deck: x.deck }));
  expect(said).toHaveLength(2);
  expect(said).toEqual(expect.arrayContaining([{ cards: 2, deck: "One" }, { cards: 2, deck: null }]));
  // The deck's name as it is now, deleted or not, as the core gives it.
  await core.renameDeck(one, "First");
  expect((await core.recentlyDeleted()).map((x) => x.deck)).toContain("First");
  await core.deleteTree(one);
  expect((await core.recentlyDeleted()).filter((x) => x.what.kind === "card").map((x) => x.deck)).toContain("First");
});
