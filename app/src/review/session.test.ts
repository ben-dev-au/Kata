// SPDX-License-Identifier: AGPL-3.0-or-later
// A study session: what is asked next, and every answer written in order
// without the screen ever waiting on the disk.
import { afterEach, expect, test, vi } from "vitest";
import { type Day, type Grade, type PromptRef, type Queued, type StudyMode, type StudyPage, type StudyPrompt, type StudyQuery, type Today } from "../core/api";
import { FakeCore, type DeckSpec } from "../core/fake";
import { pinDeviceZone } from "../core/pinned-zone";
import { todayHere } from "../nav/day";
import { Library } from "../nav/library.svelte";
import { PAGE, practiceGrade, Session } from "./session.svelte";

/** A page is read once this many are left. */
const AHEAD_AT = 5;

/** One deck: 10 due, 5 mastered, 15 never reviewed. */
const SPECS: DeckSpec[] = [{ name: "Spanish", collection: null, cards: 30, due: 10, mastered: 5, reviewedToday: 0 }];

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function today(): Day {
  return todayHere();
}

function query(mode: StudyMode = "flip", cards: number | null = null): StudyQuery {
  return { scope: { kind: "all" }, mode, day: todayHere(), cards };
}

const idOf = (prompt: PromptRef) => `${prompt.card}/${prompt.key}`;

function current(session: Session): string {
  const shown: StudyPrompt | null = session.current;
  if (!shown) throw new Error("nothing shown");
  return idOf(shown.view.prompt);
}

/** A fake whose queued writes each take 50 ms; `written` is each answer as it lands. */
class SlowCore extends FakeCore {
  readonly reads: (string | null)[] = [];

  constructor(options: ConstructorParameters<typeof FakeCore>[0]) {
    super(options);
    this.slowWrites(50);
  }

  get written(): string[] {
    return this.answersWritten;
  }

  override study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    this.reads.push(after);
    return super.study(q, after, limit);
  }
}

async function started(core: FakeCore, q: StudyQuery = query()): Promise<Session> {
  const session = new Session(core);
  await session.start(q);
  return session;
}

/** Answer every card left with `grade`, waiting for pages as a person would; what was shown, in order. */
async function answerAll(session: Session, grade: Grade, most = 500): Promise<string[]> {
  const shown: string[] = [];
  for (let i = 0; i < most && !session.done; i += 1) {
    if (!session.current) {
      await vi.waitFor(() => {
        expect(session.current !== null || session.done).toBe(true);
      });
      continue;
    }
    shown.push(current(session));
    session.answer(grade);
  }
  return shown;
}

test("answers are written in order without waiting", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core);
  const shown: string[] = [];
  const begun = performance.now();
  for (let i = 0; i < 10; i += 1) {
    shown.push(current(session));
    session.answer("good");
  }
  expect(performance.now() - begun).toBeLessThan(10);
  expect(new Set(shown).size).toBe(10);
  expect(session.saving).toBe("saving");
  expect(core.written).toEqual([]);
  await session.settled();
  expect(core.written).toEqual(shown.map((s) => `${s}:good`));
  expect(session.saving).toBe("idle");
});

test("the next card is ready before it is needed", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core);
  const total = session.left;
  expect(total).toBeGreaterThan(PAGE);
  for (let i = 0; i < PAGE - 6; i += 1) {
    session.answer("good");
  }
  expect(core.reads).toEqual([null]);
  session.answer("good");
  expect(core.reads).toHaveLength(2);
  await vi.waitFor(() => {
    expect(session.ahead).toBeGreaterThan(5);
  });
  const asked = new Set<string>();
  while (session.current) {
    asked.add(current(session));
    session.answer("good");
  }
  expect(asked.size).toBe(total - (PAGE - 5));
  expect(session.done).toBe(true);
  expect(session.left).toBe(0);
});

test("a forgotten card comes back after three", async () => {
  const session = await started(new FakeCore({ specs: SPECS }));
  const forgotten = current(session);
  const left = session.left;
  session.answer("again");
  expect(session.left).toBe(left);
  const between: string[] = [];
  for (let i = 0; i < 3; i += 1) {
    between.push(current(session));
    session.answer("good");
  }
  expect(between).not.toContain(forgotten);
  expect(current(session)).toBe(forgotten);
  session.answer("good");
  expect(session.left).toBe(left - 4);
});

test("the last card forgotten comes back last", async () => {
  const session = await started(new FakeCore({ specs: SPECS }), query("flip", 3));
  expect(session.left).toBe(3);
  session.answer("good");
  const second = current(session);
  session.answer("again");
  const third = current(session);
  expect(third).not.toBe(second);
  session.answer("again");
  expect(session.left).toBe(2);
  expect(current(session)).toBe(second);
  session.answer("good");
  expect(current(session)).toBe(third);
  session.answer("good");
  expect(session.done).toBe(true);
  expect(session.summary.answered).toBe(3);
});

test("undo retracts and shows the card again", async () => {
  const core = new SlowCore({ specs: SPECS });
  const before = (await core.decks(today())).decks;
  const session = await started(core);
  const first = current(session);
  const left = session.left;
  session.answer("easy");
  await session.settled();
  expect((await core.decks(today())).decks).not.toEqual(before);
  expect(session.canUndo).toBe(true);
  session.undo();
  expect(current(session)).toBe(first);
  expect(session.left).toBe(left);
  expect(session.summary.answered).toBe(0);
  expect(session.canUndo).toBe(false);
  await session.settled();
  expect((await core.decks(today())).decks).toEqual(before);
  // A forgotten card undone isn't asked twice.
  session.answer("again");
  session.undo();
  const shown = await answerAll(session, "good");
  expect(shown.filter((s) => s === first)).toHaveLength(1);
  expect(session.done).toBe(true);
});

