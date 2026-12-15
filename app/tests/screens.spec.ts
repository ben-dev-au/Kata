// SPDX-License-Identifier: AGPL-3.0-or-later
// Screenshots of each screen (Home with some due, nothing due and empty; a
// deck; Browse with everything, a search and no matches; a card; Stats,
// You and the error screen; review before and after the answer shows, a
// drag past the line, typed answer wrong and right, multiple choice after
// a pick, match, and the done card after review and after practice; the
// card editor: basic, cloze in code, maths, multiple choice, preview, the
// size meter, many cards, and the code tools; your time, a deck's
// course, Home with a daily time, on a holiday and before one, a deck's
// part of today, and a session past the daily time; Sync and backups, a
// rewind's preview, and first launch),
// light and dark, at the phone and desktop sizes, in WebKit as on the Mac
// and iPhone. Saved only when KATA_SCREENS
// names a folder:
//   KATA_SCREENS=/some/folder pnpm exec playwright test screens
import { expect, test, type Locator, type Page } from "@playwright/test";
import path from "node:path";

const folder = process.env["KATA_SCREENS"];
const BREAKPOINT = 760;

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

async function home(page: Page, url = "/"): Promise<void> {
  await page.goto(url);
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(page.locator("[data-ready]")).toBeVisible();
}

async function place(page: Page, name: string): Promise<void> {
  const wide = (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
  await page.locator(wide ? "[data-sidebar]" : "[data-tabs]").locator(`[data-place=${name}]`).click();
  await expect(top(page)).toHaveAttribute("data-page", name);
}

async function deck(page: Page): Promise<void> {
  await home(page);
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Anatomy$/ }) }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toBeVisible();
}

async function browse(page: Page, text: string): Promise<void> {
  await home(page);
  await place(page, "browse");
  if (text !== "") {
    await top(page).getByRole("searchbox", { name: "Search cards" }).fill(text);
    await expect(top(page).locator("[data-collection]")).toHaveCount(0);
  }
  await expect(top(page).locator("[data-count-heading]")).not.toHaveText("Cards");
  // Past the quiet time, so the count is for what was typed.
  await page.waitForTimeout(300);
}

const layer = (page: Page) => page.locator("[data-review]");
const card = (page: Page) => layer(page).locator("[data-review-card]");

async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

/** Open `mode` on the Anatomy deck. */
async function study(page: Page, mode: string): Promise<void> {
  await deck(page);
  await top(page).locator(`[data-mode=${mode}]`).click();
  await expect(layer(page).locator("[data-review-card], [data-match-board]")).toBeVisible();
  await still(page);
}

/** Set the made-up library's workload (setting name to JSON text), as another window would. */
async function workload(page: Page, settings: Record<string, string>, niceFirst = false): Promise<void> {
  await page.goto("/");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(
    async ({ settings, niceFirst }) => {
      const fake = (window as unknown as {
        kataFake: { setSetting(n: string, v: string): Promise<void>; decks(d: { zone: string; now: number }): Promise<{ decks: { id: string }[] }>; setDeckCourse(d: string, c: { nice: boolean }): Promise<void> };
      }).kataFake;
      for (const [name, value] of Object.entries(settings)) await fake.setSetting(name, value);
      if (niceFirst) await fake.setDeckCourse((await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks[0]?.id ?? "", { nice: true });
      window.dispatchEvent(new Event("focus"));
    },
    { settings, niceFirst },
  );
}

/** A holiday `from` to `to` days from today, as JSON text. */
function holiday(from: number, to: number): string {
  const local = (days: number) => {
    const d = new Date();
    d.setDate(d.getDate() + days);
    return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
  };
  return JSON.stringify([{ from: local(from), to: local(to) }]);
}

interface TimeFake {
  createDeck(n: string, c: null): Promise<string>;
  addCard(d: string, k: string, f: string, b: string): string;
  setSetting(n: string, v: string): Promise<void>;
  answerElsewhere(p: { card: string; key: string }, g: string, ms: number, at: number): void;
}

/** Made-up words, for the typed answer screens. */
const WORDS: [string, string][] = [
  ["Coffee in French", "café"],
  ["Tea in French", "thé"],
  ["Bread in Spanish", "pan"],
  ["Water in Spanish", "agua"],
];

async function typed(page: Page): Promise<void> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async (words) => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const id = await fake.createDeck("Words", null);
    for (const [front, back] of words) {
      fake.addCard(id, "basic", front, back);
    }
    window.dispatchEvent(new Event("focus"));
  }, WORDS);
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Words$/ }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Words");
  await top(page).locator("[data-mode=typed]").click();
  await expect(card(page)).toBeVisible();
  await still(page);
}

