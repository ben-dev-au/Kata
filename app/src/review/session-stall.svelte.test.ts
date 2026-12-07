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

  override study(q: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    if (after === null) {
      return super.study(q, after, limit);
    }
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