test("undo before the write lands takes it back once it does", async () => {
  const core = new SlowCore({ specs: SPECS });
  const before = (await core.decks(today())).decks;
  const session = await started(core);
  const first = current(session);
  session.answer("good");
  const second = current(session);
  session.answer("good");
  // The second is undone before it is written: it is never queued, or queued and taken back.
  session.undo();
  expect(current(session)).toBe(second);
  await session.settled();
  expect(core.written[0]).toBe(`${first}:good`);
  const [after] = (await core.decks(today())).decks;
  expect(after?.due).toBe((before[0]?.due ?? 0) - 1);
  expect(after?.reviewedToday).toBe((before[0]?.reviewedToday ?? 0) + 1);
});

/** A fake whose calls to queue an answer come back in the opposite order, as calls sent together may. */
class ReorderingCore extends FakeCore {
  #wait = 40;

  override async review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued> {
    const ms = this.#wait;
    this.#wait = Math.max(0, this.#wait - 10);
    await new Promise((resolve) => setTimeout(resolve, ms));
    return super.review(prompt, grade, mode, durationMs);
  }
}

test("answering_faster_than_the_disk_keeps_order", async () => {
  const core = new ReorderingCore({ specs: SPECS });
  const session = await started(core);
  const shown: string[] = [];
  for (let i = 0; i < 4; i += 1) {
    shown.push(current(session));
    session.answer(i % 2 === 0 ? "good" : "hard");
  }
  await session.settled();
  expect(core.answersWritten).toEqual(shown.map((s, i) => `${s}:${i % 2 === 0 ? "good" : "hard"}`));
  expect(session.saving).toBe("idle");
});

test("a card gone mid-session is dropped quietly", async () => {
  const core = new SlowCore({ specs: [{ name: "Basics", collection: null, cards: 0, due: 0, mastered: 0, reviewedToday: 0 }] });
  const deck = core.deckNamed("Basics") ?? "";
  const ids = Array.from({ length: 6 }, (_, i) => core.addCard(deck, "basic", `Q${String(i)}`, `A${String(i)}`));
  const front = (i: number) => `${ids[i] ?? ""}/front`;
  const session = await started(core);
  expect(session.left).toBe(6);
  session.answer("again");
  core.deleteCard(ids[1] ?? "");
  expect(current(session)).toBe(front(1));
  session.answer("good");
  session.answer("good");
  await session.settled();
  expect(session.saving).toBe("idle");
  expect(core.written).toEqual([`${front(0)}:again`, `${front(2)}:good`]);
  expect(session.summary.answered).toBe(2);
  expect(session.left).toBe(4);
  // A forgotten card that goes is not asked again either.
  expect(current(session)).toBe(front(3));
  session.answer("again");
  core.deleteCard(ids[3] ?? "");
  expect(session.left).toBe(4);
  await session.settled();
  expect(session.left).toBe(3);
  expect(await answerAll(session, "good")).toEqual([front(0), front(4), front(5)]);
  // Cards 0, 2, 4 and 5; the two that went don't count.
  expect(session.summary.answered).toBe(4);
});

test("a failed write is kept and retried", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core);
  const first = current(session);
  core.failWrites(true);
  session.answer("good");
  await vi.waitFor(() => {
    expect(session.saving).toBe("failed");
  });
  core.failWrites(false);
  // The next answer tries again, first things first.
  const second = current(session);
  session.answer("hard");
  await session.settled();
  expect(core.written).toEqual([`${first}:good`, `${second}:hard`]);
  // Or "Try again" does.
  const third = current(session);
  core.failWrites(true);
  session.answer("easy");
  await vi.waitFor(() => {
    expect(session.saving).toBe("failed");
  });
  core.failWrites(false);
  session.retry();
  await session.settled();
  expect(core.written).toEqual([`${first}:good`, `${second}:hard`, `${third}:easy`]);
  expect(session.saving).toBe("idle");
});

test("a page read while answers can't be saved says they wait, and comes once Try again saves them", async () => {
  const core = new FakeCore({ specs: SPECS });
  const session = await started(core);
  core.failWrites(true);
  for (let i = 0; i < PAGE && session.current; i += 1) {
    session.answer("good");
  }
  await vi.waitFor(() => {
    expect(session.readFailed).toBe(true);
  });
  // Read on, the page would offer the cards just answered again.
  expect([session.current, session.done]).toEqual([null, false]);
  expect(session.waiting?.answers).toBeGreaterThan(0);
  core.failWrites(false);
  await session.retry();
  expect(session.current).not.toBeNull();
  expect([session.readFailed, session.waiting]).toEqual([false, null]);
  await session.settled();
  expect(core.answersWritten).toHaveLength(PAGE);
});

test("a session begun again keeps what it has, whatever an earlier start reads after", async () => {
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  let reads = 0;
  class Gated extends FakeCore {
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      reads += 1;
      if (reads === 1) {
        await held;
      }
      return super.study(q, after, limit);
    }
  }
  const core = new Gated({ specs: SPECS });
  const session = new Session(core);
  const first = session.start(query());
  await session.start(query());
  session.answer("good");
  // The first start's reads land only now: the session begun after stands.
  release();
  await first;
  expect(session.summary.answered).toBe(1);
  await session.settled();
});

test("left counts what will be asked", async () => {
  const core = new FakeCore({ specs: SPECS });
  const [deck] = (await core.decks(today())).decks;
  const session = await started(core);
  expect(session.left).toBe((deck?.due ?? 0) + (deck?.new ?? 0));
  expect(session.summary.startMastered).toBe(deck?.mastered);
  const left = session.left;
  session.answer("good");
  expect(session.left).toBe(left - 1);
  session.answer("again");
  expect(session.left).toBe(left - 1);
  const skipped = current(session);
  session.skip();
  expect(session.left).toBe(left - 1);
  expect(current(session)).not.toBe(skipped);
  await answerAll(session, "easy");
  expect(session.left).toBe(0);
  expect(session.done).toBe(true);
  await session.settled();
  const [after] = (await core.decks(today())).decks;
  expect(session.summary.nowMastered).toBe(after?.mastered);
});

