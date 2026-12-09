// SPDX-License-Identifier: AGPL-3.0-or-later
// A deck's course, saved from its settings page: every choice lands in the
// order made, even from a page closed and opened again, and the page shows
// the last choice until its own save has landed.
import { flushSync, mount, unmount } from "svelte";
import { afterAll, beforeAll, expect, test, vi } from "vitest";
import App from "../App.svelte";
import { FakeCore } from "../core/fake";
import { startOfDay } from "../nav/day";

// jsdom draws no animations: ask for reduced motion, so pages come and go at once.
const matchMedia = window.matchMedia.bind(window);
beforeAll(() => {
  const reduced = (media: string) => Object.assign(matchMedia(media), { matches: media.includes("reduce") });
  Object.defineProperty(window, "matchMedia", { configurable: true, value: reduced });
  Object.defineProperty(Document.prototype, "getAnimations", { configurable: true, value: () => [] });
});
afterAll(() => {
  Object.defineProperty(window, "matchMedia", { configurable: true, value: matchMedia });
  Reflect.deleteProperty(Document.prototype, "getAnimations");
});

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

async function started(core: FakeCore): Promise<{ target: HTMLElement; app: ReturnType<typeof mount> }> {
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(App, { target, props: { core } });
  await vi.waitFor(() => expect(target.querySelector("[data-deck]")).not.toBeNull());
  return { target, app };
}

function top(target: HTMLElement): HTMLElement {
  const page = target.querySelector<HTMLElement>("[data-top]");
  if (!page) throw new Error("no page on top");
  return page;
}

function button(within: HTMLElement, text: string): HTMLButtonElement {
  const found = [...within.querySelectorAll("button")].find((b) => b.textContent.trim() === text);
  if (!found) throw new Error(`no ${text} button`);
  return found;
}

async function openSettings(target: HTMLElement): Promise<HTMLElement> {
  target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
  await vi.waitFor(() => expect(top(target).dataset["page"]).toBe("deck"));
  button(top(target), "Deck settings").click();
  await vi.waitFor(() => expect(top(target).dataset["page"]).toBe("deck-settings"));
  return top(target);
}

function addDate(page: HTMLElement, date: string): void {
  const input = page.querySelector<HTMLInputElement>("input[type=date]");
  if (!input) throw new Error("no date field");
  input.value = date;
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  button(page, "Add date").click();
  flushSync();
}

async function back(target: HTMLElement, to: string): Promise<void> {
  button(top(target), "Back").click();
  await vi.waitFor(() => expect(top(target).dataset["page"]).toBe(to));
}

test("a date added on a page opened again keeps one still saving from before", async () => {
  const core = new HeldCore({ specs: SPECS });
  const { target, app } = await started(core);
  let page = await openSettings(target);
  addDate(page, "2027-03-01");
  await vi.waitFor(() => expect(core.held).toBe(1));
  await back(target, "deck");
  await back(target, "home");
  page = await openSettings(target);
  // Still saving, but shown: the next date is added to it.
  expect(page.querySelectorAll("[data-assessment]")).toHaveLength(1);
  addDate(page, "2027-04-01");
  // It waits behind the old page's save, so it can't land first.
  await new Promise((done) => setTimeout(done, 20));
  expect(core.saves).toHaveLength(1);
  core.release();
  await vi.waitFor(() => expect(core.saves).toHaveLength(2));
  core.release();
  await vi.waitFor(() => expect(core.saves).toHaveLength(2));
  await vi.waitFor(async () => expect((await core.decks(today()))[0]?.assessments).toEqual(["2027-03-01", "2027-04-01"]));
  expect(core.saves.map((s) => s.assessments)).toEqual([["2027-03-01"], ["2027-03-01", "2027-04-01"]]);
  void unmount(app);
  target.remove();
});

test("nice to learn shows the last choice until that choice's own save lands", async () => {
  const core = new HeldCore({ specs: SPECS });
  const { target, app } = await started(core);
  const page = await openSettings(target);
  const toggle = button(page, "Nice to learn");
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
  void unmount(app);
  target.remove();
});
