// SPDX-License-Identifier: AGPL-3.0-or-later
// The whole app mounted: pages, their saves and their controls.
import { flushSync } from "svelte";
import { afterEach, describe, expect, onTestFinished, test, vi } from "vitest";
import { FakeCore } from "./core/fake";
import { todayHere } from "./nav/day";
import { mountApp, type Mounted, reduceMotion } from "./test-app";
import { forgetCourseSaves } from "./pages/DeckSettings.svelte";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { FIRST_PAGE, SETTINGS_PAGES } from "./nav/settings-pages";
import { namesOf, type Params, Router } from "./nav/router.svelte";

describe("a deck's course choices", () => {
  // A deck's course, saved from its settings page: every choice lands in the
  // order made, even from a page closed and opened again, and the page shows
  // the last choice until its own save has landed.
  reduceMotion();

  const today = todayHere;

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
    app.back();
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
    await vi.waitFor(async () => expect((await core.decks(today())).decks[0]?.assessments).toEqual(["2027-03-01", "2027-04-01"]));
    expect(core.saves.map((s) => s.assessments)).toEqual([["2027-03-01"], ["2027-03-01", "2027-04-01"]]);
  });

  test("nice to learn shows the last choice until that choice's own save lands", async () => {
    const { core, app } = await mountHeld();
    const page = await openSettings(app);
    const toggle = await vi.waitFor(() => {
      const found = page.querySelector<HTMLElement>("[role=switch]");
      if (!found) throw new Error("no Nice to learn switch");
      return found;
    });
    for (const pressed of ["true", "false", "true"]) {
      toggle.click();
      flushSync();
      expect(toggle.getAttribute("aria-checked")).toBe(pressed);
    }
    // Each save lands, and the next is asked for: the last choice, not yet
    // saved, stays shown, even while the second says no.
    for (const asked of [2, 3]) {
      await vi.waitFor(() => expect(core.held).toBe(1));
      core.release();
      await vi.waitFor(() => expect(core.saves).toHaveLength(asked));
      flushSync();
      expect(toggle.getAttribute("aria-checked"), `while save ${String(asked)} waits`).toBe("true");
    }
    core.release();
    await vi.waitFor(async () => expect((await core.decks(today())).decks[0]?.nice).toBe(true));
  });
});

describe("study settings changed in Settings", () => {
  // A study setting changed in Settings reaches what Home says is ready, without
  // waiting for the window to be focused again.
  reduceMotion();

  test("more new cards a day are ready on Home once saved", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 10, due: 0, mastered: 0, reviewedToday: 0 }] });
    await core.setSetting("new_per_day", "5");
    // The day's five new cards are begun: nothing more is ready.
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 50);
    for (const asked of page.prompts) {
      await core.review(asked.view.prompt, "easy", "flip", 5_000);
    }
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    const ready = () => app.target.querySelector("[data-page=home] [data-ready]")?.textContent ?? "";
    await vi.waitFor(() => expect(ready()).toContain("Nothing due"));
    app.target.querySelector<HTMLElement>("[data-place=settings]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("settings"));
    const choices = await vi.waitFor(() => {
      const group = app.top().querySelector<HTMLElement>("[data-setting=newPerDay]");
      if (!group) throw new Error("not read yet");
      return group;
    });
    app.button(choices, "10").click();
    await vi.waitFor(async () => expect((await core.workload()).newPerDay).toBe(10));
    app.target.querySelector<HTMLElement>("[data-place=home]")?.click();
    await vi.waitFor(() => expect(app.target.querySelector("[data-page=home] [data-ready-day]")?.getAttribute("data-cards")).toBe("5"));
  });
});

describe("Home's ready bar", () => {
  // Home's ready bar, mounted in the app: its words for a short day's offer.
  reduceMotion();

  test("a one-minute offer says about 1 min", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 1, due: 0, mastered: 0, reviewedToday: 0 }] });
    await core.setSetting("daily_minutes", "5");
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    await vi.waitFor(() => expect(app.target.querySelector("[data-ready-time]")?.textContent).toBe("1 min"));
    expect(app.target.querySelector("[data-ready]")?.getAttribute("aria-label")).toBe("1 to do today: 0 due and 1 new, about 1 min, 0 done today");
  });
});