test("a deck's mastered count takes in the decks inside it", async () => {
  const core = new FakeCore({ specs: [...SPECS, { name: "Verbs", collection: null, cards: 20, due: 0, mastered: 7, reviewedToday: 0 }] });
  const ids = (await core.decks(today())).decks.map((d) => d.id);
  await core.moveDecks([ids[1] ?? ""], ids[0] ?? "", null);
  const session = new Session(core);
  await session.start({ scope: { kind: "deck", deck: ids[0] ?? "" }, mode: "flip", day: todayHere(), cards: null });
  expect(session.summary.startMastered).toBe(12);
});

test("practice grades right first time good", async () => {
  expect(practiceGrade(true)).toBe("good");
  expect(practiceGrade(false)).toBe("again");
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core, query("typed", 3));
  const missed = current(session);
  session.answer(practiceGrade(false));
  session.answer(practiceGrade(true));
  session.answer(practiceGrade(true));
  expect(current(session)).toBe(missed);
  session.answer(practiceGrade(true));
  expect(session.done).toBe(true);
  expect(session.summary).toMatchObject({ answered: 3, rightFirstTime: 2 });
  await session.settled();
  expect(core.written.filter((w) => w.startsWith(missed))).toEqual([`${missed}:again`, `${missed}:good`]);
});

test("a card can be answered out of turn", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core, query("match", 6));
  const board = session.upcoming(4);
  expect(board.map((p) => idOf(p.view.prompt))).toHaveLength(4);
  const [first, second, third] = board;
  if (!first || !second || !third) throw new Error("a short board");
  session.answer("good", third);
  session.answer("again", second);
  expect(session.left).toBe(5);
  expect(session.upcoming(6).map((p) => idOf(p.view.prompt))).not.toContain(idOf(third.view.prompt));
  // A forgotten one comes back later, after three others.
  expect(session.upcoming(6).filter((p) => p !== second && idOf(p.view.prompt) === idOf(second.view.prompt))).toHaveLength(1);
  // Something not in the pile isn't answered.
  session.answer("good", { ...first });
  expect(session.left).toBe(5);
  await session.settled();
  expect(core.written).toEqual([`${idOf(third.view.prompt)}:good`, `${idOf(second.view.prompt)}:again`]);
});

test("later pages follow the new day", async () => {
  const days: Day[] = [];
  class DayCore extends FakeCore {
    override study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      days.push(q.day);
      return super.study(q, after, limit);
    }
  }
  // Sydney's clocks go back the night after: a day 25 hours long.
  vi.useFakeTimers({ toFake: ["Date"], now: Date.parse("2026-04-04T12:00:00+11:00") });
  const first: Day = { zone: "Australia/Sydney", now: Date.now() };
  let day = first;
  const session = new Session(new DayCore({ specs: SPECS }), (ask) => ask(day));
  await session.start({ ...query(), day });
  day = { zone: "Australia/Sydney", now: Date.parse("2026-04-05T00:30:00+10:00") };
  await answerAll(session, "good", PAGE - AHEAD_AT);
  await vi.waitFor(() => {
    expect(days).toHaveLength(2);
  });
  expect(days).toEqual([first, day]);
  expect(session.began).toBeLessThanOrEqual(performance.now());
});

test("a card set aside is never asked or graded again", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core);
  const forgotten = current(session);
  session.answer("again");
  // Its copy waits three cards on.
  const copy = session.upcoming(4)[3];
  expect(copy && idOf(copy.view.prompt)).toBe(forgotten);
  const left = session.left;
  const answered = session.summary.answered;
  session.drop(copy);
  expect(session.left).toBe(left - 1);
  expect(session.summary.answered).toBe(answered);
  const later = await answerAll(session, "good");
  expect(later).not.toContain(forgotten);
  await session.settled();
  // Only the answer given before it was set aside was written.
  expect(core.written.filter((w) => w.startsWith(`${forgotten}:`))).toEqual([`${forgotten}:again`]);
});

test("a skipped card comes back after every other card, pages not yet read included", async () => {
  const session = await started(new FakeCore({ specs: SPECS }));
  expect(session.left).toBeGreaterThan(PAGE);
  const skipped = current(session);
  session.skip();
  expect(current(session)).not.toBe(skipped);
  const shown = await answerAll(session, "good");
  expect(shown.at(-1)).toBe(skipped);
  expect(shown.filter((s) => s === skipped)).toHaveLength(1);
});

test("left drops once the next page says unread cards were deleted", async () => {
  // Enough due for three pages, so the next page isn't the last.
  const core = new SlowCore({ specs: [{ name: "Spanish", collection: null, cards: 80, due: 70, mastered: 5, reviewedToday: 0 }] });
  const session = await started(core);
  const unread = (await core.study(query(), null, 500)).prompts.slice(PAGE).map((p) => p.view.prompt.card);
  expect(unread.length).toBeGreaterThan(2 * PAGE);
  const gone = [...new Set(unread)].slice(-3);
  for (const card of gone) {
    core.deleteCard(card);
  }
  const before = session.left;
  // Answer until the next page has been read.
  const reads = core.reads.length;
  for (let i = 0; i < PAGE && core.reads.length === reads; i += 1) {
    session.answer("good");
  }
  await vi.waitFor(() => {
    expect(session.ahead).toBeGreaterThan(AHEAD_AT);
  });
  const answered = session.summary.answered;
  expect(session.left).toBe(before - answered - unread.filter((c) => gone.includes(c)).length);
});

test("a deleted card's copy set aside by skip doesn't come back", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core);
  const forgotten = current(session);
  session.answer("again");
  for (let i = 0; i < 3; i += 1) {
    session.answer("good");
  }
  expect(current(session)).toBe(forgotten);
  session.skip();
  // Deleted before its answer lands: that answer is dropped, and so is its copy.
  core.deleteCard(forgotten.split("/")[0] ?? "");
  await session.settled();
  const later = await answerAll(session, "good");
  expect(later).not.toContain(forgotten);
});

test("undo doesn't bring back a card set aside", async () => {
  const core = new SlowCore({ specs: SPECS });
  const session = await started(core);
  session.answer("again");
  const copy = session.upcoming(4)[3];
  session.drop(copy);
  // Undo now would ask the card set aside again: it has nothing to undo instead.
  expect(session.canUndo).toBe(false);
});