/** A deck called Rust, then New card; `many` switches to Many cards. */
async function newCard(page: Page, many = false): Promise<void> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string> } }).kataFake.createDeck("Rust", null);
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").first().click();
  await still(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("New card");
  await still(page);
  if (many) {
    await top(page).getByRole("button", { name: "Many cards" }).click();
  }
}

/** Put `text` in the editor in use, as a paste would. */
async function pasteIn(content: Locator, text: string): Promise<void> {
  await content.click();
  await content.evaluate((el, text) => {
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [], types: ["text/plain"], getData: (type: string) => (type === "text/plain" ? text : "") } });
    el.dispatchEvent(event);
  }, text);
}

/** A card written out: its type, then each field; the cursor leaves so the preview shows. */
async function write(page: Page, kind: string, fields: Record<string, string>): Promise<void> {
  await newCard(page);
  await top(page).getByRole("combobox", { name: "Card type" }).selectOption(kind);
  for (const [name, text] of Object.entries(fields)) {
    await pasteIn(top(page).locator(`[data-field=${name}] .cm-content`), text);
    if (text.includes("```")) {
      // The block's language loads on first use; shoot it coloured.
      await expect(top(page).locator(`[data-field=${name}] .tok-keyword`).first()).toBeVisible();
    }
  }
  // Out of the fields, so the Markdown shows as it reads.
  await page.evaluate(() => {
    (document.activeElement as HTMLElement | null)?.blur();
  });
}

const CLOZE_CODE = "Make a vector with room for eight:\n```rust\nlet v: Vec<u8> = Vec::{{c1::with_capacity}}(8);\nassert!(v.capacity() >= 8);\n```";

async function answer(page: Page, text: string): Promise<void> {
  const field = layer(page).getByRole("textbox", { name: "Your answer" });
  await field.fill(text);
  await field.press("Enter");
  await expect(layer(page).locator("[data-verdict]")).not.toBeEmpty();
}

const rightAnswer = async (page: Page) => {
  const front = ((await card(page).locator("[data-front]").textContent()) ?? "").trim();
  return new Map(WORDS).get(front) ?? "";
};

