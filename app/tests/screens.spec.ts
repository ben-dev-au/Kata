// SPDX-License-Identifier: AGPL-3.0-or-later
// Screenshots of each screen (Home with some due, nothing due and empty; a
// deck; Browse with everything, a search and no matches; a card; Stats,
// You and the error screen), light and dark, at the phone and desktop
// sizes, in WebKit as on the Mac and iPhone. Saved only when KATA_SCREENS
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

const SCREENS: readonly { name: string; show: (page: Page) => Promise<void> }[] = [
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
      await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
      await screen.show(page);
      await page.evaluate(() => document.fonts.ready);
      const size = info.project.name.replace("-webkit", "");
      await page.screenshot({ path: path.join(folder ?? "", `${screen.name}-${scheme}-${size}.png`), animations: "disabled" });
    });
  }
}