/** A session over one deck of the cards given, every one new. */
async function sessionOf(cards: { kind: "basic" | "cloze"; front: string }[]): Promise<{ core: FakeCore; session: Session; ids: string[] }> {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Rivers", null);
  const ids = await core.addCards(
    deck,
    cards.map(({ kind, front }) => ({ kind, front, back: "", extra: "", choices: [] })),
  );
  return { core, session: await started(core), ids };
}

/** Edit card `id`'s front, and give the session what it now asks. */
async function editFront(core: FakeCore, session: Session, id: string, front: string): Promise<void> {
  const before = await core.cardForEdit(id);
  await core.editCard(id, before?.seen ?? "", { front });
  session.refreshCard(id, await core.studyCard(id, "flip"));
}

test("an edited card shows as changed where it waits", async () => {
  const { core, session, ids } = await sessionOf([
    { kind: "basic", front: "Longest river?" },
    { kind: "basic", front: "Widest river?" },
  ]);
  const [first, second] = ids as [string, string];
  expect(current(session)).toBe(`${first}/front`);
  const left = session.left;
  await editFront(core, session, first, "Longest river in Asia?");
  expect(session.current?.view.front).toBe("Longest river in Asia?");
  expect(session.left).toBe(left);
  // One not on screen changes too.
  await editFront(core, session, second, "Widest river in Asia?");
  session.answer("good");
  expect(session.current?.view.front).toBe("Widest river in Asia?");
});

test("a forgotten copy changes too, and undo still takes it back", async () => {
  const { core, session, ids } = await sessionOf([
    { kind: "basic", front: "One" },
    { kind: "basic", front: "Two" },
  ]);
  const [first] = ids as [string, string];
  const left = session.left;
  session.answer("again");
  expect(session.left).toBe(left);
  await editFront(core, session, first, "One, changed");
  expect(session.upcoming(2).map((p) => p.view.front)).toEqual(["Two", "One, changed"]);
  session.undo();
  expect(session.left).toBe(left);
  expect(session.upcoming(2).map((p) => p.view.front)).toEqual(["One, changed", "Two"]);
});

test("a prompt the edit removed is set aside", async () => {
  const { core, session, ids } = await sessionOf([{ kind: "cloze", front: "{{c1::Nile}} and {{c2::Amazon}}" }]);
  const [card] = ids as [string];
  expect(session.left).toBe(2);
  await editFront(core, session, card, "{{c1::Nile}} and the Amazon");
  expect(session.left).toBe(1);
  expect(current(session)).toBe(`${card}/c1`);
  expect(session.current?.view.front).toBe("{{c1::Nile}} and the Amazon");
});

test("a skipped card changes where it waits", async () => {
  const { core, session, ids } = await sessionOf([
    { kind: "basic", front: "One" },
    { kind: "basic", front: "Two" },
  ]);
  const [first] = ids as [string, string];
  session.skip();
  await editFront(core, session, first, "One, changed");
  session.answer("good");
  expect(session.current?.view.front).toBe("One, changed");
});

/** Another device uses `minutes` of the day: one answer a minute, the most one answer counts. */
async function usedElsewhere(core: FakeCore, minutes: number): Promise<void> {
  const prompts = (await core.study({ ...query(), ask: "allDue" }, null, minutes)).prompts;
  if (prompts.length < minutes) throw new Error("too few due");
  for (const p of prompts) core.answerElsewhere(p.view.prompt, "good", 60_000, Date.now());
}

test("past the daily time the session says so once and keeps asking what's due", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used the day's five minutes.
  await usedElsewhere(core, 5);
  const session = new Session(core);
  await session.start(query());
  await vi.waitFor(() => expect(session.current).not.toBeNull());
  expect(session.note).toBe("That's your 5 minutes. Keep going if you like.");
  session.answer("good");
  expect(session.note).toBeNull();
  expect(session.done).toBe(false);
});

/** A fake that holds each answer back from its queue until `let go` is called. */
class HeldAnswers extends FakeCore {
  #go: () => void = () => undefined;
  readonly #held = new Promise<void>((go) => (this.#go = go));

  override async review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued> {
    await this.#held;
    return super.review(prompt, grade, mode, durationMs);
  }

  letGo(): void {
    this.#go();
  }
}

