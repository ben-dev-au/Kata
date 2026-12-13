// SPDX-License-Identifier: AGPL-3.0-or-later
// The Done stamp carries the core's date for the day the session finished,
// not one worked out from the device's clock: the two can differ around
// midnight. Once given, it stays while the card shows.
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
    const shown = mount(Done, { target, props: { practice: false, everyDeck: true, early: false, name: "Today", summary, minutes: 1, next: null, date, reduced: true } });
    flushSync();
    expect(target.textContent).toContain("DONE 7 DEC");
    expect(target.textContent).not.toContain("6 DEC");
    void unmount(shown);
  } finally {
    vi.useRealTimers();
  }
});

test("the next review's stamp shows the date the core counts it on", () => {
  // Due at 23:30 on the device's 7 December; the core, in its zone, counts it on the 8th.
  const at = new Date(2026, 11, 7, 23, 30).getTime();
  const localDay = Date.UTC(2026, 11, 8) / 86_400_000;
  const target = document.createElement("div");
  const summary = { answered: 3, rightFirstTime: 3, startMastered: 0, nowMastered: 0 };
  const shown = mount(Done, { target, props: { practice: false, everyDeck: true, early: false, name: "Today", summary, minutes: 1, next: { at, localDay }, date: localDay - 1, reduced: true } });
  flushSync();
  expect(target.querySelector("[data-next] [data-date-stamp]")?.textContent).toBe("TUE 8 DEC");
  void unmount(shown);
});

test("the done stamp takes the first date it is given and keeps it", () => {
  const target = document.createElement("div");
  const summary = { answered: 3, rightFirstTime: 3, startMastered: 0, nowMastered: 0 };
  const props = $state({ practice: false, everyDeck: true, early: false, name: "Today", summary, minutes: 1, next: null, date: null as number | null, reduced: true });
  const shown = mount(Done, { target, props });
  flushSync();
  const stamp = () => target.querySelector<HTMLElement>("[data-done-stamp]");
  // Unseen until its date is known, so its words never change once shown.
  expect(stamp()?.style.visibility).toBe("hidden");
  // The day the session finished, once read.
  props.date = Date.UTC(2026, 11, 13) / 86_400_000;
  flushSync();
  expect(stamp()?.style.visibility).toBe("");
  expect(stamp()?.textContent).toBe("DONE 13 DEC");
  // A midnight passing while the card shows leaves it.
  props.date = Date.UTC(2026, 11, 14) / 86_400_000;
  flushSync();
  expect(target.querySelector("[data-done-stamp]")?.textContent).toBe("DONE 13 DEC");
  void unmount(shown);
});
