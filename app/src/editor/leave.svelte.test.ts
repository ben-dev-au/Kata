// SPDX-License-Identifier: AGPL-3.0-or-later
// Leaving a card being edited: held while work isn't saved, with the step
// that resolves it; never held once the card is let go.
import { flushSync } from "svelte";
import { expect, test } from "vitest";
import { Router } from "../nav/router.svelte";
import { LeaveGuard } from "./leave.svelte";
import type { CardSaver, SaveState } from "./saver.svelte";

function saverIn(state: SaveState): CardSaver {
  return { state, flush: () => Promise.resolve(), dispose: () => undefined, discard: () => Promise.resolve() } as unknown as CardSaver;
}

test("leaving is held, saying what to do, only while work isn't saved", async () => {
  const left: string[] = [];
  for (const [state, says] of [
    ["changedElsewhere", "choose which version to keep first"],
    ["failed", "try saving again first"],
    ["gone", "add it as a new card first"],
    ["deckGone", "choose another deck first"],
  ] as const) {
    const guard = new LeaveGuard(saverIn(state));
    expect(await guard.finish(() => left.push(state))).toBe(false);
    expect(guard.held).toBe(`This edit isn't saved: ${says}.`);
  }
  for (const state of ["saved", "waiting", "saving"] as const) {
    const guard = new LeaveGuard(saverIn(state));
    expect(await guard.finish(() => undefined)).toBe(true);
    expect(guard.held).toBeNull();
  }
  expect(left).toEqual([]);
});

test("leave anyway goes, and the router no longer holds", () => {
  const router = new Router();
  router.push("editor", { id: "c" });
  const guard = new LeaveGuard(saverIn("failed"));
  const stop = guard.attach(router);
  expect(router.back()).toBe(false);
  expect(guard.held).toContain("try saving again first");
  guard.leaveAnyway();
  expect(router.current.page).toBe("home");
  expect(guard.held).toBeNull();
  stop();
});

class Saving {
  state = $state<SaveState>("failed");
  flush(): Promise<void> {
    return Promise.resolve();
  }
  dispose(): void {}
  discard(): Promise<void> {
    return Promise.resolve();
  }
}

test("once resolved, a held leave is dropped: it doesn't come back, and its old retry never runs", () => {
  const router = new Router();
  router.push("editor", { id: "c" });
  const saver = new Saving();
  const guard = new LeaveGuard(saver as unknown as CardSaver);
  const stop = guard.attach(router);
  expect(router.back()).toBe(false);
  expect(guard.held).not.toBeNull();
  saver.state = "saved";
  flushSync();
  expect(guard.held).toBeNull();
  // Failing again later doesn't bring back the old question,
  saver.state = "failed";
  flushSync();
  expect(guard.held).toBeNull();
  // and leaving anyway now doesn't replay the old Back.
  guard.leaveAnyway();
  expect(router.current.page).toBe("editor");
  stop();
});
