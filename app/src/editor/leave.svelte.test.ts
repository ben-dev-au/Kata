// SPDX-License-Identifier: AGPL-3.0-or-later
// Leaving a card being edited: held while work isn't saved, with the step
// that resolves it; never held once the card is let go.
import { flushSync } from "svelte";
import { expect, test, vi } from "vitest";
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

test("something typed that can't be saved holds a leave, and leaving anyway still saves the rest", async () => {
  const router = new Router();
  router.push("editor", { id: "c" });
  let discarded = false;
  let stray = $state<string | null>("A tag isn't saved.");
  const saver = { ...saverIn("saved"), discard: () => ((discarded = true), Promise.resolve()) } as unknown as CardSaver;
  const guard = new LeaveGuard(saver, null, { why: () => stray, leave: "Leave without that tag", drop: () => (stray = null) });
  const stop = guard.attach(router);
  expect(router.back()).toBe(false);
  expect(guard.held).toBe("A tag isn't saved.");
  // Shortened: the question goes.
  stray = null;
  flushSync();
  expect(guard.held).toBeNull();
  stray = "A tag isn't saved.";
  expect(router.back()).toBe(false);
  expect(guard.leaveWords).toBe("Leave without that tag");
  guard.leaveAnyway();
  await vi.waitFor(() => expect(router.current.page).toBe("home"));
  // The card's own changes are saved as on any leave: only what can't be is dropped.
  expect(discarded).toBe(false);
  expect(guard.released).toBe(false);
  stop();
});

test("a save that fails while leaving without a tag keeps the page, and a later tag holds afresh", async () => {
  const router = new Router();
  router.push("editor", { id: "c" });
  let stray = $state<string | null>("A tag isn't saved.");
  let state = $state<SaveState>("waiting");
  let fails = true;
  const saver = {
    get state() {
      return state;
    },
    flush: () => ((state = fails ? "failed" : "saved"), Promise.resolve()),
    dispose: () => undefined,
    discard: () => Promise.resolve(),
  } as unknown as CardSaver;
  const guard = new LeaveGuard(saver, null, { why: () => stray, leave: "Leave without that tag", drop: () => (stray = null) });
  const stop = guard.attach(router);
  expect(router.back()).toBe(false);
  guard.leaveAnyway();
  await vi.waitFor(() => expect(guard.held).toBe("This edit isn't saved: try saving again first."));
  expect(guard.leaveWords).toBe("Leave without saving");
  expect(router.current.page).toBe("editor");
  // Saved after all, and another tag too long is typed: it is asked about too.
  fails = false;
  await saver.flush();
  flushSync();
  stray = "Another tag isn't saved.";
  expect(router.back()).toBe(false);
  expect(guard.held).toBe("Another tag isn't saved.");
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
