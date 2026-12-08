// SPDX-License-Identifier: AGPL-3.0-or-later
// The fake's own made-up data behaves as a real library would.
import { expect, test } from "vitest";
import { dayInfo, todayInfo } from "../nav/day";
import { FakeCore, SCREENSHOT } from "./fake";

function today(): number {
  const day = new Date();
  day.setHours(0, 0, 0, 0);
  return day.getTime();
}

test("good on every card asked never loses mastered ones", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = await core.decks(today());
  if (!deck) throw new Error("no deck");
  const page = await core.study({ scope: { kind: "deck", deck: deck.id }, mode: "flip", day: todayInfo(), cards: null }, null, 500);
  expect(page.prompts.length).toBeGreaterThan(0);
  for (const asked of page.prompts) {
    await core.review(asked.view.prompt, "good", "flip", 1_000);
  }
  const after = (await core.decks(today())).find((d) => d.id === deck.id);
  expect(after?.mastered).toBeGreaterThanOrEqual(deck.mastered);
});

test("a deleted deck is gone to naming, moving and adding, as in the core", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = await core.decks(today());
  if (!deck) throw new Error("no deck");
  core.deleteDeck(deck.id);
  const kind = (p: Promise<unknown>) => p.then(() => "saved", (e: { detail?: { kind?: string } }) => e.detail?.kind);
  expect(await kind(core.renameDeck(deck.id, "Elsewhere"))).toBe("gone");
  expect(await kind(core.moveDeck(deck.id, null))).toBe("gone");
  expect(await kind(core.setDeckLanguage(deck.id, "rust"))).toBe("gone");
  expect(await kind(core.addCards(deck.id, [{ kind: "basic", front: "a", back: "b", extra: "", choices: [] }]))).toBe("gone");
});

test("a bad name, language or card is refused before a deleted deck is found, as in the core", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = await core.decks(today());
  if (!deck) throw new Error("no deck");
  core.deleteDeck(deck.id);
  const kind = (p: Promise<unknown>) => p.then(() => "saved", (e: { detail?: { kind?: string } }) => e.detail?.kind);
  expect(await kind(core.renameDeck(deck.id, " "))).toBe("badName");
  expect(await kind(core.setDeckLanguage(deck.id, "Not a language"))).toBe("badInput");
  expect(await kind(core.addCards(deck.id, [{ kind: "basic", front: "x".repeat(300_000), back: "b", extra: "", choices: [] }]))).toBe("tooLarge");
  // A bad id is still a bad id first.
  expect(await kind(core.renameDeck("x", " "))).toBe("badId");
});

test("a bad id, card or deleted deck is found before a locked library, as in the core", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = await core.decks(today());
  if (!deck) throw new Error("no deck");
  core.failWrites(true);
  const kind = (p: Promise<unknown>) => p.then(() => "saved", (e: { detail?: { kind?: string } }) => e.detail?.kind);
  const card = { kind: "basic" as const, front: "a", back: "b", extra: "", choices: [] };
  expect(await kind(core.addCards("x", [card]))).toBe("badId");
  expect(await kind(core.addCards(deck.id, [{ ...card, front: "x".repeat(300_000) }]))).toBe("tooLarge");
  expect(await kind(core.addCards(deck.id, [card]))).toBe("failed");
  // The deck is read before the write is tried, so a deleted one is gone.
  core.deleteDeck(deck.id);
  expect(await kind(core.addCards(deck.id, [card]))).toBe("gone");
});

test("names sort with accents and capitals ignored, as in the core", async () => {
  const core = new FakeCore({ specs: [], collections: ["zebra", "Ébène", "apple", "Öl"] });
  for (const name of ["zebra", "Ébène", "apple", "Öl"]) {
    await core.createDeck(name, null);
  }
  expect((await core.collections()).map((c) => c.name)).toEqual(["apple", "Ébène", "Öl", "zebra"]);
  expect((await core.decks(today())).map((d) => d.name)).toEqual(["apple", "Ébène", "Öl", "zebra"]);
});

test("collections sort by name ignoring case, as in the core", async () => {
  const core = new FakeCore({ collections: ["Zebra", "apple"] });
  expect((await core.collections()).map((c) => c.name)).toEqual(["apple", "Zebra"]);
});

test("a reversed card is mastered only when both sides are", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "reversed", "chat", "cat");
  const mastered = async () => (await core.decks(today())).find((d) => d.id === deck)?.mastered;
  for (let i = 0; i < 4; i += 1) {
    await core.review({ card, key: "front" }, "easy", "flip", 1_000);
  }
  // The front is strong; the back was never asked.
  expect(await mastered()).toBe(0);
  for (let i = 0; i < 4; i += 1) {
    await core.review({ card, key: "back" }, "easy", "flip", 1_000);
  }
  expect(await mastered()).toBe(1);
});

