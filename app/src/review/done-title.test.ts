// SPDX-License-Identifier: AGPL-3.0-or-later
// The end of a session over every deck says the day is done only when it
// was shown to be: one that ended early is done for now.
import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import Done from "./Done.svelte";

function titleOf(early: boolean, everyDeck = true): string | undefined {
  const target = document.createElement("div");
  const summary = { answered: 3, rightFirstTime: 3, startMastered: 0, nowMastered: 0 };
  const shown = mount(Done, { target, props: { practice: false, everyDeck, early, name: "Today", summary, minutes: 1, next: null, date: null, reduced: true } });
  flushSync();
  const title = target.querySelector("h2")?.textContent;
  void unmount(shown);
  return title;
}

test("a session over every deck that ran out is done for today", () => {
  expect(titleOf(false)).toBe("Done for today");
});

test("one that ended early is done for now", () => {
  expect(titleOf(true)).toBe("Done for now");
});

test("one over a single deck is done for now", () => {
  expect(titleOf(false, false)).toBe("Done for now");
});
