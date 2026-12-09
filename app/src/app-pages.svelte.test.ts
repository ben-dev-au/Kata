// SPDX-License-Identifier: AGPL-3.0-or-later
// The whole app mounted: pages, their saves and their controls.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, onTestFinished, test, vi } from "vitest";
import { FakeCore } from "./core/fake";
import { startOfDay, todayInfo } from "./nav/day";
import { mountApp, type Mounted, reduceMotion } from "./test-app";
import App from "./App.svelte";
import { forgetCourseSaves } from "./pages/DeckSettings.svelte";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { namesOf, Router } from "./nav/router.svelte";

describe("a deck's course choices", () => {
  // A deck's course, saved from its settings page: every choice lands in the
  // order made, even from a page closed and opened again, and the page shows
  // the last choice until its own save has landed.
  reduceMotion();

  const today = () => startOfDay(new Date()).getTime();

  /** A fake whose course saves each wait until `release` lets the next one through. */
  class HeldCore extends FakeCore {
    readonly saves: { assessments?: string[]; nice?: boolean }[] = [];
    #waiting: (() => void)[] = [];
    #free = false;

    override async setDeckCourse(deckId: string, change: { assessments?: string[]; nice?: boolean }): Promise<void> {
      this.saves.push(change);
      if (!this.#free) await new Promise<void>((go) => this.#waiting.push(go));
      return super.setDeckCourse(deckId, change);
    }

    get held(): number {
      return this.#waiting.length;
    }

    release(): void {
      this.#waiting.shift()?.();
    }

    /** Let every save through, now and from now on. */
    releaseAll(): void {
      this.#free = true;
      for (const go of this.#waiting.splice(0)) go();
    }
  }

  const SPECS = [{ name: "Words", collection: null, cards: 3, due: 0, mastered: 0, reviewedToday: 0 }];

  /**
   * The app over a held core, taken down when the test ends, passed or not,
   * with its saves let through and the settings page's saves and choices
   * forgotten: a test failing part way never holds up or shows in the next.
   */
  async function mountHeld(): Promise<{ core: HeldCore; app: Mounted }> {
    const core = new HeldCore({ specs: SPECS });
    const app = await mountApp(core);
    onTestFinished(() => {
      app.close();
      core.releaseAll();
      forgetCourseSaves();
    });
    return { core, app };
  }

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
    const { core, app } = await mountHeld();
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
  });

  test("nice to learn shows the last choice until that choice's own save lands", async () => {
    const { core, app } = await mountHeld();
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
  });
});

describe("study settings changed on You", () => {
  // A study setting changed on You reaches what Home says is ready, without
  // waiting for the window to be focused again.
  reduceMotion();

  test("more new cards a day are ready on Home once saved", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 10, due: 0, mastered: 0, reviewedToday: 0 }] });
    await core.setSetting("new_per_day", "5");
    // The day's five new cards are begun: nothing more is ready.
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayInfo(), cards: null }, null, 50);
    for (const asked of page.prompts) {
      await core.review(asked.view.prompt, "easy", "flip", 5_000);
    }
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    const ready = () => app.target.querySelector("[data-page=home] [data-ready]")?.textContent ?? "";
    await vi.waitFor(() => expect(ready()).toContain("Nothing due"));
    app.target.querySelector<HTMLElement>("[data-place=you]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("you"));
    const choices = await vi.waitFor(() => {
      const group = app.top().querySelector<HTMLElement>("[data-setting=newPerDay]");
      if (!group) throw new Error("not read yet");
      return group;
    });
    app.button(choices, "10").click();
    await vi.waitFor(async () => expect((await core.workload()).newPerDay).toBe(10));
    app.target.querySelector<HTMLElement>("[data-place=home]")?.click();
    await vi.waitFor(() => expect(ready()).toContain("5 cards"));
  });
});

describe("Home's ready bar", () => {
  // Home's ready bar, mounted in the app: its words for a short day's offer.
  test("a one-minute offer says minute, not minutes", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }] });
    await core.setSetting("daily_minutes", "5");
    const target = document.createElement("div");
    const app = mount(App, { target, props: { core } });
    await vi.waitFor(() => expect(target.querySelector("[data-ready-time]")?.textContent).toBe("About 1 minute, from 1 deck"));
    void unmount(app);
  });
});

