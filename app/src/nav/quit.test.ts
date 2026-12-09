// SPDX-License-Identifier: AGPL-3.0-or-later
// Quitting while writes still wait (decision 99): the quit is held, and the
// dialog says how many are still saving, with Try again and Quit anyway.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { CoreError } from "../core/api";
import { FakeCore } from "../core/fake";
import { NOT_KEPT, NOT_YET, QuitGuard, stillSaving } from "./quit.svelte";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

test("the dialog names what is still saving, one or many, by kind", () => {
  expect(stillSaving({ answers: 1, edits: 0, undos: 0 })).toBe("Still saving 1 answer");
  expect(stillSaving({ answers: 3, edits: 0, undos: 0 })).toBe("Still saving 3 answers");
  expect(stillSaving({ answers: 0, edits: 1, undos: 0 })).toBe("Still saving 1 card edit");
  expect(stillSaving({ answers: 0, edits: 2, undos: 0 })).toBe("Still saving 2 card edits");
  expect(stillSaving({ answers: 2, edits: 1, undos: 0 })).toBe("Still saving 3 changes");
  expect(stillSaving({ answers: 0, edits: 0, undos: 1 })).toBe("Still saving 1 change");
  expect(stillSaving({ answers: 1, edits: 0, undos: 1 })).toBe("Still saving 2 changes");
});

/** A made-up library with one card, answered while saving fails, then asked to quit. */
async function heldQuit(): Promise<{ core: FakeCore; guard: QuitGuard; stop: () => void }> {
  const core = new FakeCore({ specs: [{ name: "Capitals", collection: null, cards: 1, due: 1, mastered: 0, reviewedToday: 0 }] });
  const guard = new QuitGuard(core);
  const stop = guard.watch();
  const [row] = (await core.browse({ text: "", deck: null, state: null }, null, 1)).rows;
  core.failWrites(true);
  await core.review({ card: row?.id ?? "", key: "front" }, "good", "flip", 1_000);
  await core.review({ card: row?.id ?? "", key: "front" }, "easy", "flip", 1_000);
  await vi.advanceTimersByTimeAsync(0);
  expect(guard.held).toBeNull();
  await core.requestQuit();
  await vi.advanceTimersByTimeAsync(0);
  return { core, guard, stop };
}

test("a quit held with writes left opens the dialog with what is left", async () => {
  const { core, guard, stop } = await heldQuit();
  expect(guard.held).toEqual({ answers: 2, edits: 0, undos: 0 });
  expect(core.gone).toBe(false);
  stop();
});

test("try again while saving still fails keeps the dialog, and says so", async () => {
  const { core, guard, stop } = await heldQuit();
  await guard.tryAgain();
  expect(guard.held).toEqual({ answers: 2, edits: 0, undos: 0 });
  expect(guard.problem).toBe(NOT_YET);
  expect(core.gone).toBe(false);
  stop();
});

test("try again once saving works writes everything, and the app goes", async () => {
  const { core, guard, stop } = await heldQuit();
  core.failWrites(false);
  await guard.tryAgain();
  expect(guard.held).toBeNull();
  expect(core.gone).toBe(true);
  expect(core.answersWritten).toHaveLength(2);
  stop();
});

test("both answers wait while one is under way", async () => {
  const { core, guard, stop } = await heldQuit();
  core.failWrites(false);
  const retried = vi.spyOn(core, "retryQuit");
  const kept = vi.spyOn(core, "quitAnyway");
  const trying = guard.tryAgain();
  expect(guard.busy).toBe(true);
  await guard.tryAgain();
  await guard.quitAnyway();
  await trying;
  expect(retried).toHaveBeenCalledTimes(1);
  expect(kept).not.toHaveBeenCalled();
  expect(guard.busy).toBe(false);
  stop();
});

test("quit anyway keeps what is left, and the app goes", async () => {
  const { core, guard, stop } = await heldQuit();
  await guard.quitAnyway();
  expect(guard.held).toBeNull();
  expect(core.gone).toBe(true);
  expect(core.kept?.map((w) => w.kind)).toEqual(["review", "review"]);
  stop();
});

test("quit anyway that can't keep them keeps the dialog, and says so", async () => {
  const { core, guard, stop } = await heldQuit();
  vi.spyOn(core, "quitAnyway").mockRejectedValue(new CoreError({ kind: "failed", message: "disk full" }));
  await guard.quitAnyway();
  expect(guard.held).toEqual({ answers: 2, edits: 0, undos: 0 });
  expect(guard.problem).toBe(NOT_KEPT);
  stop();
});

test("a quit with nothing left goes at once, with no dialog", async () => {
  const core = new FakeCore({ specs: [] });
  const guard = new QuitGuard(core);
  const stop = guard.watch();
  await core.requestQuit();
  await vi.advanceTimersByTimeAsync(0);
  expect(core.gone).toBe(true);
  expect(guard.held).toBeNull();
  stop();
});
