// SPDX-License-Identifier: AGPL-3.0-or-later
// Leaving a card being edited: held while work isn't saved, with the step
// that resolves it; never held once the card is let go.
import { expect, test } from "vitest";
import { Router } from "../nav/router.svelte";
import { LeaveGuard } from "./leave.svelte";
import type { CardSaver, SaveState } from "./saver.svelte";

function saverIn(state: SaveState): CardSaver {
  return { state, flush: () => Promise.resolve(), dispose: () => undefined } as unknown as CardSaver;
}

test("leaving is held, saying what to do, only while work isn't saved", async () => {
  const left: string[] = [];
  for (const [state, says] of [
    ["changedElsewhere", "choose which version to keep first"],
    ["failed", "try saving again first"],
    ["gone", "add it as a new card first"],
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