describe("Back and the controls that open pages", () => {
  // Back gives the focus to the control that opened the page, even when the
  // page beneath was drawn afresh meanwhile (Settings chosen and left). That
  // needs every control that opens a page to carry a name to find it by.
  reduceMotion();
  afterEach(() => vi.restoreAllMocks());

  const SPECS = [{ name: "Words", collection: 0, cards: 3, due: 1, mastered: 0, reviewedToday: 0 }];

  /** The app over a deck of three cards in one collection, taken down when the test ends, passed or not. */
  async function mounted(): Promise<Mounted> {
    const app = await mountApp(new FakeCore({ collections: ["Languages"], specs: SPECS }));
    onTestFinished(() => app.close());
    return app;
  }

  async function onTop(app: Mounted, page: string): Promise<HTMLElement> {
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe(page));
    return app.top();
  }

  function click(el: Element | null | undefined): void {
    if (!(el instanceof HTMLElement)) throw new Error("nothing to press");
    el.click();
  }

  async function openDeck(app: Mounted): Promise<HTMLElement> {
    click(app.target.querySelector("[data-page=home] [data-deck]"));
    return onTop(app, "deck");
  }

  async function openCard(app: Mounted): Promise<HTMLElement> {
    const deck = await openDeck(app);
    await vi.waitFor(() => expect(deck.querySelector("[data-card]")).not.toBeNull());
    click(deck.querySelector("[data-card]"));
    return onTop(app, "card");
  }

  /** Choose Settings, then come back from it: the pages left are drawn afresh. */
  async function visitSettings(app: Mounted, page: string): Promise<void> {
    click(app.target.querySelector("[data-place=you]"));
    const you = await onTop(app, "you");
    app.button(you, "Back").click();
    await onTop(app, page);
  }

  const OPENERS = [
    { opener: "Deck settings", on: "deck", opens: "deck-settings", reach: openDeck },
    { opener: "Add card", on: "deck", opens: "editor", reach: openDeck },
    { opener: "Edit", on: "card", opens: "editor", reach: openCard },
  ] as const;

  test.each(OPENERS)("back from a page drawn afresh gives the focus to $opener", async ({ opener, on, opens, reach }) => {
    const app = await mounted();
    app.button(await reach(app), opener).click();
    await onTop(app, opens);
    await visitSettings(app, opens);
    app.button(app.top(), "Back").click();
    const below = await onTop(app, on);
    await vi.waitFor(() => expect(document.activeElement).toBe(app.button(below, opener)));
  });

  const SRC = __dirname;

  /** Every place in the app's own code that opens a page, by file. */
  function openingCalls(dir = SRC): Map<string, number> {
    const found = new Map<string, number>();
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      if (statSync(path).isDirectory()) {
        for (const [file, n] of openingCalls(path)) found.set(file, n);
      } else if (/\.(ts|svelte)$/.test(name) && !/\.test\.ts$/.test(name)) {
        const n = readFileSync(path, "utf8").match(/\brouter\.(push|open)\(/g)?.length ?? 0;
        if (n > 0) found.set(relative(SRC, path), n);
      }
    }
    return found;
  }

  /** Press each control that opens a page, from Home; each says which file opens it. */
  const PRESSES: readonly { file: string; press: (app: Mounted) => Promise<unknown> }[] = [
    { file: "pages/Home.svelte", press: openDeck },
    { file: "pages/Deck.svelte", press: async (app) => app.button(await openDeck(app), "Deck settings").click() },
    { file: "pages/Deck.svelte", press: async (app) => app.button(await openDeck(app), "Add card").click() },
    { file: "pages/Deck.svelte", press: openCard },
    { file: "pages/Card.svelte", press: async (app) => app.button(await openCard(app), "Edit").click() },
    { file: "nav/Sidebar.svelte", press: async (app) => click(app.target.querySelector("[data-sidebar] [data-sidebar-deck]")) },
    { file: "nav/Sidebar.svelte", press: async (app) => click(app.target.querySelector("[data-sidebar] [data-add-card]")) },
    { file: "pages/Browse.svelte", press: async (app) => click((await openBrowse(app)).querySelector("[data-collection]")) },
    {
      file: "pages/Browse.svelte",
      press: async (app) => {
        const browse = await openBrowse(app);
        await vi.waitFor(() => expect(browse.querySelector("[data-card]")).not.toBeNull());
        click(browse.querySelector("[data-card]"));
      },
    },
    {
      file: "pages/rows.ts",
      press: async (app) => {
        click((await openBrowse(app)).querySelector("[data-collection]"));
        click((await onTop(app, "collection")).querySelector("[data-deck]"));
      },
    },
  ];

  async function openBrowse(app: Mounted): Promise<HTMLElement> {
    click(app.target.querySelector("[data-place=browse]"));
    return onTop(app, "browse");
  }

  test("every control that opens a page is pressed here", () => {
    const pressed = new Map<string, number>();
    for (const { file } of PRESSES) pressed.set(file, (pressed.get(file) ?? 0) + 1);
    expect(pressed).toEqual(openingCalls());
  });

  test.each(PRESSES.map((p, i) => ({ ...p, i })))("the opener pressed in $file ($i) has a name to find it by", async ({ press }) => {
    const openers: (HTMLElement | null | undefined)[] = [];
    const record = (...args: unknown[]) => openers.push(args.at(-1) as HTMLElement | null | undefined);
    const push = Router.prototype.push;
    const open = Router.prototype.open;
    vi.spyOn(Router.prototype, "push").mockImplementation(function (this: Router, ...args) {
      record(...args);
      push.apply(this, args);
    });
    vi.spyOn(Router.prototype, "open").mockImplementation(function (this: Router, ...args) {
      record(...args);
      open.apply(this, args);
    });
    const app = await mounted();
    await press(app);
    expect(openers).not.toEqual([]);
    // The pages passed on the way are checked too.
    for (const opener of openers) {
      expect(opener).toBeInstanceOf(HTMLElement);
      expect(namesOf(opener as HTMLElement), (opener as HTMLElement).outerHTML.slice(0, 120)).not.toEqual([]);
    }
  });
});