test("undoing one side of a reversed card keeps it unmastered while the other side is weak", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "reversed", "chat", "cat");
  const mastered = async () => (await core.decks(today())).find((d) => d.id === deck)?.mastered;
  for (const key of ["front", "back"]) {
    for (let i = 0; i < 4; i += 1) {
      await core.review({ card, key }, "easy", "flip", 1_000);
    }
  }
  expect(await mastered()).toBe(1);
  const { ticket } = await core.review({ card, key: "front" }, "again", "flip", 1_000);
  await core.review({ card, key: "back" }, "again", "flip", 1_000);
  await core.retract(ticket);
  // The front is strong again; the back is still weak.
  expect(await mastered()).toBe(0);
});

test("a mastered card given a new cloze is mastered again only once that cloze is", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "cloze", "{{c1::chat}} is cat", "");
  const mastered = async () => (await core.decks(today())).find((d) => d.id === deck)?.mastered;
  for (let i = 0; i < 4; i += 1) {
    await core.review({ card, key: "c1" }, "easy", "flip", 1_000);
  }
  expect(await mastered()).toBe(1);
  const read = await core.cardForEdit(card);
  expect((await core.editCard(card, read?.seen ?? "", { front: "{{c1::chat}} is {{c2::cat}}" })).kind).toBe("saved");
  // The new cloze is still new, so the card isn't mastered.
  expect(await mastered()).toBe(0);
});

/** A Flip session's second page, of `day`, once `between` has run after its first (5 prompts). */
async function secondPage(core: FakeCore, day: ReturnType<typeof todayInfo>, between: () => Promise<void>): Promise<string[]> {
  const query = (d: typeof day) => ({ scope: { kind: "all" as const }, mode: "flip" as const, day: d, cards: null, ask: "today" as const });
  const first = await core.study(query(todayInfo()), null, 5);
  if (first.next === null) throw new Error("more to ask");
  await between();
  const asked = new Set(first.prompts.map((p) => p.view.prompt.card));
  const rest = (await core.study(query(day), first.next, 5)).prompts.map((p) => p.view.prompt.card);
  expect(rest.filter((c) => asked.has(c))).toEqual([]);
  return rest;
}

async function newLibrary(): Promise<FakeCore> {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  for (let i = 0; i < 15; i += 1) core.addCard(deck, "basic", `Word ${String(i)}`, "?");
  return core;
}

test("a session keeps its own kind of page when the settings change under it, as in the core", async () => {
  let core = await newLibrary();
  expect(await secondPage(core, todayInfo(), () => core.setSetting("daily_minutes", "60"))).toHaveLength(5);
  core = await newLibrary();
  await core.setSetting("daily_minutes", "60");
  await secondPage(core, todayInfo(), () => core.setSetting("daily_minutes", "null"));
  core = await newLibrary();
  const now = new Date();
  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  const date = `${String(tomorrow.getFullYear())}-${String(tomorrow.getMonth() + 1).padStart(2, "0")}-${String(tomorrow.getDate()).padStart(2, "0")}`;
  await core.setSetting("holidays", JSON.stringify([{ from: date, to: date }]));
  expect(await secondPage(core, dayInfo(tomorrow), () => Promise.resolve())).toHaveLength(5);
});

/** The local date `days` from today, as YYYY-MM-DD. */
function dateIn(days: number): string {
  const now = new Date();
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + days);
  return `${String(d.getFullYear())}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

test("a session keeps the next near deck's cards once the nearest is learned, as in the core", async () => {
  const core = new FakeCore({ specs: [] });
  const a = await core.createDeck("A", null);
  const b = await core.createDeck("B", null);
  for (let i = 0; i < 3; i += 1) core.addCard(a, "basic", `A ${String(i)}`, "?");
  for (let i = 0; i < 30; i += 1) core.addCard(b, "basic", `B ${String(i)}`, "?");
  await core.setSetting("near_days", "30");
  await core.setDeckCourse(a, { assessments: [dateIn(5)] });
  await core.setDeckCourse(b, { assessments: [dateIn(10)] });
  await core.setSetting("daily_minutes", "60");
  const offered = (await core.today(todayInfo())).offered.map((p) => p.card);
  const query = { scope: { kind: "all" as const }, mode: "flip" as const, day: todayInfo(), cards: null, ask: "today" as const };
  const asked: string[] = [];
  let page = await core.study(query, null, 20);
  for (;;) {
    const prompts = page.prompts.map((p) => p.view.prompt);
    // The next page is read once 15 of this one are answered.
    for (const p of prompts.slice(0, 15)) await core.review(p, "good", "flip", 25_000);
    asked.push(...prompts.map((p) => p.card));
    if (page.next === null) break;
    page = await core.study(query, page.next, 20);
  }
  expect(asked).toHaveLength(offered.length);
  expect(asked).toEqual(offered);
});
