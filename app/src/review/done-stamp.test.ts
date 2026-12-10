// SPDX-License-Identifier: AGPL-3.0-or-later
// The Done stamp carries the core's date for today, not one worked out
// from the device's clock: the two can differ around midnight.
import { flushSync, mount, unmount } from "svelte";
import { expect, test, vi } from "vitest";
import Done from "./Done.svelte";

test("the done stamp shows the core's date", () => {
  // The device's clock reads 6 December; the core counts 7 December.
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 6, 23, 45) });
  try {
    const target = document.createElement("div");
    const summary = { answered: 3, rightFirstTime: 3, startMastered: 0, nowMastered: 0 };
    const date = Date.UTC(2026, 11, 7) / 86_400_000;
    const shown = mount(Done, { target, props: { practice: false, everyDeck: true, name: "Today", summary, minutes: 1, next: null, date, reduced: true } });
    flushSync();
    expect(target.textContent).toContain("DONE 7 DEC");
    expect(target.textContent).not.toContain("6 DEC");
    void unmount(shown);
  } finally {
    vi.useRealTimers();
  }
});
