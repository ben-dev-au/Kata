// SPDX-License-Identifier: AGPL-3.0-or-later
// A deck's course, saved from its settings page: every choice lands in the
// order made, even from a page closed and opened again, and the page shows
// the last choice until its own save has landed.
import { flushSync } from "svelte";
import { expect, test, vi } from "vitest";
import { FakeCore } from "../core/fake";
import { startOfDay } from "../nav/day";
import { mountApp, reduceMotion, type Mounted } from "../test-app";

reduceMotion();

const today = () => startOfDay(new Date()).getTime();

/** A fake whose course saves each wait until `release` lets the next one through. */
class HeldCore extends FakeCore {
  readonly saves: { assessments?: string[]; nice?: boolean }[] = [];
  #waiting: (() => void)[] = [];

  override async setDeckCourse(deckId: string, change: { assessments?: string[]; nice?: boolean }): Promise<void> {
    this.saves.push(change);
    await new Promise<void>((go) => this.#waiting.push(go));
    return super.setDeckCourse(deckId, change);
  }

  get held(): number {
    return this.#waiting.length;
  }

  release(): void {
    this.#waiting.shift()?.();
  }
}

const SPECS = [{ name: "Words", collection: null, cards: 3, due: 0, mastered: 0, reviewedToday: 0 }];

async function openSettings(app: Mounted): Promise<HTMLElement> {
  app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
  await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
  app.button(app.top(), "Deck settings").click();
  await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck-settings"));
  return app.top();
}

function addDate(app: Mounted, page: HTMLElement, date: string): void {
  const input = page.querySelector<HTMLInputElement>("input[type=date]");
  if (!input) throw new Error("no date field");
  input.value = date;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  app.button(page, "Add date").click();
  flushSync();
}

async function back(app: Mounted, to: string): Promise<void> {
  app.button(app.top(), "Back").click();
  await vi.waitFor(() => expect(app.top().dataset["page"]).toBe(to));
}

test("a date added on a page opened again keeps one still saving from before", async () => {
  const core = new HeldCore({ specs: SPECS });
  const app = await mountApp(core);
  let page = await openSettings(app);
  addDate(app, page, "2027-03-01");
  await vi.waitFor(() => expect(core.held).toBe(1));
  await back(app, "deck");
  await back(app, "home");
  page = await openSettings(app);
  // Still saving, but shown: the next date is added to it.
  expect(page.querySelectorAll("[data-assessment]")).toHaveLength(1);
  addDate(app, page, "2027-04-01");
  // It waits behind the old page's save, so it can't land first.
  await new Promise((done) => setTimeout(done, 20));
  expect(core.saves).toHaveLength(1);
  core.release();
  await vi.waitFor(() => expect(core.saves).toHaveLength(2));
  core.release();
  await vi.waitFor(async () => expect((await core.decks(today()))[0]?.assessments).toEqual(["2027-03-01", "2027-04-01"]));
  expect(core.saves.map((s) => s.assessments)).toEqual([["2027-03-01"], ["2027-03-01", "2027-04-01"]]);
  app.close();
});

test("nice to learn shows the last choice until that choice's own save lands", async () => {
  const core = new HeldCore({ specs: SPECS });
  const app = await mountApp(core);
  const page = await openSettings(app);
  const toggle = app.button(page, "Nice to learn");
  for (const pressed of ["true", "false", "true"]) {
    toggle.click();
    flushSync();
    expect(toggle.getAttribute("aria-pressed")).toBe(pressed);
  }
  // Each save lands, and the next is asked for: the last choice, not yet
  // saved, stays shown, even while the second says no.
  for (const asked of [2, 3]) {
    await vi.waitFor(() => expect(core.held).toBe(1));
    core.release();
    await vi.waitFor(() => expect(core.saves).toHaveLength(asked));
    flushSync();
    expect(toggle.getAttribute("aria-pressed"), `while save ${String(asked)} waits`).toBe("true");
  }
  core.release();
  await vi.waitFor(async () => expect((await core.decks(today()))[0]?.nice).toBe(true));
  app.close();
});
