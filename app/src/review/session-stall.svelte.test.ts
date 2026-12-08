// SPDX-License-Identifier: AGPL-3.0-or-later
// What a screen sees when the last page is read after the pile ran out:
// done, or a page that couldn't be read and can be tried again.
import { flushSync } from "svelte";
import { expect, test, vi } from "vitest";
import type { StudyMode, StudyPage, StudyQuery } from "../core/api";
import { FakeCore, type DeckSpec } from "../core/fake";
import { Session } from "./session.svelte";

const SPECS: DeckSpec[] = [{ name: "Spanish", collection: null, cards: 30, due: 10, mastered: 5, reviewedToday: 0 }];

function today(): number {
  const day = new Date();
  day.setHours(0, 0, 0, 0);
  return day.getTime();
}

/** A core whose later pages wait until the test answers them. */
class LateCore extends FakeCore {
  answer: (page: StudyPage | Error) => void = () => undefined;
  /** The page asked for and not yet answered. */
  asked: { q: StudyQuery; after: string; limit: number } | null = null;

  /** Answer the page asked for as the library would. */
  async release(): Promise<void> {
    const asked = this.asked;
    if (!asked) throw new Error("no page asked for");
    this.answer(await super.study(asked.q, asked.after, asked.limit));
  }

  override study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    if (after === null) {
      return super.study(q, after, limit);
    }
    this.asked = { q, after, limit };
    return new Promise((resolve, reject) => {
      this.answer = (page) => {
        if (page instanceof Error) {
          reject(page);
        } else {
          resolve(page);
        }
      };
    });
  }
}

async function emptied(core: LateCore): Promise<{ session: Session; seen: { done: boolean; failed: boolean }[]; stop: () => void }> {
  const session = new Session(core);
  const mode: StudyMode = "flip";
  await session.start({ scope: { kind: "all" }, mode, dayStart: today(), cards: null });
  const seen: { done: boolean; failed: boolean }[] = [];
  const stop = $effect.root(() => {
    $effect(() => {
      seen.push({ done: session.done, failed: session.readFailed });
    });
  });
  for (let i = 0; i < 100 && session.current; i += 1) {
    session.answer("good");
  }
  flushSync();
  expect(session.current).toBeNull();
  return { session, seen, stop };
}

test("an empty last page read after the pile ran out ends the session", async () => {
  const core = new LateCore({ specs: SPECS });
  const { seen, stop } = await emptied(core);
  core.answer({ prompts: [], next: null, total: null });
  await vi.waitFor(() => {
    flushSync();
    expect(seen.at(-1)?.done).toBe(true);
  });
  stop();
});

test("a page that can't be read after the pile ran out says so, and is tried again", async () => {
  const core = new LateCore({ specs: SPECS });
  const { session, seen, stop } = await emptied(core);
  core.answer(new Error("locked"));
  await vi.waitFor(() => {
    flushSync();
    expect(seen.at(-1)).toEqual({ done: false, failed: true });
  });
  session.retry();
  core.answer({ prompts: [], next: null, total: null });
  await vi.waitFor(() => {
    flushSync();
    expect(seen.at(-1)).toEqual({ done: true, failed: false });
  });
  stop();
});

test("skip with only the card on screen read sets it aside for after the next page", async () => {
  const core = new LateCore({ specs: SPECS });
  const session = new Session(core);
  await session.start({ scope: { kind: "all" }, mode: "flip", dayStart: today(), cards: null });
  // Answer until one card is read and the next page is still to come.
  for (let i = 0; i < 100 && session.ahead > 1; i += 1) {
    session.answer("good");
  }
  expect(session.ahead).toBe(1);
  expect(session.left).toBeGreaterThan(1);
  const skipped = session.current;
  session.skip();
  expect(session.current).not.toBe(skipped);
  await core.release();
  await vi.waitFor(() => {
    expect(session.current).not.toBeNull();
  });
  expect(session.current).not.toBe(skipped);
  const shown: (typeof skipped)[] = [];
  for (let i = 0; i < 100 && session.current; i += 1) {
    shown.push(session.current);
    session.answer("good");
  }
  expect(shown.at(-1)).toBe(skipped);
});

test("undo takes back a copy that skip set aside", async () => {
  const core = new LateCore({ specs: SPECS });
  const session = new Session(core);
  await session.start({ scope: { kind: "all" }, mode: "flip", dayStart: today(), cards: null });
  for (let i = 0; i < 100 && session.ahead > 1; i += 1) {
    session.answer("good");
  }
  const forgotten = session.current;
  session.answer("again");
  // Only its copy is read now, and the next page is still coming.
  expect(session.current?.view.prompt).toEqual(forgotten?.view.prompt);
  session.skip();
  session.undo();
  expect(session.current).toBe(forgotten);
  session.answer("good");
  await core.release();
  const shown: string[] = [];
  for (let i = 0; i < 100 && (session.current || !session.done); i += 1) {
    if (!session.current) {
      await vi.waitFor(() => {
        expect(session.current !== null || session.done).toBe(true);
      });
      continue;
    }
    shown.push(`${session.current.view.prompt.card}/${session.current.view.prompt.key}`);
    session.answer("good");
  }
  expect(shown).not.toContain(`${forgotten?.view.prompt.card ?? ""}/${forgotten?.view.prompt.key ?? ""}`);
});

test("skipped cards are asked while the next page can't be read", async () => {
  const core = new LateCore({ specs: SPECS });
  const session = new Session(core);
  await session.start({ scope: { kind: "all" }, mode: "flip", dayStart: today(), cards: null });
  for (let i = 0; i < 100 && session.ahead > 1; i += 1) {
    session.answer("good");
  }
  const skipped = session.current;
  session.skip();
  expect(session.current).toBeNull();
  core.answer(new Error("locked"));
  await vi.waitFor(() => {
    expect(session.current).toBe(skipped);
  });
});

test("skip works while pages remain past what was counted", async () => {
  const core = new LateCore({ specs: SPECS });
  const session = new Session(core);
  await session.start({ scope: { kind: "all" }, mode: "typed", dayStart: today(), cards: null });
  // Cards added elsewhere: more pages come than the first page counted.
  const deck = core.deckNamed("Spanish") ?? "";
  for (let i = 0; i < 60; i += 1) {
    core.addCard(deck, "basic", `Extra ${String(i)}`, `x${String(i)}`);
  }
  for (let i = 0; i < 100 && session.ahead > 1; i += 1) {
    session.answer("good");
  }
  await core.release();
  await vi.waitFor(() => {
    expect(session.ahead).toBeGreaterThan(1);
  });
  for (let i = 0; i < 100 && session.ahead > 1; i += 1) {
    session.answer("good");
  }
  // One card read, the next page still to come: skipping it is fine.
  expect(session.ahead).toBe(1);
  expect(session.canSkip).toBe(true);
  const skipped = session.current;
  session.skip();
  // The next page arrives and its first card is shown; the skipped one waits.
  await core.release();
  await vi.waitFor(() => {
    expect(session.current).not.toBeNull();
  });
  expect(session.current).not.toBe(skipped);
});
