// SPDX-License-Identifier: AGPL-3.0-or-later
// The fake's own made-up data behaves as a real library would.
import { expect, test, vi } from "vitest";
import { todayHere } from "../nav/day";
import { dayIn, deviceZone } from "./zoned";
import type { Day, PromptRef } from "./api";
import { FakeCore, SCREENSHOT } from "./fake";

function today(): Day {
  return todayHere();
}

test("good on every card asked never loses mastered ones", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = (await core.decks(today())).decks;
  if (!deck) throw new Error("no deck");
  const page = await core.study({ scope: { kind: "deck", deck: deck.id }, mode: "flip", day: todayHere(), cards: null }, null, 500);
  expect(page.prompts.length).toBeGreaterThan(0);
  for (const asked of page.prompts) {
    await core.review(asked.view.prompt, "good", "flip", 1_000);
  }
  const after = (await core.decks(today())).decks.find((d) => d.id === deck.id);
  expect(after?.mastered).toBeGreaterThanOrEqual(deck.mastered);
});

test("a deleted deck is gone to naming, moving and adding, as in the core", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = (await core.decks(today())).decks;
  if (!deck) throw new Error("no deck");
  core.deleteDeck(deck.id);
  const kind = (p: Promise<unknown>) => p.then(() => "saved", (e: { detail?: { kind?: string } }) => e.detail?.kind);
  expect(await kind(core.renameDeck(deck.id, "Elsewhere"))).toBe("gone");
  expect(await kind(core.moveDecks([deck.id], null, null))).toBe("gone");
  expect(await kind(core.setDeckLanguage(deck.id, "rust"))).toBe("gone");
  expect(await kind(core.addCards(deck.id, [{ kind: "basic", front: "a", back: "b", extra: "", choices: [] }]))).toBe("gone");
});

test("a bad name, language or card is refused before a deleted deck is found, as in the core", async () => {
  const core = new FakeCore(SCREENSHOT);
  const [deck] = (await core.decks(today())).decks;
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
  const [deck] = (await core.decks(today())).decks;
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
  expect((await core.decks(today())).decks.map((d) => d.name)).toEqual(["apple", "Ébène", "Öl", "zebra"]);
});

test("collections sort by name ignoring case, as in the core", async () => {
  const core = new FakeCore({ collections: ["Zebra", "apple"] });
  expect((await core.collections()).map((c) => c.name)).toEqual(["apple", "Zebra"]);
});

test("a reversed card is mastered only when both sides are", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "reversed", "chat", "cat");
  const mastered = async () => (await core.decks(today())).decks.find((d) => d.id === deck)?.mastered;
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
  const mastered = async () => (await core.decks(today())).decks.find((d) => d.id === deck)?.mastered;
  for (const key of ["front", "back"]) {
    for (let i = 0; i < 4; i += 1) {
      await core.review({ card, key }, "easy", "flip", 1_000);
    }
  }
  expect(await mastered()).toBe(1);
  const { ticket } = await core.review({ card, key: "front" }, "again", "flip", 1_000);
  await core.review({ card, key: "back" }, "again", "flip", 1_000);
  await core.retract(ticket);
  // The front is strong again; the back is still weak...
  expect(await mastered()).toBe(0);
  // ...so making the back strong masters the card, which it would not if
  // the undo had left the front weak or taken back the back's answer.
  await core.review({ card, key: "back" }, "easy", "flip", 1_000);
  expect(await mastered()).toBe(1);
});

test("a nice mark set elsewhere is not overwritten by an edit from before it, as in the core", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "basic", "chat", "cat");
  const read = await core.cardForEdit(card);
  core.markNice(card, true);
  const outcome = await core.editCard(card, read?.seen ?? "", { nice: false });
  expect(outcome.kind).toBe("changedElsewhere");
  expect((await core.cardForEdit(card))?.nice).toBe(true);
});

test("a mastered card given a new cloze is mastered again only once that cloze is", async () => {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Words", null);
  const card = core.addCard(deck, "cloze", "{{c1::chat}} is cat", "");
  const mastered = async () => (await core.decks(today())).decks.find((d) => d.id === deck)?.mastered;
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
async function secondPage(core: FakeCore, day: Day, between: () => Promise<void>): Promise<string[]> {
  const query = (d: typeof day) => ({ scope: { kind: "all" as const }, mode: "flip" as const, day: d, cards: null, ask: "today" as const });
  const first = await core.study(query(todayHere()), null, 5);
  if (first.next === null) throw new Error("more to ask");
  await between();
  const asked = new Set(first.prompts.map((p) => p.view.prompt.card));
  const holding = first.prompts.map((p) => p.view.prompt);
  const rest = (await core.study({ ...query(day), holding }, first.next, 5)).prompts.map((p) => p.view.prompt.card);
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
  // A fixed clock, so midnight can't pass between the first page and the holiday.
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 2, 2, 23, 59, 59) });
  try {
    await keepsItsKindOfPage();
  } finally {
    vi.useRealTimers();
  }
});

