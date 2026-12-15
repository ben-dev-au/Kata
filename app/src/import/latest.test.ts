// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { Latest } from "./latest";

/** A promise settled by hand. */
function later<T>(): { promise: Promise<T>; settle: (value: T) => void; fail: () => void } {
  let settle: (value: T) => void = () => undefined;
  let fail: () => void = () => undefined;
  const promise = new Promise<T>((yes, no) => {
    settle = yes;
    fail = () => no(new Error("made-up failure"));
  });
  return { promise, settle, fail };
}

test("a_slow_reply_never_lands_over_a_later_one", async () => {
  const latest = new Latest();
  const shown: string[] = [];
  let failures = 0;
  const first = later<string>();
  const second = later<string>();
  latest.run(first.promise, (v) => shown.push(v), () => (failures += 1));
  latest.run(second.promise, (v) => shown.push(v), () => (failures += 1));
  second.settle("B");
  first.settle("A");
  await Promise.allSettled([first.promise, second.promise]);
  expect(shown).toEqual(["B"]);

  const third = later<string>();
  latest.run(third.promise, (v) => shown.push(v), () => (failures += 1));
  latest.cancel();
  third.fail();
  await Promise.allSettled([third.promise]);
  expect(failures).toBe(0);
});