test("the daily time is read once the session's last answers are queued", async () => {
  const core = new HeldAnswers({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used four of the day's five minutes.
  await usedElsewhere(core, 4);
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = new Session(core);
  await session.start(query());
  // Each answer here takes 40 seconds, so the offer's answers use the minute left.
  while (session.current) {
    now += 40_000;
    session.answer("good");
  }
  // The answers reach the core's queue only after the offer ran out.
  setTimeout(() => core.letGo(), 20);
  await vi.waitFor(() => expect(session.note).toBe("That's your 5 minutes. Keep going if you like."));
  expect(session.current).not.toBeNull();
});

test("a card put back while the rest of what's due is read stays in the session", async () => {
  let go: () => void = () => undefined;
  const held = new Promise<void>((resolve) => (go = resolve));
  class HeldMore extends FakeCore {
    holding = false;

    // The page is read at once, but arrives only once let go.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      const page = await super.study(q, after, limit);
      if (this.holding && q.ask === "allDue") await held;
      return page;
    }
  }
  const core = new HeldMore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  await usedElsewhere(core, 4);
  core.holding = true;
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = new Session(core);
  await session.start(query());
  let last = "";
  while (session.current) {
    last = current(session);
    now += 40_000;
    session.answer("good");
  }
  // The day's time is used, and the rest of what's due is being read: put the last one back.
  await new Promise((done) => setTimeout(done, 20));
  session.undo();
  expect(current(session)).toBe(last);
  go();
  await vi.waitFor(() => expect(session.note).not.toBeNull());
  expect(current(session)).toBe(last);
  expect(session.upcoming(PAGE + 1).filter((p) => idOf(p.view.prompt) === last)).toHaveLength(1);
});

test("a card put back while more than a page of what's due is read is counted once, and waits", async () => {
  let go: () => void = () => undefined;
  const held = new Promise<void>((resolve) => (go = resolve));
  let total: number | null = null;
  class HeldMore extends FakeCore {
    holding = false;

    // The page is read only once let go, so the answer taken back is due again.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      if (this.holding && q.ask === "allDue") await held;
      const page = await super.study(q, after, limit);
      if (this.holding && q.ask === "allDue") total = page.total;
      return page;
    }
  }
  const core = new HeldMore({ specs: [{ name: "Spanish", collection: null, cards: 60, due: 45, mastered: 5, reviewedToday: 0 }] });
  await core.setSetting("daily_minutes", "5");
  await usedElsewhere(core, 4);
  core.holding = true;
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = new Session(core);
  await session.start(query());
  let last = "";
  while (session.current) {
    last = current(session);
    now += 40_000;
    session.answer("good");
  }
  await new Promise((done) => setTimeout(done, 20));
  session.undo();
  // Alone in the session until the rest arrives, so it can't be skipped meanwhile.
  expect(session.canSkip).toBe(false);
  session.skip();
  expect(current(session)).toBe(last);
  go();
  await vi.waitFor(() => expect(session.note).not.toBeNull());
  // The page leaves it out, as the session holds it: it is asked once, and counted once in what's left.
  expect(total).toBeGreaterThan(PAGE);
  expect(session.left).toBe((total ?? 0) + 1);
  expect(current(session)).toBe(last);
  expect(session.upcoming(PAGE * 2).filter((p) => idOf(p.view.prompt) === last)).toHaveLength(1);
});

test("an offer done inside the daily time ends the session", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "60");
  const session = new Session(core);
  await session.start(query());
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) session.answer("good");
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(session.done).toBe(true);
  expect(session.note).toBeNull();
});

test("with minutes left when its cards run out, the session reads today's offer again and carries on (decision 109)", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  const first = (await core.today(todayHere())).offered.length;
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  const shown: string[] = [];
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      shown.push(current(session));
      // Quick answers: the offer priced each at 10 s or more.
      now += 3_000;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(session.done).toBe(true);
  expect(shown.length).toBeGreaterThan(first);
  expect(new Set(shown).size).toBe(shown.length);
  expect(session.note).toBeNull();
  // Done for today is true: today offers nothing more, and no card limit stopped it.
  expect(session.endedEarly).toBeNull();
  const after = await core.today(todayHere());
  expect(after.minutesLeft).toBeGreaterThan(0);
  expect(after.offered).toEqual([]);
});

/** Answers what the session asks, each taking `ms`, until it is done; what was shown, in order. */
async function answerTimed(session: Session, ms: number, clock: { now: number }): Promise<string[]> {
  const shown: string[] = [];
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      shown.push(current(session));
      clock.now += ms;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  return shown;
}

test("carrying on with minutes left never passes the session's card limit", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "30");
  const clock = { now: 0 };
  vi.spyOn(performance, "now").mockImplementation(() => clock.now);
  const session = await started(core, query("flip", 3));
  const shown = await answerTimed(session, 3_000, clock);
  expect(session.done).toBe(true);
  expect(shown).toHaveLength(3);
  // The rest waits for Home to offer: done for now, not for the day.
  expect((await core.today(todayHere())).minutesLeft).toBeGreaterThan(0);
  expect(session.endedEarly).toBe("limit");
});

test("a session that reaches its card limit as the daily time runs out ends there", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used four of the day's five minutes.
  await usedElsewhere(core, 4);
  const clock = { now: 0 };
  vi.spyOn(performance, "now").mockImplementation(() => clock.now);
  const session = await started(core, query("flip", 3));
  // The first page fills the limit, so the time is never read.
  const shown = await answerTimed(session, 40_000, clock);
  expect(session.done).toBe(true);
  expect(shown).toHaveLength(3);
  expect(session.note).toBeNull();
});

test("a session stopped at its card limit ends at once, without reading the day again", async () => {
  class Counted extends FakeCore {
    todays = 0;

    override async today(day: Day): Promise<Today> {
      this.todays += 1;
      return super.today(day);
    }
  }
  const core = new Counted({ specs: SPECS });
  await core.setSetting("daily_minutes", "30");
  const session = await started(core, query("flip", 3));
  const before = core.todays;
  for (let i = 0; i < 3; i += 1) session.answer("good");
  // Ending never waits on storage (decision 103): the session is done as its last card is answered.
  expect(session.done).toBe(true);
  expect(session.endedEarly).toBe("limit");
  await session.settled();
  expect(core.todays).toBe(before);
});

test("keep going past the daily time never passes the session's card limit", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used four of the day's five minutes.
  await usedElsewhere(core, 4);
  const clock = { now: 0 };
  vi.spyOn(performance, "now").mockImplementation(() => clock.now);
  const session = await started(core, query("flip", 8));
  // Today's offer holds 5 in the minute left; at 40 s each they use it, and "Keep going" asks only the 3 the limit leaves.
  expect(session.left).toBe(5);
  const notes = new Set<string>();
  const shown: string[] = [];
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.note) notes.add(session.note);
    if (session.current) {
      shown.push(current(session));
      clock.now += 40_000;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(notes).toEqual(new Set(["That's your 5 minutes. Keep going if you like."]));
  expect(session.done).toBe(true);
  expect(shown).toHaveLength(8);
  expect(new Set(shown).size).toBe(8);
  // Stopped by the limit as well as the time.
  expect(session.endedEarly).toBe("limit");
});

