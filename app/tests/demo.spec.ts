// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo, built by scripts/build-demo.sh and served as static files:
// the real core in the browser, over the sample decks, offline after the
// first visit, and asking nothing of any other site. Run with
// `pnpm exec playwright test -c playwright.demo.config.ts`.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

const BREAKPOINT = 760;
const DECKS = ["Git", "Maths", "Rust", "Spanish"];

const home = (page: Page) => page.locator("[data-page=home]");
const layer = (page: Page) => page.locator("[data-review]");
const card = (page: Page) => layer(page).locator("[data-review-card]");

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

function deck(page: Page, name: string): Locator {
  return home(page).locator("[data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly(name) }) });
}

function place(page: Page, where: string): Locator {
  const wide = (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
  return page.locator(wide ? "[data-sidebar]" : "[data-tabs]").locator(`[data-place=${where}]`);
}

async function opened(page: Page): Promise<void> {
  await page.goto("./");
  await expect(deck(page, "Rust")).toBeVisible({ timeout: 20_000 });
}

/** Review the Rust deck; how many cards it says are left. */
async function reviewRust(page: Page): Promise<number> {
  await deck(page, "Rust").click();
  await page.locator("[data-page][data-top] [data-mode=review]").click();
  await expect(card(page)).toBeVisible();
  return left(page);
}

async function left(page: Page): Promise<number> {
  const text = (await layer(page).locator("[data-left]").textContent()) ?? "";
  const match = /^(\d+) left$/.exec(text.trim());
  if (!match) throw new Error(`not a count: ${text}`);
  return Number(match[1]);
}

/** Back to the sample decks as new, from Settings. */
async function startAgain(page: Page): Promise<void> {
  await openTopic(page, "about");
  await page.getByRole("button", { name: "Start again" }).click();
  await expect(deck(page, "Rust")).toBeVisible({ timeout: 20_000 });
}

async function answerGood(page: Page): Promise<void> {
  const before = await card(page).getAttribute("data-prompt");
  await page.keyboard.press("Space");
  await expect(card(page)).toHaveAttribute("data-shown", "");
  await page.keyboard.press("2");
  // The next card, or the finished screen, which shows none.
  await expect.poll(async () => ((await card(page).count()) > 0 ? card(page).getAttribute("data-prompt") : null)).not.toBe(before);
}

test("the_demo_opens_on_its_sample_decks", async ({ page }) => {
  await opened(page);
  for (const name of DECKS) await expect(deck(page, name)).toBeVisible();
});

test("nothing_is_fetched_from_elsewhere", async ({ page, baseURL }) => {
  const elsewhere: string[] = [];
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (url.protocol !== "data:" && url.protocol !== "blob:" && url.origin !== new URL(baseURL ?? "").origin) elsewhere.push(url.href);
  });
  await opened(page);
  const count = await reviewRust(page);
  for (let i = 0; i < count; i++) await answerGood(page);
  // Leave the finished screen, which covers the tabs.
  await page.keyboard.press("Escape");
  await expect(layer(page)).toBeHidden();
  await place(page, "settings").click();
  expect(elsewhere).toEqual([]);
});

test("it_loads_offline_after_the_first_visit", async ({ page, context }) => {
  await opened(page);
  await page.evaluate(() => navigator.serviceWorker.ready);
  await context.setOffline(true);
  await page.reload();
  await expect(deck(page, "Rust")).toBeVisible({ timeout: 20_000 });
  await context.setOffline(false);
});

test("progress_is_kept_across_visits", async ({ playwright, browserName, baseURL }, testInfo) => {
  // A kept profile, as a returning visitor has: WebKit refuses its private
  // storage to a throwaway one, as in private browsing. Playwright's WebKit
  // keeps that storage in one place for every profile, so the demo starts
  // again first, and is left fresh.
  const profile = mkdtempSync(join(tmpdir(), "kata-demo-"));
  const context = await playwright[browserName].launchPersistentContext(profile, {
    ...(baseURL === undefined ? {} : { baseURL }),
    viewport: testInfo.project.use.viewport ?? null,
  });
  try {
    const page = context.pages()[0] ?? (await context.newPage());
    await opened(page);
    await startAgain(page);
    const before = await reviewRust(page);
    for (let i = 0; i < 3; i++) await answerGood(page);
    // Leave as a person does: closing waits for the answers to be saved.
    // (A page reloaded within moments of an answer loses what it hadn't
    // yet handed to the core, as its worker goes with it.)
    await page.keyboard.press("Escape");
    await expect(layer(page)).toBeHidden();
    await page.reload();
    await expect(deck(page, "Rust")).toBeVisible({ timeout: 20_000 });
    expect(await reviewRust(page)).toBe(before - 3);
    await page.keyboard.press("Escape");
    await expect(layer(page)).toBeHidden();
    await startAgain(page);
  } finally {
    await context.close();
    rmSync(profile, { recursive: true, force: true });
  }
});

test("it_says_whether_progress_is_kept", async ({ page, browserName }) => {
  await opened(page);
  await openTopic(page, "about");
  // A throwaway WebKit profile has no private storage, as the spike found.
  await expect(page.locator("[data-keeps-progress]")).toHaveAttribute("data-keeps-progress", browserName === "webkit" ? "no" : "yes");
});

test("start_again_resets_the_sample_decks", async ({ page }) => {
  await opened(page);
  const before = await reviewRust(page);
  await answerGood(page);
  await page.keyboard.press("Escape");
  await startAgain(page);
  expect(await reviewRust(page)).toBe(before);
});

test("sync_image_files_import_and_connections_are_not_offered", async ({ page }) => {
  await opened(page);
  await place(page, "settings").click();
  await expect(page.locator("[data-page=settings]")).toBeVisible();
  await expect(page.getByText("Sync and backups")).toHaveCount(0);
  await expect(page.getByText("Connections")).toHaveCount(0);
  await place(page, "home").click();
  await home(page).getByRole("button", { name: "New", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "Import…" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await deck(page, "Rust").click();
  await page.locator("[data-page][data-top]").getByRole("button", { name: /^Add/ }).first().click();
  await expect(page.getByRole("button", { name: "Image" })).toHaveCount(0);
});

test("a_second_tab_says_the_demo_is_open_elsewhere", async ({ page, context }) => {
  await opened(page);
  const second = await context.newPage();
  await second.goto("./");
  await expect(second.getByText(/open in another tab/i)).toBeVisible({ timeout: 20_000 });
  await expect(deck(page, "Rust")).toBeVisible();
});

test("no_built_file_holds_a_home_folder", () => {
  // The release checks' own scan, over every built file.
  const app = join(import.meta.dirname, "..");
  const found = execFileSync(join(app, "..", "scripts", "home-folders.sh"), [join(app, "dist-demo")], { encoding: "utf8" });
  expect(found).toBe("");
});