describe("Pages that offer cards while answers can't be saved", () => {
  // Reading on would offer cards already answered: the page says the
  // answers are saved first, and Try again saves them, then reads.
  reduceMotion();

  test("says the answers are saved first, and shows the cards once Try again saves them", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 1);
    const first = page.prompts[0];
    if (!first) throw new Error("nothing due");
    core.failWrites(true);
    await core.review(first.view.prompt, "good", "flip", 5_000);
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    // Typed, from the deck's page: Home's bar and the deck's Review due
    // say the answers are saved first.
    app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
    await vi.waitFor(() => expect(app.top().querySelector("[data-mode=typed]:not([disabled])")).not.toBeNull());
    app.top().querySelector<HTMLElement>("[data-mode=typed]")?.click();
    const note = await vi.waitFor(() => {
      const found = app.target.querySelector<HTMLElement>("[data-review] [data-answers-waiting]");
      if (!found) throw new Error("not said yet");
      return found;
    });
    expect(note.textContent.replace(/\s+/g, " ").trim()).toBe("Saving your last answers first. 1 answer isn't saved yet. Try again");
    expect(app.target.querySelector("[data-review] [data-card-state]")).toBeNull();
    core.failWrites(false);
    app.button(note, "Try again").click();
    await vi.waitFor(() => expect(app.target.querySelector("[data-review] [data-card-state]")).not.toBeNull());
    expect(app.target.querySelector("[data-review] [data-answers-waiting]")).toBeNull();
    expect(core.answersWritten).toHaveLength(1);
  });

  test("Review's Try again, pressed twice while it saves, saves and begins once", async () => {
    let retries = 0;
    class Counting extends FakeCore {
      override retryWrites(): Promise<void> {
        retries += 1;
        return super.retryWrites();
      }
    }
    const core = new Counting({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 1);
    const first = page.prompts[0];
    if (!first) throw new Error("nothing due");
    core.failWrites(true);
    await core.review(first.view.prompt, "good", "flip", 5_000);
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
    await vi.waitFor(() => expect(app.top().querySelector("[data-mode=typed]:not([disabled])")).not.toBeNull());
    app.top().querySelector<HTMLElement>("[data-mode=typed]")?.click();
    const note = await vi.waitFor(() => {
      const found = app.target.querySelector<HTMLElement>("[data-review] [data-answers-waiting]");
      if (!found) throw new Error("not said yet");
      return found;
    });
    core.failWrites(false);
    const again = app.button(note, "Try again");
    again.click();
    flushSync();
    expect(again.getAttribute("aria-disabled")).toBe("true");
    again.click();
    await vi.waitFor(() => expect(app.target.querySelector("[data-review] [data-card-state]")).not.toBeNull());
    expect(retries).toBe(1);
  });

  test("Home's bar says the answers are saved first, not a count, and reads today once Try again saves them", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
    await core.setSetting("daily_minutes", "5");
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 1);
    const first = page.prompts[0];
    if (!first) throw new Error("nothing due");
    core.failWrites(true);
    await core.review(first.view.prompt, "good", "flip", 5_000);
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    const bar = () => app.target.querySelector<HTMLElement>("[data-page=home] [data-ready]");
    const words = () => (bar()?.textContent ?? "").replace(/\s+/g, " ").trim();
    await vi.waitFor(() => expect(words()).toBe("Saving your last answers first. 1 answer isn't saved yet. Try again"));
    core.failWrites(false);
    const ready = bar();
    if (!ready) throw new Error("no bar");
    const again = app.button(ready, "Try again");
    again.focus();
    again.click();
    await vi.waitFor(() => expect(bar()?.querySelector("[data-ready-time]")).not.toBeNull());
    expect(core.answersWritten).toHaveLength(1);
    // Focus goes to what the bar now offers, not lost with the button.
    await vi.waitFor(() => expect(document.activeElement).toBe(bar()?.querySelector("[data-review-open]")));
  });

  test("Home's Try again, once saved, puts focus on the page's title when the bar offers nothing to press", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 1, due: 1, mastered: 0, reviewedToday: 0 }] });
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 1);
    const first = page.prompts[0];
    if (!first) throw new Error("nothing due");
    core.failWrites(true);
    await core.review(first.view.prompt, "good", "flip", 5_000);
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    const bar = () => app.target.querySelector<HTMLElement>("[data-page=home] [data-ready]");
    await vi.waitFor(() => expect(bar()?.querySelector("[data-answers-waiting]")).not.toBeNull());
    core.failWrites(false);
    const ready = bar();
    if (!ready) throw new Error("no bar");
    const again = app.button(ready, "Try again");
    again.focus();
    again.click();
    await vi.waitFor(() => expect(bar()?.textContent).toContain("Nothing due"));
    await vi.waitFor(() => expect(document.activeElement).toBe(app.top().querySelector("h1")));
  });

  test("a deck's page says the answers are saved first, not what's due, and reads today once Try again saves them", async () => {
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 1);
    const first = page.prompts[0];
    if (!first) throw new Error("nothing due");
    core.failWrites(true);
    await core.review(first.view.prompt, "good", "flip", 5_000);
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
    const review = () => app.top().querySelector<HTMLElement>("[data-mode=review]");
    // Its title, its line, and what pressing it does, as a reader says them.
    const words = () => [...(review()?.querySelectorAll("b, b + span, .start") ?? [])].map((el) => el.textContent.trim()).join(" ");
    await vi.waitFor(() => expect(words()).toBe("Saving your last answers first. 1 answer isn't saved yet. Try again"));
    core.failWrites(false);
    review()?.click();
    await vi.waitFor(() => expect(words()).toContain("Review due"));
    expect(core.answersWritten).toHaveLength(1);
  });

  test("closing Review on an answer left unsaved gives focus to the deck's saving note", async () => {
    // jsdom draws nothing, so nothing is moving when Review closes.
    Object.defineProperty(Element.prototype, "getAnimations", { configurable: true, value: () => [] });
    onTestFinished(() => void Reflect.deleteProperty(Element.prototype, "getAnimations"));
    const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
    const opener = await vi.waitFor(() => {
      const found = app.top().querySelector<HTMLElement>("[data-mode=review]");
      if (!found?.textContent.includes("Review due")) throw new Error("not read yet");
      return found;
    });
    opener.focus();
    opener.click();
    const layer = await vi.waitFor(() => {
      const found = app.target.querySelector<HTMLElement>("[data-review]");
      if (!found?.querySelector("[data-show]")) throw new Error("not open yet");
      return found;
    });
    core.failWrites(true);
    layer.querySelector<HTMLElement>("[data-show]")?.click();
    await vi.waitFor(() => expect(layer.querySelector("[data-grade=good]")).not.toBeNull());
    layer.querySelector<HTMLElement>("[data-grade=good]")?.click();
    await vi.waitFor(() => expect(layer.querySelector("[data-saving-failed]")).not.toBeNull());
    layer.querySelector<HTMLElement>("[data-review-close]")?.click();
    const ask = await vi.waitFor(() => {
      const found = layer.querySelector<HTMLElement>("[data-unsaved]");
      if (!found) throw new Error("not asked yet");
      return found;
    });
    app.button(ask, "Close anyway").click();
    await vi.waitFor(() => expect(app.target.querySelector("[data-review]")).toBeNull());
    await vi.waitFor(() => {
      const note = app.top().querySelector("[data-mode=review][data-answers-waiting]");
      expect(note).not.toBeNull();
      expect(document.activeElement).toBe(note);
    });
  });

  test("the editor says the answers are saved first, and opens the card once Try again saves them", async () => {
    let retries = 0;
    class Counting extends FakeCore {
      override retryWrites(): Promise<void> {
        retries += 1;
        return super.retryWrites();
      }
    }
    const core = new Counting({ specs: [{ name: "Words", collection: null, cards: 3, due: 3, mastered: 0, reviewedToday: 0 }] });
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    app.target.querySelector<HTMLElement>("[data-page=home] [data-deck]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("deck"));
    await vi.waitFor(() => expect(app.top().querySelector("[data-card]")).not.toBeNull());
    app.top().querySelector<HTMLElement>("[data-card]")?.click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("card"));
    const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayHere(), cards: null }, null, 1);
    const first = page.prompts[0];
    if (!first) throw new Error("nothing due");
    core.failWrites(true);
    await core.review(first.view.prompt, "good", "flip", 5_000);
    app.button(app.top(), "Edit").click();
    await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("editor"));
    await vi.waitFor(() => expect(app.top().textContent).toContain("Saving your last answers first. 1 answer isn't saved yet."));
    expect(app.top().querySelector("[data-editor]")).toBeNull();
    core.failWrites(false);
    const again = app.button(app.top(), "Try again");
    again.focus();
    again.click();
    flushSync();
    // Pressed again while it saves, it saves and reads once.
    expect(again.getAttribute("aria-disabled")).toBe("true");
    again.click();
    await vi.waitFor(() => expect(app.top().querySelector("[data-editor]")).not.toBeNull());
    expect(core.answersWritten).toHaveLength(1);
    expect(retries).toBe(1);
    // Focus goes to the page's title, not lost with the button.
    await vi.waitFor(() => expect(document.activeElement).toBe(app.top().querySelector("h1")));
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
  /** The made-up library of the app mounted last, for presses another app makes. */
  let made: FakeCore | null = null;

  async function mounted(): Promise<Mounted> {
    const core = new FakeCore({ collections: ["Languages"], specs: SPECS });
    made = core;
    // A deck inside Words, for the controls that open the decks inside one.
    await core.moveDecks([await core.createDeck("Verbs", null)], core.deckNamed("Words") ?? "", null);
    const app = await mountApp(core);
    onTestFinished(() => app.close());
    return app;
  }

  /** Words' page, then Verbs' from its decks inside. */
  async function openInside(app: Mounted): Promise<HTMLElement> {
    const words = await openDeck(app);
    await vi.waitFor(() => expect(words.querySelector("[data-decks-inside] [data-deck]")).not.toBeNull());
    click(words.querySelector("[data-decks-inside] [data-deck]"));
    await vi.waitFor(() => expect(app.top().querySelector("h1")?.textContent).toBe("Verbs"));
    return app.top();
  }

  async function openSettingsList(app: Mounted): Promise<HTMLElement> {
    click(app.target.querySelector("[data-place=settings]"));
    return onTop(app, "settings");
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
    click(app.target.querySelector("[data-place=settings]"));
    await onTop(app, "settings");
    app.back();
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
    app.back();
    const below = await onTop(app, on);
    await vi.waitFor(() => expect(document.activeElement).toBe(app.button(below, opener)));
  });

  const SRC = __dirname;
  const ANY_TOPIC = 'router.open("settings", page, {}';

  /** A page opened: from which file of the app's own code, which page, and the names of the params it is given. */
  interface Opening {
    file: string;
    page: string;
    params: string[];
  }

  const shown = ({ file, page, params }: Opening) => `${file} opens ${page} with ${params.join(", ")}`;

  /** Every place in the app's own code that opens a page. One whose page or params can't be read from it is shown as "?", to fail. */
  function openingCalls(dir = SRC): Opening[] {
    const found: Opening[] = [];
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      if (statSync(path).isDirectory()) {
        found.push(...openingCalls(path));
      } else if (/\.(ts|svelte)$/.test(name) && !/\.test\.ts$/.test(name)) {
        const text = readFileSync(path, "utf8");
        // Settings' list opens whichever of its pages is pressed, all from one line.
        const listed = text.includes(ANY_TOPIC) ? SETTINGS_PAGES : [];
        for (const page of listed) found.push({ file: relative(SRC, path), page, params: [] });
        for (const call of text.matchAll(/\brouter\.(push|open)\(/g)) {
          const read = /router\.(?:push\(|open\("[\w-]+",\s*)"([\w-]+)"(?:,\s*\{([^}]*)\})?/y;
          if (text.startsWith(ANY_TOPIC, call.index)) continue;
          read.lastIndex = call.index;
          const [, page = "?", params = ""] = read.exec(text) ?? [];
          found.push({ file: relative(SRC, path), page, params: params.split(",").flatMap((param) => /^\s*(\w+)/.exec(param)?.[1] ?? []) });
        }
      }
    }
    return found;
  }

  /** The file of the app's own code that made the call this stack was taken in. */
  function caller(stack: string): string {
    // Found by where the sources sit, not by parsing the frame, so a folder
    // name with brackets or a percent sign can't hide the file.
    const roots = [SRC + sep, pathToFileURL(SRC).href + "/"];
    for (const line of stack.split("\n")) {
      for (const root of roots) {
        const at = line.indexOf(root);
        if (at < 0) continue;
        const tail = line.slice(at + root.length).replace(/:\d+:\d+\)?\s*$/, "");
        const path = join(SRC, root === roots[0] ? tail : fileURLToPath(root + tail).slice(SRC.length + 1));
        if (path !== __filename) return relative(SRC, path).split(sep).join("/");
      }
    }
    return "?";
  }

  /** Press each control that opens a page, from Home; each says which file opens which page with it. */
  const PRESSES: readonly (Opening & { press: (app: Mounted) => Promise<unknown> })[] = [
    { file: "pages/Home.svelte", page: "deck", params: ["id"], press: openDeck },
    {
      file: "pages/Deck.svelte",
      page: "deck-settings",
      params: ["id"],
      press: async (app) => app.button(await openDeck(app), "Deck settings").click(),
    },
    { file: "pages/Deck.svelte", page: "editor", params: ["deck"], press: async (app) => app.button(await openDeck(app), "Add card").click() },
    { file: "pages/Deck.svelte", page: "card", params: ["id"], press: openCard },
    { file: "pages/Card.svelte", page: "editor", params: ["id"], press: async (app) => app.button(await openCard(app), "Edit").click() },
    {
      file: "nav/Sidebar.svelte",
      page: "deck",
      params: ["id"],
      press: async (app) => click(app.target.querySelector("[data-sidebar] [data-sidebar-deck]")),
    },
    {
      file: "nav/Sidebar.svelte",
      page: "editor",
      params: ["deck"],
      press: async (app) => click(app.target.querySelector("[data-sidebar] [data-add-card]")),
    },
    {
      file: "pages/Browse.svelte",
      page: "collection",
      params: ["id"],
      press: async (app) => click((await openBrowse(app)).querySelector("[data-collection]")),
    },
    {
      file: "pages/Browse.svelte",
      page: "card",
      params: ["id"],
      press: async (app) => {
        const browse = await openBrowse(app);
        await vi.waitFor(() => expect(browse.querySelector("[data-card]")).not.toBeNull());
        click(browse.querySelector("[data-card]"));
      },
    },
    {
      file: "pages/Collection.svelte",
      page: "deck",
      params: ["id"],
      press: async (app) => {
        click((await openBrowse(app)).querySelector("[data-collection]"));
        const collection = await onTop(app, "collection");
        await vi.waitFor(() => expect(collection.querySelector("[data-deck]")).not.toBeNull());
        click(collection.querySelector("[data-deck]"));
      },
    },
    {
      file: "pages/Home.svelte",
      page: "deck",
      params: ["id"],
      press: async (app) => {
        onTestFinished(() => localStorage.removeItem("kata.home.layout"));
        click(app.target.querySelector("[data-page=home] [data-layout=table]"));
        await vi.waitFor(() => expect(app.target.querySelector("[data-page=home] [data-deck-table] [data-deck]")).not.toBeNull());
        click(app.target.querySelector("[data-page=home] [data-deck-table] [data-deck]"));
      },
    },
    { file: "pages/Deck.svelte", page: "deck", params: ["id"], press: openInside },
    {
      file: "pages/Deck.svelte",
      page: "deck",
      params: ["id"],
      // Verbs' path: its collection, then Words, the deck above it.
      press: async (app) => click((await openInside(app)).querySelector("[data-path-step]:last-of-type")),
    },
    { file: "pages/Deck.svelte", page: "collection", params: ["id"], press: async (app) => click((await openDeck(app)).querySelector("[data-path-step]")) },
    {
      file: "pages/Home.svelte",
      page: "import",
      params: [],
      press: async (app) => {
        click(app.target.querySelector("[data-page=home] [data-menu=new]"));
        await vi.waitFor(() => expect(app.target.querySelector("[data-new-import]")).not.toBeNull());
        click(app.target.querySelector("[data-new-import]"));
      },
    },
    {
      file: "import/Import.svelte",
      page: "collection",
      params: ["id"],
      // A finished import names each collection its cards went to.
      press: async (app) => {
        click(app.target.querySelector("[data-page=home] [data-menu=new]"));
        await vi.waitFor(() => expect(app.target.querySelector("[data-new-import]")).not.toBeNull());
        click(app.target.querySelector("[data-new-import]"));
        const page = await onTop(app, "import");
        const input = page.querySelector<HTMLInputElement>("[data-choose-file]");
        if (input === null) throw new Error("no file to choose");
        Object.defineProperty(input, "files", { value: [new File(["made-up"], "made-up.apkg")] });
        input.dispatchEvent(new Event("change", { bubbles: true }));
        await vi.waitFor(() => expect(page.querySelector<HTMLButtonElement>("[data-import-go]")?.disabled).toBe(false));
        click(page.querySelector("[data-import-go]"));
        await vi.waitFor(() => expect(page.querySelector("[data-open-collection]")).not.toBeNull(), { timeout: 5_000 });
        click(page.querySelector("[data-open-collection]"));
      },
    },
    {
      file: "nav/Shell.svelte",
      page: "card",
      params: ["id"],
      // Another app (AnkiConnect's guiBrowse) asks to show one card.
      press: async (app) => {
        const core = made;
        if (!core) throw new Error("no app mounted");
        const [row] = (await core.browse({ text: "", deck: null }, null, 1)).rows;
        core.browseAsked("", row?.id ?? null);
        await onTop(app, "card");
      },
    },
    {
      file: "pages/Home.svelte",
      page: "collection",
      params: ["id"],
      press: async (app) => {
        await vi.waitFor(() => expect(app.target.querySelector("[data-section-head] h3 button")).not.toBeNull());
        click(app.target.querySelector("[data-section-head] h3 button"));
      },
    },
    ...SETTINGS_PAGES.map((page) => ({
      file: "settings/SettingsList.svelte",
      page,
      params: [],
      press: async (app: Mounted) => {
        const list = await openSettingsList(app);
        // The first topic is open already, beside the list.
        if (page === FIRST_PAGE) {
          click(list.querySelector("[data-page-link=about]"));
          await onTop(app, "about");
        }
        click(app.top().querySelector(`[data-page-link=${page}]`));
      },
    })),
  ];

  async function openBrowse(app: Mounted): Promise<HTMLElement> {
    click(app.target.querySelector("[data-place=browse]"));
    return onTop(app, "browse");
  }

  // Reads every source file: slow when the machine is busy.
  test("every control that opens a page is pressed here", { timeout: 30_000 }, () => {
    // Each file opens each page from one place, so file and page name it.
    expect(PRESSES.map(shown).sort()).toEqual(openingCalls().map(shown).sort());
  });

  test.each(PRESSES.map((p, i) => ({ ...p, i })))("the opener of $page pressed in $file ($i) makes that call, and has a name to find it by", async ({ press, ...expected }) => {
    const calls: (Opening & { opener: HTMLElement | null | undefined })[] = [];
    const record = (page: string, params: Params | undefined, opener: HTMLElement | null | undefined) => {
      calls.push({ file: caller(new Error().stack ?? ""), page, params: Object.keys(params ?? {}), opener });
    };
    const push = Router.prototype.push;
    const open = Router.prototype.open;
    vi.spyOn(Router.prototype, "push").mockImplementation(function (this: Router, ...args) {
      record(args[0], args[1], args[2]);
      push.apply(this, args);
    });
    vi.spyOn(Router.prototype, "open").mockImplementation(function (this: Router, ...args) {
      record(args[1], args[2], args[3]);
      open.apply(this, args);
    });
    const app = await mounted();
    await press(app);
    // The press made its own file's call, the last; the pages passed on the
    // way are checked for a name too.
    const last = calls.at(-1);
    expect(last && shown(last)).toBe(shown(expected));
    for (const { opener } of calls) {
      expect(opener).toBeInstanceOf(HTMLElement);
      expect(namesOf(opener as HTMLElement), (opener as HTMLElement).outerHTML.slice(0, 120)).not.toEqual([]);
    }
  });
});