const SCREENS: readonly { name: string; moving?: boolean; show: (page: Page) => Promise<void> }[] = [
  { name: "home", show: (page) => home(page) },
  { name: "home-resting", show: (page) => home(page, "/?library=resting") },
  { name: "home-empty", show: (page) => home(page, "/?library=empty") },
  { name: "deck", show: deck },
  {
    name: "card",
    show: async (page) => {
      await deck(page);
      await top(page).locator("[data-card-list] [data-card]").first().click();
      await expect(top(page)).toHaveAttribute("data-page", "card");
      await expect(top(page).locator("[data-side=back] .card-html")).not.toBeEmpty();
    },
  },
  { name: "browse", show: (page) => browse(page, "") },
  { name: "browse-search", show: (page) => browse(page, "neuron") },
  { name: "browse-none", show: (page) => browse(page, "zzqqxx") },
  {
    name: "stats",
    show: async (page) => {
      await home(page);
      await place(page, "stats");
    },
  },
  {
    name: "you",
    show: async (page) => {
      await home(page);
      await place(page, "you");
    },
  },
  { name: "review-front", show: (page) => study(page, "review") },
  {
    name: "review-back",
    show: async (page) => {
      await study(page, "review");
      await page.keyboard.press("Space");
      await expect(card(page)).toHaveAttribute("data-shown", "");
    },
  },
  {
    name: "review-drag",
    moving: true,
    show: async (page) => {
      await study(page, "review");
      await page.keyboard.press("Space");
      await expect(card(page)).toHaveAttribute("data-shown", "");
      await still(page);
      const box = await card(page).boundingBox();
      if (!box) throw new Error("no card");
      const x = box.x + box.width / 2;
      const y = box.y + Math.min(40, box.height / 2);
      await page.mouse.move(x, y);
      await page.mouse.down();
      for (let i = 1; i <= 6; i += 1) {
        await page.mouse.move(x + (110 * i) / 6, y + 2);
      }
      await expect(layer(page).locator("[data-grade=good]")).toHaveAttribute("data-lit", "");
    },
  },
  {
    name: "typed-wrong",
    show: async (page) => {
      await typed(page);
      await answer(page, "not this");
    },
  },
  {
    name: "typed-right",
    show: async (page) => {
      await typed(page);
      await answer(page, await rightAnswer(page));
    },
  },
  {
    name: "choice",
    show: async (page) => {
      await study(page, "multiple_choice");
      await layer(page).locator("[data-option]:not([data-right])").first().click();
      await expect(layer(page).locator("[data-continue]")).toBeVisible();
    },
  },
  {
    name: "match",
    show: async (page) => {
      await study(page, "match");
      await layer(page).locator("[data-tile=question]").first().click();
    },
  },
  {
    name: "done-review",
    show: async (page) => {
      await study(page, "review");
      for (let i = 0; i < 60 && (await card(page).count()) > 0; i += 1) {
        const now = await card(page).getAttribute("data-prompt");
        await page.keyboard.press("Space");
        await expect(card(page)).toHaveAttribute("data-shown", "");
        await page.keyboard.press("2");
        await expect.poll(async () => ((await card(page).count()) === 0 ? "" : card(page).getAttribute("data-prompt"))).not.toBe(now);
      }
      await expect(layer(page).locator("[data-review-done] [data-next]")).toBeVisible();
    },
  },
  {
    name: "done-practice",
    show: async (page) => {
      await typed(page);
      for (let i = 0; i < 10 && (await card(page).count()) > 0; i += 1) {
        if (i === 0) {
          await answer(page, "not this");
        }
        await answer(page, await rightAnswer(page));
        await layer(page).locator("[data-continue]").click();
      }
      await expect(layer(page).locator("[data-review-done]")).toBeVisible();
    },
  },
  {
    name: "editor-basic",
    show: (page) =>
      write(page, "basic", { front: "What does `Vec::with_capacity` do?", back: "Makes an empty vector with room for **n** items, so pushing up to *n* never reallocates." }),
  },
  { name: "editor-cloze-code", show: (page) => write(page, "cloze", { front: CLOZE_CODE }) },
  {
    name: "editor-maths",
    show: (page) => write(page, "basic", { front: "Area and circumference of a circle?", back: "Area $A = \\pi r^2$, and around it\n$$C = 2\\pi r$$" }),
  },
  {
    name: "editor-choice",
    show: (page) => write(page, "multiple_choice", { front: "Which keyword makes a binding mutable?", back: "`mut`", choices: "`let`\n`const`\n`static`" }),
  },
  {
    name: "editor-preview",
    show: async (page) => {
      await write(page, "basic", { front: "What does `Vec::with_capacity` do?", back: "Makes an empty vector with room for **n** items." });
      await top(page).getByRole("button", { name: "Preview" }).click();
      await expect(top(page).locator("[data-preview]")).toBeVisible();
    },
  },
  {
    name: "editor-meter",
    show: async (page) => {
      await write(page, "basic", { front: "A long log", back: "line of a long log, repeated\n".repeat(7500) });
      await expect(top(page).locator("[data-size-meter]")).toBeVisible();
      await top(page).locator("[data-size-meter]").first().scrollIntoViewIfNeeded();
    },
  },
  {
    name: "many-cards",
    show: async (page) => {
      await newCard(page, true);
      await top(page).locator('[data-row="0"] [data-cell="front"] [data-value]').click();
      await pasteIn(
        top(page).locator("[data-cell] .cm-content"),
        "What does `push` do?\tAdds an item at the end\nWhat does `pop` give?\tThe last item, if any\nWhat does `len` count?\t\nWhat does `clear` do?\tRemoves every item\n",
      );
      await top(page).locator("[data-paste-offer]").getByRole("button", { name: "Add as 4 rows" }).click();
      await expect(top(page).getByRole("button", { name: /^Add 3 cards/ })).toBeVisible();
      // The pasted rows, one being written; the one with no answer is marked once Add is pressed.
      await top(page).locator('[data-row="2"] [data-cell="back"] [data-value]').click();
    },
  },
  {
    name: "editor-code-tools",
    show: async (page) => {
      await write(page, "cloze", { front: CLOZE_CODE });
      await top(page).locator("[data-field=front] .cm-line", { hasText: "assert" }).click();
      await page.keyboard.press("End");
    },
  },
  {
    name: "you-time",
    show: async (page) => {
      await workload(page, { daily_minutes: "15", easy_days: "[6,7]", holidays: holiday(30, 37) });
      await place(page, "you");
      await expect(top(page).locator("section[aria-labelledby=your-time] [data-holiday]")).toHaveCount(1);
    },
  },
  {
    name: "deck-course",
    show: async (page) => {
      await deck(page);
      await page.evaluate(async () => {
        const fake = (window as unknown as { kataFake: { decks(d: { zone: string; now: number }): Promise<{ decks: { id: string; name: string }[] }>; setDeckCourse(d: string, c: { assessments: string[]; nice: boolean }): Promise<void> } }).kataFake;
        const anatomy = (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((d) => d.name === "Anatomy");
        await fake.setDeckCourse(anatomy?.id ?? "", { assessments: ["2027-03-01", "2027-06-14"], nice: true });
        window.dispatchEvent(new Event("focus"));
      });
      await top(page).getByRole("button", { name: "Deck settings" }).click();
      await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
      await expect(top(page).locator("[data-assessment]")).toHaveCount(2);
      await still(page);
      await top(page).locator("section[data-course]").scrollIntoViewIfNeeded();
    },
  },
  {
    name: "home-daily-time",
    show: async (page) => {
      await workload(page, { daily_minutes: "5" }, true);
      await expect(page.locator("[data-catching-up-line]")).toBeVisible();
    },
  },
  {
    name: "home-holiday",
    show: async (page) => {
      await workload(page, { holidays: holiday(0, 3) });
      await expect(page.locator("[data-ready] [data-holiday]")).toBeVisible();
    },
  },
  {
    name: "home-study-early",
    show: async (page) => {
      await workload(page, { daily_minutes: "15", holidays: holiday(1, 14) });
      await expect(page.locator("[data-study-early]")).toBeVisible();
    },
  },
  {
    name: "deck-today",
    show: async (page) => {
      await workload(page, { daily_minutes: "5" });
      await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Anatomy$/ }) }).click();
      await expect(top(page).locator("[data-mode=review-all]")).toBeVisible();
      await still(page);
    },
  },
  {
    name: "review-time-up",
    show: async (page) => {
      await page.goto("/?library=empty");
      await page.waitForFunction(() => "kataFake" in window);
      const words = ["perro", "gato", "casa", "libro", "agua", "pan", "leche", "sol", "luna", "mar"];
      const last = await page.evaluate(async (words) => {
        const fake = (window as unknown as { kataFake: TimeFake }).kataFake;
        const deck = await fake.createDeck("Spanish", null);
        const ids = words.map((w) => fake.addCard(deck, "basic", w, "?"));
        await fake.setSetting("daily_minutes", "5");
        // Four of the five minutes went on another device.
        fake.answerElsewhere({ card: ids[0] ?? "", key: "front" }, "good", 240_000, Date.now());
        window.dispatchEvent(new Event("focus"));
        return ids.at(-1) ?? "";
      }, words);
      await page.locator("[data-page=home] [data-review-open]").click();
      await expect(card(page)).toBeVisible();
      await still(page);
      // The last minute goes elsewhere too; the offer's cards are answered here.
      await page.evaluate((id) => {
        (window as unknown as { kataFake: TimeFake }).kataFake.answerElsewhere({ card: id, key: "front" }, "good", 60_000, Date.now());
      }, last);
      const note = layer(page).locator("[data-time-note]");
      for (let i = 0; i < 10 && !(await note.isVisible()); i += 1) {
        await page.keyboard.press("Space");
        await expect(card(page)).toHaveAttribute("data-shown", "");
        await page.keyboard.press("2");
        await expect(card(page)).not.toHaveAttribute("data-shown");
      }
      await expect(note).toBeVisible();
      await still(page);
    },
  },
  {
    name: "sync-backups",
    show: async (page) => {
      await home(page);
      await place(page, "you");
      await page.locator("[data-page-link=sync]").click();
      await expect(top(page)).toHaveAttribute("data-page", "sync");
      await still(page);
    },
  },
  {
    name: "rewind-preview",
    show: async (page) => {
      // A morning's work, an hour at a time, so there are points to rewind to.
      await page.clock.install({ time: new Date("2026-12-14T09:10:00Z") });
      await home(page, "/?library=empty");
      await page.evaluate(async () => {
        type Fake = { createDeck(name: string, collection: null): Promise<string>; addCard(deck: string, kind: string, front: string, back: string): Promise<unknown> };
        const fake = (window as unknown as { kataFake: Fake }).kataFake;
        (window as unknown as { rewindDeck: string }).rewindDeck = await fake.createDeck("French words", null);
      });
      for (const [front, back] of [["one", "un"], ["two", "deux"], ["three", "trois"]] as const) {
        await page.clock.fastForward("01:00:00");
        await page.evaluate(
          async ([f, b]) => {
            type Fake = { addCard(deck: string, kind: string, front: string, back: string): Promise<unknown> };
            const w = window as unknown as { kataFake: Fake; rewindDeck: string };
            await w.kataFake.addCard(w.rewindDeck, "basic", f, b);
          },
          [front, back] as const,
        );
      }
      await place(page, "you");
      await page.locator("[data-page-link=sync]").click();
      const point = page.locator("[data-rewind-point]").first();
      await point.click();
      await expect(page.locator("[data-rewind-preview]")).toBeVisible();
      await still(page);
    },
  },
  {
    name: "first-launch",
    show: async (page) => {
      await page.goto("/?library=new");
      await expect(page.locator("[data-first-launch]")).toBeVisible();
    },
  },
  {
    name: "error",
    show: async (page) => {
      await page.goto("/?fail=locked");
      await expect(page.locator("[data-open-error]")).toBeVisible();
    },
  },
];

for (const scheme of ["light", "dark"] as const) {
  for (const screen of SCREENS) {
    test(`screenshot ${screen.name} ${scheme}`, async ({ page }, info) => {
      test.skip(folder === undefined, "set KATA_SCREENS to a folder to save screenshots");
      test.skip(!info.project.name.endsWith("-webkit"), "screenshots are taken in WebKit only");
      await page.emulateMedia({ colorScheme: scheme, reducedMotion: screen.moving === true ? "no-preference" : "reduce" });
      await screen.show(page);
      await page.evaluate(() => document.fonts.ready);
      const size = info.project.name.replace("-webkit", "");
      await page.screenshot({ path: path.join(folder ?? "", `${screen.name}-${scheme}-${size}.png`), animations: "disabled" });
    });
  }
}
