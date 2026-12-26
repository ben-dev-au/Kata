// SPDX-License-Identifier: AGPL-3.0-or-later
// Leaving a card being edited: held while work isn't saved, with the step
// that resolves it; never held once the card is let go.
import { flushSync } from "svelte";
import { expect, test, vi } from "vitest";
import { Router } from "../nav/router.svelte";
import { ImagesInFlight } from "./images";
import { LeaveGuard, type Stray } from "./leave.svelte";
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

/** The editor's page over a deck's, and a guard whose card and image are done when told. */
function waiting(stray: Stray | null) {
  const router = new Router();
  router.push("deck", { id: "d" });
  router.push("editor", { id: "c" });
  const images = new ImagesInFlight();
  let kept: () => void = () => undefined;
  const image = () => void images.track(new Promise<void>((resolve) => (kept = resolve)));
  let written: () => void = () => undefined;
  const saver = { ...saverIn("saved"), flush: () => new Promise<void>((resolve) => (written = resolve)) } as unknown as CardSaver;
  const guard = new LeaveGuard(saver, images, stray);
  return { router, guard, image, stop: guard.attach(router), keep: () => kept(), write: () => written() };
}

/** Long enough for everything already resolved to have run on. */
const settled = () => new Promise((resolve) => setTimeout(resolve));

test("back pressed twice while an image is kept goes back once", async () => {
  const { router, image, keep, write, stop } = waiting(null);
  image();
  expect(router.back()).toBe(false);
  expect(router.back()).toBe(false);
  keep();
  await settled();
  write();
  await settled();
  expect(router.current.page).toBe("deck");
  stop();
});

test("a leave asked for while another waits for its save takes its place", async () => {
  let stray = $state<string | null>("A tag isn't saved.");
  const { router, guard, write, stop } = waiting({ why: () => stray, leave: "Leave without that tag", drop: () => (stray = null) });
  expect(router.back()).toBe(false);
  guard.leaveAnyway();
  await settled();
  // Pressed again meanwhile: with nothing more to save it goes at once, and the first adds no second step.
  router.back();
  expect(router.current.page).toBe("deck");
  write();
  await settled();
  expect(router.current.page).toBe("deck");
  stop();
});

test("a later question about leaving isn't replaced by an earlier leave's save", async () => {
  let stray = $state<string | null>("A tag isn't saved.");
  const { router, guard, write, stop } = waiting({ why: () => stray, leave: "Leave without that tag", drop: () => (stray = null) });
  expect(router.back()).toBe(false);
  guard.leaveAnyway();
  await settled();
  stray = "Another tag isn't saved.";
  router.go("stats");
  write();
  await settled();
  expect(guard.held).toBe("Another tag isn't saved.");
  guard.leaveAnyway();
  await settled();
  write();
  await settled();
  // Where it was last asked to go.
  expect(router.place).toBe("stats");
  stop();
});

test("pages moved beneath a review don't call off its Done, and leaving without saving does", async () => {
  const { router, guard, write, stop } = waiting(null);
  // Another app asks for a card while Done waits: the two don't compete.
  const done = guard.finish(() => undefined);
  await settled();
  router.back();
  write();
  expect(await done).toBe(true);
  // Left without saving meanwhile: that Done closes nothing opened since.
  const late = guard.finish(() => undefined);
  await settled();
  guard.leaveAnyway();
  write();
  expect(await late).toBe(false);
  stop();
});

test("a leave that waits for an image takes the place of one already asked about", async () => {
  let stray = $state<string | null>("A tag isn't saved.");
  const { router, guard, image, keep, write, stop } = waiting({ why: () => stray, leave: "Leave without that tag", drop: () => (stray = null) });
  expect(router.back()).toBe(false);
  image();
  router.go("stats");
  // Its own question comes once the image is in.
  expect(guard.held).toBeNull();
  keep();
  await settled();
  write();
  await settled();
  expect(guard.held).toBe("A tag isn't saved.");
  guard.leaveAnyway();
  await settled();
  write();
  await settled();
  expect(router.place).toBe("stats");
  stop();
});

test("an image pasted while Done saves doesn't take its place in asking", async () => {
  let state = $state<SaveState>("waiting");
  const images = new ImagesInFlight();
  let written: () => void = () => undefined;
  let kept: () => void = () => undefined;
  const saver = { ...saverIn("waiting"), flush: () => new Promise<void>((resolve) => (written = resolve)) } as unknown as CardSaver;
  Object.defineProperty(saver, "state", { get: () => state });
  const guard = new LeaveGuard(saver, images);
  const stop = guard.attach(new Router());
  let left = false;
  const done = guard.finish(() => (left = true));
  await settled();
  void images.track(new Promise<void>((resolve) => (kept = resolve)));
  state = "changedElsewhere";
  written();
  expect(await done).toBe(false);
  kept();
  await settled();
  written();
  await settled();
  expect(left).toBe(false);
  expect(guard.held).toBe("This edit isn't saved: choose which version to keep first.");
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
