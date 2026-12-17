// SPDX-License-Identifier: AGPL-3.0-or-later
// Stats (decision 69): mastered over time, cards studied each day, right
// first time and the next week's load, each chart with a table to read;
// progress without pressure, so no streaks or rankings.
import { expect, test, type Page } from "@playwright/test";

const BREAKPOINT = 760;
const isWide = (page: Page) => (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
const top = (page: Page) => page.locator("[data-page][data-top]");

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  answerElsewhere(p: { card: string; key: string }, grade: string, ms: number, at: number): void;
  setSetting(name: string, value: string): Promise<void>;
  stats(day: { zone: string; now: number }): Promise<{ mastered: [number, number][] }>;
  slowStats(ms: number): void;
  failStats(fail: boolean): void;
  changedElsewhere(): void;
}

async function openStats(page: Page) {
  await page.locator(isWide(page) ? "[data-sidebar]" : "[data-tabs]").locator("[data-place=stats]").click();
  await expect(top(page)).toHaveAttribute("data-page", "stats");
}

/** Two cards answered today: one Again then Good, one Good; and a daily time of `minutes`. */
async function studyToday(page: Page, minutes: number) {
  await page.evaluate(async (daily) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const deck = await fake.createDeck("Words", null);
    const one = fake.addCard(deck, "basic", "one", "un");
    const two = fake.addCard(deck, "basic", "two", "deux");
    const now = Date.now();
    fake.answerElsewhere({ card: one, key: "front" }, "again", 8_000, now - 3_000);
    fake.answerElsewhere({ card: one, key: "front" }, "good", 8_000, now - 2_000);
    fake.answerElsewhere({ card: two, key: "front" }, "good", 8_000, now - 1_000);
    await fake.setSetting("daily_minutes", String(daily));
  }, minutes);
}

test("stats_show_mastered_studied_right_first_time_and_next_week", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await studyToday(page, 20);
  const mastered = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const stats = await fake.stats({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() });
    return stats.mastered.at(-1)?.[1] ?? 0;
  });
  await openStats(page);
  const stats = top(page);
  await expect(stats.getByRole("heading", { level: 1 })).toHaveText("Stats");
  await expect(stats.getByText("Progress counts. Gaps don't.")).toBeVisible();
  const masteredPart = stats.getByRole("region", { name: "Mastered" });
  await expect(masteredPart.locator("[data-now]")).toHaveText(mastered.toLocaleString("en-AU"));
  await expect(masteredPart.locator("svg")).toBeVisible();
  const studied = stats.getByRole("region", { name: "Studied" });
  await expect(studied).toContainText("2 cards in the last 30 days");
  await expect(stats.getByRole("region", { name: "Right first time" }).locator("[data-share]")).toHaveText("50%");
  const week = stats.getByRole("region", { name: "Next 7 days" });
  await expect(week).toContainText("Your daily time is 20 min.");
  await expect(week.locator("[data-day]")).toHaveCount(7);
  await expect(week.locator("[data-day]").first()).toContainText("Today");
});

test("a_day_over_the_daily_time_says_so_in_words", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  // The smallest daily time; the made-up library has about 11 minutes due today.
  await studyToday(page, 5);
  await openStats(page);
  const today = top(page).getByRole("region", { name: "Next 7 days" }).locator("[data-day]").first();
  await expect(today).toContainText("over");
  await expect(today).toHaveAttribute("data-over", "");
});

test("empty_stats_say_what_to_do", async ({ page }) => {
  await page.goto("/?library=empty");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await openStats(page);
  await expect(top(page).getByText("Study a deck and your progress shows here.")).toBeVisible();
  await expect(top(page).locator("svg[data-chart]")).toHaveCount(0);
});

test("cards_due_with_nothing_studied_lately_still_show_the_week", async ({ page }) => {
  await page.goto("/?library=empty");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  // Answered Again 40 days ago and never since: nothing mastered, nothing
  // studied in the last 30 days, but the card is due now.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const deck = await fake.createDeck("Words", null);
    const card = fake.addCard(deck, "basic", "one", "un");
    fake.answerElsewhere({ card, key: "front" }, "again", 8_000, Date.now() - 40 * 86_400_000);
  });
  await openStats(page);
  await expect(top(page).getByRole("heading", { name: "Next 7 days" })).toBeVisible();
  await expect(top(page).getByText("Study a deck and your progress shows here.")).toHaveCount(0);
});

test("stats_wait_quietly_while_counting", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowStats(1_500));
  await openStats(page);
  await expect(top(page).getByText("Counting your progress.")).toBeVisible();
  await expect(top(page).getByRole("alert")).toHaveCount(0);
  await expect(top(page).getByRole("progressbar")).toHaveCount(0);
  await expect(top(page).getByRole("region", { name: "Mastered" })).toBeVisible({ timeout: 10_000 });
  await expect(top(page).getByText("Counting your progress.")).toHaveCount(0);
});

test("stats_that_cant_be_read_say_so_and_can_be_tried_again", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failStats(true));
  await openStats(page);
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't count your progress.");
  await expect(top(page).getByText("Counting your progress.")).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failStats(false));
  await top(page).getByRole("button", { name: "Try again" }).click();
  await expect(top(page).getByRole("region", { name: "Mastered" })).toBeVisible();
  await expect(top(page).getByRole("alert")).toHaveCount(0);
});

test("a_refresh_that_fails_says_so_and_keeps_the_stats", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await openStats(page);
  await expect(top(page).getByRole("region", { name: "Mastered" })).toBeVisible();
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    fake.failStats(true);
    fake.changedElsewhere();
  });
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't update your progress. These are the last counts.");
  await expect(top(page).getByRole("region", { name: "Mastered" })).toBeVisible();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failStats(false));
  await top(page).getByRole("button", { name: "Try again" }).click();
  await expect(top(page).getByRole("alert")).toHaveCount(0);
  await expect(top(page).getByRole("region", { name: "Mastered" })).toBeVisible();
});

test("charts_have_a_table_for_screen_readers", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await studyToday(page, 20);
  await openStats(page);
  const stats = top(page);
  for (const chart of await stats.locator("svg[data-chart]").all()) {
    await expect(chart).toHaveAttribute("aria-hidden", "true");
  }
  const studied = stats.getByRole("table", { name: "Cards studied each day" });
  await expect(studied.locator("tbody tr")).toHaveCount(30);
  await expect(studied.locator("tbody tr").last()).toContainText("Today");
  await expect(studied.locator("tbody tr").last()).toContainText("2");
  const week = stats.getByRole("table", { name: "Due over the next 7 days" });
  await expect(week.locator("tbody tr")).toHaveCount(7);
  await expect(stats.getByRole("table", { name: "Cards mastered, by day" }).locator("tbody tr").first()).toBeAttached();
});

test("no_streaks_or_rankings_anywhere", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await studyToday(page, 20);
  await openStats(page);
  await expect(top(page).getByRole("region", { name: "Mastered" })).toBeVisible();
  const text = (await top(page).textContent()) ?? "";
  expect(text).not.toMatch(/streak|rank|best/i);
});