async function keepsItsKindOfPage(): Promise<void> {
  let core = await newLibrary();
  expect(await secondPage(core, todayHere(), () => core.setSetting("daily_minutes", "60"))).toHaveLength(5);
  core = await newLibrary();
  await core.setSetting("daily_minutes", "60");
  await secondPage(core, todayHere(), () => core.setSetting("daily_minutes", "null"));
  core = await newLibrary();
  const now = new Date();
  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  const date = `${String(tomorrow.getFullYear())}-${String(tomorrow.getMonth() + 1).padStart(2, "0")}-${String(tomorrow.getDate()).padStart(2, "0")}`;
  await core.setSetting("holidays", JSON.stringify([{ from: date, to: date }]));
  expect(await secondPage(core, { zone: deviceZone(), now: tomorrow.getTime() }, () => Promise.resolve())).toHaveLength(5);
}

/** The local date `days` from today, as YYYY-MM-DD. */
function dateIn(days: number): string {
  const now = new Date();
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + days);
  return `${String(d.getFullYear())}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/**
 * A Flip session on today's offer as the review screen runs one: pages of
 * 20, the next read once 5 are left to answer, the rest answered at the
 * end; `between` runs once, after the first answer. What was answered twice,
 * and how many of today's offer were left unasked.
 */
async function runSession(core: FakeCore, between: () => Promise<void> = () => Promise.resolve()): Promise<[number, number]> {
  const query = { scope: { kind: "all" as const }, mode: "flip" as const, day: todayHere(), cards: null, ask: "today" as const };
  const held: PromptRef[] = [];
  // The session holds every prompt it was given, answered or not.
  const given: PromptRef[] = [];
  const answered = new Set<string>();
  let twice = 0;
  let next: string | null = null;
  let first = true;
  for (;;) {
    const page = await core.study({ ...query, holding: [...given] }, next, 20);
    held.push(...page.prompts.map((p) => p.view.prompt));
    given.push(...page.prompts.map((p) => p.view.prompt));
    next = page.next;
    while (held.length > (next === null ? 0 : 5)) {
      const p = held.shift() as PromptRef;
      await core.review(p, "good", "flip", 25_000);
      const id = `${p.card}/${p.key}`;
      if (answered.has(id)) twice += 1;
      answered.add(id);
      if (first) {
        first = false;
        await between();
      }
    }
    if (next === null) return [twice, (await core.today(todayHere())).offered.length];
  }
}

/** Two near decks, A nearer than B, with `aNew` and `bNew` must-learn cards. */
async function twoNearDecks(aNew: number, bNew: number): Promise<{ core: FakeCore; a: string; b: string }> {
  const core = new FakeCore({ specs: [] });
  const a = await core.createDeck("A", null);
  const b = await core.createDeck("B", null);
  for (let i = 0; i < aNew; i += 1) core.addCard(a, "basic", `A ${String(i)}`, "?");
  for (let i = 0; i < bNew; i += 1) core.addCard(b, "basic", `B ${String(i)}`, "?");
  await core.setSetting("near_days", "30");
  await core.setDeckCourse(a, { assessments: [dateIn(5)] });
  await core.setDeckCourse(b, { assessments: [dateIn(10)] });
  // Both in their last days, so no spread holds new cards back (decision 96).
  await core.setSetting("final_days", "14");
  await core.setSetting("daily_minutes", "60");
  return { core, a, b };
}

/** `n` nice-to-learn cards in `deck`. */
function addNice(core: FakeCore, deck: string, n: number): string[] {
  const cards = Array.from({ length: n }, (_, i) => core.addCard(deck, "basic", `Nice ${String(i)}`, "?"));
  for (const card of cards) core.markNice(card, true);
  return cards;
}

test("a session holds still when near decks change, as in the core", async () => {
  const found: [number, number][] = [];
  // The nearest deck's last must-learn card is answered.
  found.push(await runSession((await twoNearDecks(3, 30)).core));
  // The nearest deck's assessment is removed.
  {
    const { core, a } = await twoNearDecks(3, 30);
    found.push(await runSession(core, () => core.setDeckCourse(a, { assessments: [] })));
  }
  // A deck with nothing to learn is given a nearer assessment.
  {
    const { core } = await twoNearDecks(0, 30);
    const x = await core.createDeck("X", null);
    found.push(await runSession(core, () => core.setDeckCourse(x, { assessments: [dateIn(3)] })));
  }
  // A learned deck (only nice cards) loses its assessment.
  {
    const { core, a } = await twoNearDecks(0, 30);
    addNice(core, a, 2);
    found.push(await runSession(core, () => core.setDeckCourse(a, { assessments: [] })));
  }
  // The near days are raised, so another deck turns near.
  {
    const { core } = await twoNearDecks(10, 0);
    const c = await core.createDeck("C", null);
    for (let i = 0; i < 20; i += 1) core.addCard(c, "basic", `C ${String(i)}`, "?");
    await core.setDeckCourse(c, { assessments: [dateIn(20)] });
    await core.setSetting("near_days", "10");
    found.push(await runSession(core, () => core.setSetting("near_days", "30")));
  }
  // The nearest deck is learned while its nice cards wait.
  {
    const { core, a } = await twoNearDecks(1, 14);
    addNice(core, a, 10);
    found.push(await runSession(core));
  }
  // A learned deck's nice card is unmarked, so it is near again.
  {
    const { core, a } = await twoNearDecks(2, 30);
    const [nice] = addNice(core, a, 1);
    found.push(
      await runSession(core, () => {
        core.markNice(nice ?? "", false);
        return Promise.resolve();
      }),
    );
  }
  expect(found, "(answered twice, left unasked) for each change").toEqual(Array.from({ length: 7 }, () => [0, 0]));
});

test("a later page without what the session was given is refused, as in the core", async () => {
  const { core } = await twoNearDecks(3, 30);
  const query = { scope: { kind: "all" as const }, mode: "flip" as const, day: todayHere(), cards: null, ask: "today" as const };
  const first = await core.study(query, null, 20);
  if (first.next === null) throw new Error("more to ask");
  const given = first.prompts.map((p) => p.view.prompt);
  await expect(core.study(query, first.next, 20)).rejects.toMatchObject({ detail: { kind: "badInput" } });
  await expect(core.study({ ...query, holding: given.slice(1) }, first.next, 20)).rejects.toMatchObject({ detail: { kind: "badInput" } });
  const page = await core.study({ ...query, holding: given }, first.next, 20);
  const ids = new Set(given.map((p) => `${p.card}/${p.key}`));
  expect(page.prompts.filter((p) => ids.has(`${p.view.prompt.card}/${p.view.prompt.key}`))).toEqual([]);
});

test("a day is asked for by a time zone the database holds, near now, as in the core", async () => {
  const core = await newLibrary();
  const query = (day: Day) => ({ scope: { kind: "all" as const }, mode: "flip" as const, day, cards: null, ask: "today" as const });
  for (const zone of ["Etc/Unknown", "+10:00", "", "Australia/Sydney ", "Mars/Olympus_Mons"]) {
    const day = { zone, now: Date.now() };
    const refused = { detail: { kind: "unknownZone", zone } };
    await expect(core.decks(day), JSON.stringify(zone)).rejects.toMatchObject(refused);
    await expect(core.today(day), JSON.stringify(zone)).rejects.toMatchObject(refused);
    await expect(core.study(query(day), null, 20), JSON.stringify(zone)).rejects.toMatchObject(refused);
    await expect(core.nextDue({ kind: "all" }, day), JSON.stringify(zone)).rejects.toMatchObject(refused);
  }
  // Linked names are the zones they link to, in any case.
  for (const zone of ["Asia/Calcutta", "australia/sydney", "UTC"]) {
    expect((await core.decks({ zone, now: Date.now() })).decks, zone).toHaveLength(1);
  }
  for (const hours of [-37, 37]) {
    const day = { zone: "UTC", now: Date.now() + hours * 3_600_000 };
    await expect(core.today(day), `${String(hours)} hours`).rejects.toMatchObject({ detail: { kind: "badInput" } });
    await expect(core.study(query(day), null, 20), `${String(hours)} hours`).rejects.toMatchObject({ detail: { kind: "badInput" } });
  }
});

test("studying early leaves out what was answered since the session began, as in the core", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  try {
    vi.setSystemTime(new Date(2026, 2, 2, 9));
    const core = new FakeCore({ specs: [] });
    const deck = await core.createDeck("Words", null);
    const cards = Array.from({ length: 10 }, (_, i) => core.addCard(deck, "basic", `Word ${String(i)}`, "?"));
    for (const card of cards) {
      await core.review({ card, key: "front" }, "good", "flip", 10_000);
      vi.setSystemTime(Date.now() + 1_000);
    }
    await core.setSetting("daily_minutes", "20");
    await core.setSetting("holidays", JSON.stringify([{ from: dateIn(1), to: dateIn(14) }]));
    const query = { scope: { kind: "all" as const }, mode: "flip" as const, day: todayHere(), cards: null, ask: "early" as const };
    const first = await core.study(query, null, 4);
    const asked = first.prompts.map((p) => p.view.prompt.card);
    expect(asked).toEqual(cards.slice(0, 4));
    vi.setSystemTime(Date.now() + 1_000);
    core.answerElsewhere({ card: cards[6] ?? "", key: "front" }, "hard", 10_000, Date.now());
    expect((await core.today(todayHere())).early.map((p) => p.card), "still due while away").toContain(cards[6]);
    let next = first.next;
    while (next !== null) {
      const page = await core.study({ ...query, holding: asked.map((card) => ({ card, key: "front" })) }, next, 4);
      asked.push(...page.prompts.map((p) => p.view.prompt.card));
      next = page.next;
    }
    expect(asked, "each once, and not the one answered since").toEqual(cards.filter((c) => c !== cards[6]));
  } finally {
    vi.useRealTimers();
  }
});

test("the next review comes with the date it falls on in the zone asked, as in the core", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  try {
    // Answered at 02:00 UTC, so due (8 days on) at 02:00 UTC: the evening before in both zones.
    vi.setSystemTime(Date.parse("2026-12-10T02:00:00Z"));
    const core = await newLibrary();
    const [first] = (await core.study({ scope: { kind: "all" }, mode: "flip", day: { zone: "UTC", now: Date.now() }, cards: null }, null, 1)).prompts;
    if (!first) throw new Error("nothing to ask");
    core.answerElsewhere(first.view.prompt, "easy", 5_000, Date.now());
    for (const zone of ["America/Havana", "America/Los_Angeles"]) {
      const next = await core.nextDue({ kind: "all" }, { zone, now: Date.now() });
      if (next === null) throw new Error(`${zone}: nothing next`);
      expect(next.localDay, zone).not.toBe(Math.floor(next.at / 86_400_000));
      expect(next.localDay, zone).toBe(dayIn(zone, next.at).localDay);
    }
  } finally {
    vi.useRealTimers();
  }
});

test("a seeded due prompt's first answer here is timed as a seen prompt's, as a reviewed prompt's is in the core", async () => {
  const core = new FakeCore({ specs: [{ name: "Due", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
  const [prompt] = (await core.today(today())).offered;
  if (!prompt) throw new Error("a due prompt");
  // Over a minute and five times the seen prompts' usual 10 s, so distracted and counted as 10 s; beside a new
  // prompt's usual 25 s it would count in full.
  await core.review(prompt, "good", "flip", 100_000);
  expect((await core.today(today())).usedMs).toBe(10_000);
});

test("scrolling on in a sorted list keeps the order it began with, as in the core", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  try {
    vi.setSystemTime(new Date(2026, 5, 10, 12).getTime());
    const core = new FakeCore({ specs: [] });
    const deck = await core.createDeck("Course", null);
    const ids = await core.addCards(deck, ["q0", "q1", "q2", "q3"].map((front) => ({ kind: "basic" as const, front, back: "b", extra: "", choices: [] })));
    for (const card of ids) await core.review({ card, key: "front" }, "good", "flip", 1_000);
    const query = { text: "", deck, states: ["learning" as const], sort: { key: "question" as const, reversed: false } };
    const first = await core.browse(query, null, 2);
    expect(first.rows.map((r) => r.id)).toEqual(ids.slice(0, 2));
    // Every one comes due meanwhile: no row is missed, and each says how it stands now.
    vi.setSystemTime(Date.now() + 400 * 86_400_000);
    const on = await core.browse(query, first.next, 2);
    expect(on.rows.map((r) => [r.id, r.state])).toEqual(ids.slice(2).map((id) => [id, "due"]));
    // Read again from its top or by row number, it is as things stand now.
    expect((await core.browseAt(query, 1, 2)).total).toBe(0);
    expect((await core.browse(query, null, 2)).total).toBe(0);
  } finally {
    vi.useRealTimers();
  }
});

test("decks deleted together share one time, however long it takes", async () => {
  const core = new FakeCore();
  const ids = [await core.createDeck("Beta", null), await core.createDeck("Alpha", null)];
  let now = Date.now();
  const clock = vi.spyOn(Date, "now").mockImplementation(() => (now += 1));
  try {
    await core.deleteDecks(ids);
    const kept = await core.recentlyDeleted();
    expect(kept.map((d) => d.name)).toEqual(["Alpha", "Beta"]);
    expect(new Set(kept.map((d) => d.at)).size).toBe(1);
  } finally {
    clock.mockRestore();
  }
});