test("undo while today's offer is read again never ends the session with minutes left and prompts offered", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used four minutes and two seconds of the day's five.
  const elsewhere = (await core.study({ ...query(), ask: "allDue" }, null, 5)).prompts;
  elsewhere.forEach((p, i) => core.answerElsewhere(p.view.prompt, "good", i < 4 ? 60_000 : 2_000, Date.now()));
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  const press = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
  const first = session.left;
  let answered = 0;
  let undone = false;
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      await press();
      now += 4_000;
      session.answer("good");
      answered += 1;
      // The last card of the first carry-on: put back at once, as today's offer is read again.
      if (!undone && answered === first + 2) {
        undone = true;
        session.undo();
      }
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(undone).toBe(true);
  expect(session.done).toBe(true);
  const after = await core.today(todayHere());
  // Done means today offers nothing more, or its minutes are used.
  expect(after.minutesLeft === 0 || after.offered.length === 0).toBe(true);
});

test("a card put back and answered again while today's offer is read again still leaves the day read again", async () => {
  let entered: () => void = () => undefined;
  let go: () => void = () => undefined;
  class Held extends FakeCore {
    holding = false;

    // A first page read with the session's holdings is the offer read again: it says when it is asked, and arrives once let go.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      const page = await super.study(q, after, limit);
      if (this.holding && after === null && q.holding !== undefined) {
        this.holding = false;
        entered();
        await new Promise<void>((resolve) => (go = resolve));
      }
      return page;
    }
  }
  const core = new Held({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used four minutes and two seconds of the day's five.
  const elsewhere = (await core.study({ ...query(), ask: "allDue" }, null, 5)).prompts;
  elsewhere.forEach((p, i) => core.answerElsewhere(p.view.prompt, "good", i < 4 ? 60_000 : 2_000, Date.now()));
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  const first = session.left;
  let answered = 0;
  let raced = false;
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      now += 4_000;
      if (!raced && answered === first + 1) {
        // The last card of the first carry-on: put back at once, and answered again while the offer is read.
        raced = true;
        core.holding = true;
        const asked = new Promise<void>((resolve) => (entered = resolve));
        session.answer("good");
        session.undo();
        await asked;
        now += 4_000;
        session.answer("good");
        go();
      } else {
        session.answer("good");
      }
      answered += 1;
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(raced).toBe(true);
  expect(session.done).toBe(true);
  const after = await core.today(todayHere());
  // Done means today offers nothing more, or its minutes are used.
  expect(after.minutesLeft === 0 || after.offered.length === 0).toBe(true);
});

test("a session whose day can't be read again when its cards run out ends done for now, not for the day", async () => {
  class Unread extends FakeCore {
    todays = 0;

    // The session's first read of the day works; the one when its cards run out fails outright.
    override async today(day: Day): Promise<Today> {
      this.todays += 1;
      if (this.todays > 1) throw new Error("the library couldn't be read");
      return super.today(day);
    }
  }
  const core = new Unread({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      // Quick answers, so minutes are left when the offer runs out.
      now += 3_000;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(core.todays).toBe(2);
  expect(session.done).toBe(true);
  expect(session.endedEarly).toBe("unread");
});

test("a session whose minutes are used is done for the day, even if what's due past them can't be read", async () => {
  class NoMore extends FakeCore {
    // Everything due past the day's time fails to be read.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      if (q.ask === "allDue") throw new Error("the library couldn't be read");
      return super.study(q, after, limit);
    }
  }
  const core = new NoMore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      // Slow answers: the offer's cards use the day's minutes.
      now += 60_000;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(session.done).toBe(true);
  expect((await core.today(todayHere())).minutesLeft).toBe(0);
  expect(session.endedEarly).toBeNull();
});

test("a day left unread by one session, or by a read it left behind, isn't taken as unread by the next", async () => {
  let entered: () => void = () => undefined;
  let fail: () => void = () => undefined;
  class Planned extends FakeCore {
    /** What each next read of the day does: work, fail at once, or fail once let go; past the plan, they work. */
    plan: ("ok" | "fail" | "held")[] = [];

    override async today(day: Day): Promise<Today> {
      const next = this.plan.shift();
      if (next === "fail") throw new Error("the library couldn't be read");
      if (next === "held") {
        entered();
        await new Promise<void>((resolve) => (fail = resolve));
        throw new Error("the library couldn't be read");
      }
      return super.today(day);
    }
  }
  const core = new Planned({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = new Session(core);
  const answerAllTimed = async () => {
    for (let i = 0; i < 200 && !session.done; i += 1) {
      if (session.current) {
        now += 3_000;
        session.answer("good");
      }
      await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
    }
  };
  // The first session's read of the day when its cards run out fails.
  core.plan = ["ok", "fail"];
  await session.start(query("flip"));
  await answerAllTimed();
  expect(session.endedEarly).toBe("unread");
  // The second's is still failing when the session is started again.
  const asked = new Promise<void>((resolve) => (entered = resolve));
  core.plan = ["ok", "held"];
  await session.start(query("flip"));
  while (session.current) {
    now += 3_000;
    session.answer("good");
  }
  await asked;
  await session.start(query("flip"));
  fail();
  // The third runs out with its day read.
  await answerAllTimed();
  expect(session.done).toBe(true);
  expect(session.endedEarly).toBeNull();
});

test("a day read that fails after an Undo raced it is read again once the card put back is answered", async () => {
  let entered: () => void = () => undefined;
  let fail: () => void = () => undefined;
  class FailsOnce extends FakeCore {
    todays = 0;

    // The session's first read of the day works; the second, when its cards run out, fails once let go; the rest work.
    override async today(day: Day): Promise<Today> {
      this.todays += 1;
      if (this.todays === 2) {
        entered();
        await new Promise<void>((resolve) => (fail = resolve));
        throw new Error("the library couldn't be read");
      }
      return super.today(day);
    }
  }
  const core = new FailsOnce({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  const asked = new Promise<void>((resolve) => (entered = resolve));
  // Quick answers, so minutes are left when the offer runs out.
  while (session.current) {
    now += 3_000;
    session.answer("good");
  }
  await asked;
  // The last card is put back while the day is read, and the read then fails.
  session.undo();
  fail();
  await vi.waitFor(() => expect(session.current).not.toBeNull());
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      now += 3_000;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(core.todays).toBeGreaterThanOrEqual(3);
  expect(session.done).toBe(true);
  expect(session.endedEarly).toBeNull();
});

test("minutes used elsewhere between the day's read and its page are found by reading the day once more", async () => {
  class UsedBetween extends FakeCore {
    todays = 0;

    // The second read of the day, when the session's cards run out, still has minutes left; another device's answers
    // then use them before the page is read.
    override async today(day: Day): Promise<Today> {
      this.todays += 1;
      const found = await super.today(day);
      if (this.todays === 2) await usedElsewhere(this, 5);
      return found;
    }
  }
  const core = new UsedBetween({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  // Quick answers, so minutes are left when the offer runs out.
  while (session.current) {
    now += 3_000;
    session.answer("good");
  }
  await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  expect(core.todays).toBe(3);
  expect(session.note).toBe("That's your 5 minutes. Keep going if you like.");
  expect(session.current).not.toBeNull();
});

test("a day read that offers nothing more with minutes left ends the session without reading the day again", async () => {
  class NothingOffered extends FakeCore {
    todays = 0;
    empty = false;

    // Once the offer has run out, the day offers nothing more, and its first page is empty.
    override async today(day: Day): Promise<Today> {
      this.todays += 1;
      const found = await super.today(day);
      return this.empty ? { ...found, offered: [], byDeck: found.byDeck.map(([deck]): [string, number] => [deck, 0]) } : found;
    }

    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      if (this.empty && after === null && q.holding !== undefined) return { prompts: [], next: null, total: 0 };
      return super.study(q, after, limit);
    }
  }
  const core = new NothingOffered({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  core.empty = true;
  while (session.current) {
    now += 3_000;
    session.answer("good");
  }
  await vi.waitFor(() => expect(session.done).toBe(true));
  await session.settled();
  // Read when the cards ran out, offering nothing: not read once more.
  expect(core.todays).toBe(2);
  expect(session.endedEarly).toBeNull();
});

test("a day read once more that still finds nothing offered with minutes left ends the session", async () => {
  class EmptyPages extends FakeCore {
    todays = 0;
    empty = false;

    override async today(day: Day): Promise<Today> {
      this.todays += 1;
      return super.today(day);
    }

    // Once the offer has run out, every first page of today's offer comes back empty.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      if (this.empty && after === null && q.holding !== undefined) return { prompts: [], next: null, total: 0 };
      return super.study(q, after, limit);
    }
  }
  const core = new EmptyPages({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  core.empty = true;
  while (session.current) {
    now += 3_000;
    session.answer("good");
  }
  await vi.waitFor(() => expect(session.done).toBe(true));
  await session.settled();
  // Read when the cards ran out, then once more: never again.
  expect(core.todays).toBe(3);
  expect(session.endedEarly).toBeNull();
});

test("a card put back as Keep going is read doesn't take the session's last slot", async () => {
  let go: () => void = () => undefined;
  const held = new Promise<void>((resolve) => (go = resolve));
  let entered: () => void = () => undefined;
  const reading = new Promise<void>((resolve) => (entered = resolve));
  class HeldBefore extends FakeCore {
    holding = false;

    // Everything due is read only once let go, so an Undo meanwhile comes first.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      if (this.holding && q.ask === "allDue") {
        entered();
        await held;
      }
      return super.study(q, after, limit);
    }
  }
  const core = new HeldBefore({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  // Another device used four of the day's five minutes.
  await usedElsewhere(core, 4);
  core.holding = true;
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  // Today's offer holds 5 in the minute left, and "Keep going" has room for one more card.
  const session = await started(core, query("flip", 6));
  const shown = new Set<string>();
  while (session.current) {
    shown.add(current(session));
    now += 40_000;
    session.answer("good");
  }
  // The day's time is used, and Keep going is being read: put the last card back, then let the read go.
  await reading;
  session.undo();
  go();
  for (let i = 0; i < 200 && !session.done; i += 1) {
    if (session.current) {
      shown.add(current(session));
      now += 40_000;
      session.answer("good");
    }
    await vi.waitFor(() => expect(session.current !== null || session.done).toBe(true));
  }
  expect(shown.size).toBe(6);
  expect(session.endedEarly).toBe("limit");
});

test("a card put back while today's offer is read again stays in the session, once", async () => {
  let go: () => void = () => undefined;
  const held = new Promise<void>((resolve) => (go = resolve));
  class HeldAgain extends FakeCore {
    holding = false;

    // A first page read with the session's holdings is the offer read again: it arrives once let go.
    override async study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
      const page = await super.study(q, after, limit);
      if (this.holding && after === null && q.holding !== undefined) await held;
      return page;
    }
  }
  const core = new HeldAgain({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  core.holding = true;
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = new Session(core);
  await session.start(query());
  let last = "";
  for (let i = 0; i < 100 && session.current; i += 1) {
    last = current(session);
    now += 3_000;
    session.answer("good");
    await new Promise((done) => setTimeout(done, 0));
  }
  await new Promise((done) => setTimeout(done, 20));
  session.undo();
  expect(current(session)).toBe(last);
  go();
  await vi.waitFor(() => expect(session.left).toBeGreaterThan(1));
  expect(current(session)).toBe(last);
  expect(session.upcoming(PAGE + 1).filter((p) => idOf(p.view.prompt) === last)).toHaveLength(1);
});

test("with no daily time there is nothing to say", async () => {
  const session = new Session(new FakeCore({ specs: SPECS }));
  await session.start(query());
  expect(session.note).toBeNull();
});

test("on today's offer every card is asked once, a skipped one included, as later pages leave out what the session holds", async () => {
  const core = new FakeCore({ specs: SPECS });
  await core.setSetting("daily_minutes", "60");
  const offered = (await core.today(todayHere())).offered.map(idOf);
  expect(offered.length).toBeGreaterThan(PAGE);
  const session = await started(core);
  const skipped = current(session);
  session.skip();
  const shown = await answerAll(session, "good");
  expect([...shown].sort()).toEqual([...offered].sort());
  expect(shown.at(-1)).toBe(skipped);
  expect((await core.today(todayHere())).offered).toEqual([]);
});

test("today's time, checked while answers can't be saved, waits for Try again and is checked once then", async () => {
  class Counting extends FakeCore {
    todays = 0;
    override today(day: Parameters<FakeCore["today"]>[0]) {
      this.todays += 1;
      // Read on and on, the check never ends: stop answering, so the test does.
      return this.todays > 50 ? new Promise<never>(() => undefined) : super.today(day);
    }
  }
  const core = new Counting({ specs: [{ name: "S", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
  await core.setSetting("daily_minutes", "60");
  const session = await started(core);
  core.failWrites(true);
  for (let i = 0; i < 10 && session.current; i += 1) {
    session.answer("good");
  }
  await vi.waitFor(() => {
    expect(session.waiting).toEqual({ answers: 3, elsewhere: false, unlocked: 0 });
  });
  const read = core.todays;
  await new Promise((done) => setTimeout(done, 200));
  // Said once, and not read again until asked.
  expect([core.todays, session.readFailed, session.done]).toEqual([read, true, false]);
  core.failWrites(false);
  await session.retry();
  await session.settled();
  expect([core.todays, session.waiting, session.done]).toEqual([read + 1, null, true]);
});

/** A fake that notes how long each answer is said to have taken. */
class TimedAnswers extends FakeCore {
  readonly durations: number[] = [];

  override review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued> {
    this.durations.push(durationMs);
    return super.review(prompt, grade, mode, durationMs);
  }
}

/** Shows or hides the document, as switching apps or locking a phone does. */
function setSight(state: "visible" | "hidden"): void {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
  document.dispatchEvent(new Event("visibilitychange"));
}

test("time out of sight doesn't count toward an answer", async () => {
  const core = new TimedAnswers({ specs: SPECS });
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = await started(core);
  const stop = session.watchSight();
  try {
    // 2 s looking, an hour away, 3 s more: the answer took 5 s.
    now += 2_000;
    setSight("hidden");
    now += 3_600_000;
    setSight("visible");
    now += 3_000;
    session.answer("good");
    // Hidden on the next card and answered from a notification's return: only the time in sight counts.
    now += 1_000;
    setSight("hidden");
    now += 60_000;
    session.answer("good");
    // Once it stops watching, hiding pauses nothing.
    setSight("visible");
    stop();
    setSight("hidden");
    now += 7_000;
    setSight("visible");
    session.answer("good");
    await vi.waitFor(() => expect(core.durations).toEqual([5_000, 1_000, 7_000]));
  } finally {
    stop();
    setSight("visible");
  }
});

test("a session that finishes past midnight keeps the day the core counted at its finish", async () => {
  // Begun just before midnight in Sydney; its last answer comes just after.
  vi.useFakeTimers({ toFake: ["Date"], now: Date.parse("2026-12-12T23:55:00+11:00") });
  let day: Day = { zone: "Australia/Sydney", now: Date.now() };
  const session = new Session(new FakeCore({ specs: [{ name: "Capitals", collection: null, cards: 2, due: 2, mastered: 0, reviewedToday: 0 }] }), (ask) => ask(day));
  await session.start({ ...query(), day });
  expect(session.finishedOn).toBeNull();
  vi.setSystemTime(Date.parse("2026-12-13T00:05:00+11:00"));
  day = { zone: "Australia/Sydney", now: Date.now() };
  await answerAll(session, "good");
  await session.settled();
  expect(session.done).toBe(true);
  expect(session.finishedOn).toBe(Date.UTC(2026, 11, 13) / 86_400_000);
});

/** Answer what is shown with Good until the session is done or its next page can't be read. */
async function answerThrough(session: Session): Promise<void> {
  while (!session.done && !session.readFailed) {
    if (session.current) {
      session.answer("good");
      continue;
    }
    await vi.waitFor(() => {
      expect(session.current !== null || session.done || session.readFailed).toBe(true);
    });
  }
}

/** A session read through `library`, as Review reads it. */
function readThrough(core: FakeCore, library: Library): Session {
  return new Session(core, (ask) => library.askToday(ask));
}

test("a session whose device moves to a zone the core refuses reads its later pages and its finish in UTC", async () => {
  pinDeviceZone("Australia/Sydney");
  // More due than a page holds, so a later page is read after the move.
  const core = new FakeCore({ specs: [{ name: "Spanish", collection: null, cards: 30, due: 30, mastered: 0, reviewedToday: 0 }] });
  const library = new Library(core);
  await library.load();
  const session = readThrough(core, library);
  await library.askToday((day) => session.start({ ...query(), day }));
  // A flight lands before the library reads again.
  pinDeviceZone("Mars/Olympus_Mons");
  await answerThrough(session);
  await session.settled();
  expect(session.readFailed).toBe(false);
  expect(session.done).toBe(true);
  // The finish was read, so mastered counts as it now is.
  expect(session.finishedOn).not.toBeNull();
  expect(library.unknownZone).toBe("Mars/Olympus_Mons");
});

test("a session whose device moves to a zone the core refuses still says when its time is up", async () => {
  pinDeviceZone("Australia/Sydney");
  const core = new HeldAnswers({ specs: SPECS });
  await core.setSetting("daily_minutes", "5");
  const first = (await core.study({ ...query(), ask: "allDue" }, null, 1)).prompts[0];
  if (!first) throw new Error("no deck");
  // Another device used four of the day's five minutes.
  core.answerElsewhere(first.view.prompt, "good", 4 * 60_000, Date.now());
  const library = new Library(core);
  await library.load();
  let now = 0;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  const session = readThrough(core, library);
  await library.askToday((day) => session.start({ ...query(), day }));
  pinDeviceZone("Mars/Olympus_Mons");
  // Each answer takes 40 seconds, so the offer's answers use the minute left.
  while (session.current) {
    now += 40_000;
    session.answer("good");
  }
  setTimeout(() => core.letGo(), 20);
  await vi.waitFor(() => expect(session.note).toBe("That's your 5 minutes. Keep going if you like."));
  expect(session.current).not.toBeNull();
});
