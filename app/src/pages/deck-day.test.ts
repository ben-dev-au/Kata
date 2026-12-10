// SPDX-License-Identifier: AGPL-3.0-or-later
// A deck's page reads today's offer for the day its counts were read for,
// so the two never show different days, as after waking from sleep with a
// read that failed.
import { onTestFinished, expect, test, vi } from "vitest";
import type { Day, DeckList, Today } from "../core/api";
import { FakeCore } from "../core/fake";
import { mountApp, reduceMotion } from "../test-app";

reduceMotion();

/** A core that records the day each successful deck read, and each read of today, asked for. */
class DayCore extends FakeCore {
  readonly counted: Day[] = [];
  readonly offered: Day[] = [];

  override async decks(day: Day): Promise<DeckList> {
    const read = await super.decks(day);
    this.counted.push(day);
    return read;
  }

  override today(day: Day): Promise<Today> {
    this.offered.push(day);
    return super.today(day);
  }
}

test("a deck's page reads today for the day its counts are for", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  onTestFinished(() => {
    vi.useRealTimers();
  });
  const core = new DayCore({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
  const app = await mountApp(core);
  onTestFinished(() => app.close());
  app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
  await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
  await vi.waitFor(() => expect(core.offered.length).toBeGreaterThan(0));
  // Woken a day later, and the read on coming back fails: the counts stay yesterday's.
  vi.setSystemTime(Date.now() + 26 * 3_600_000);
  core.failLists(true);
  const asked = core.offered.length;
  window.dispatchEvent(new Event("focus"));
  await vi.waitFor(() => expect(core.offered.length).toBeGreaterThan(asked));
  expect(core.offered.at(-1)).toEqual(core.counted.at(-1));
});
