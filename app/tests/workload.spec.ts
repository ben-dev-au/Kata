// SPDX-License-Identifier: AGPL-3.0-or-later
// Your time over the made-up library: the daily time, easy days and
// holidays saved as they change; a deck's assessment dates and its
// nice-to-learn mark; and a card's own mark, in the editor.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Workload {
  dailyMinutes: number | null;
  easyDays: number[];
  holidays: { from: string; to: string }[];
  newPerDay: number;
  earlyDays: number;
  currentShare: number;
  currentDays: number;
  nearDays: number;
  finalDays: number;
  finalCards: string;
}

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  workload(): Promise<Workload>;
  decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; assessments: string[]; nice: boolean }[] }>;
  cardForEdit(id: string): Promise<{ nice: boolean } | null>;
  today(day: { zone: string; now: number }): Promise<{ budgetMs: number | null }>;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

/** Wait until no page is sliding, so a click lands where it aims. */
async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

async function workload(page: Page): Promise<Workload> {
  return page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.workload());
}

/** An empty library with one deck of `cards` cards; the deck's id and the cards'. */
async function library(page: Page, cards = 1): Promise<{ deck: string; ids: string[] }> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  return page.evaluate(async (cards) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const deck = await fake.createDeck("Capitals", null);
    const ids = Array.from({ length: cards }, (_, i) => fake.addCard(deck, "basic", `Q ${String(i)}`, "A"));
    window.dispatchEvent(new Event("focus"));
    return { deck, ids };
  }, cards);
}

async function yourTime(page: Page): Promise<Locator> {
  await page.locator("[data-place=you]").first().click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("You");
  const section = top(page).locator("section[aria-labelledby=your-time]");
  await expect(section.getByRole("group", { name: "Daily time" }).getByRole("button", { name: "No limit" })).toHaveAttribute("aria-pressed", "true");
  return section;
}

async function openDeck(page: Page): Promise<void> {
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Capitals") }) }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Capitals");
  await still(page);
}

test("your_time_saves_the_daily_time_easy_days_and_holidays", async ({ page }) => {
  await library(page);
  const section = await yourTime(page);
  const daily = section.getByRole("group", { name: "Daily time" });
  await daily.getByRole("button", { name: "15", exact: true }).click();
  await expect(daily.getByRole("button", { name: "15", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect.poll(async () => (await workload(page)).dailyMinutes).toBe(15);
  // Saved to the library, so today's view reads it.
  const budget = await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.today({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() }));
  expect(budget.budgetMs).toBe(15 * 60_000);

  const easy = section.getByRole("group", { name: "Easy days" });
  await easy.getByRole("button", { name: "Sunday" }).click();
  await easy.getByRole("button", { name: "Saturday" }).click();
  await expect(easy.getByRole("button", { name: "Saturday" })).toHaveAttribute("aria-pressed", "true");
  await expect.poll(async () => (await workload(page)).easyDays).toEqual([6, 7]);

  await section.getByLabel("From", { exact: true }).fill("2027-01-04");
  await section.getByLabel("To", { exact: true }).fill("2027-01-08");
  await section.getByRole("button", { name: "Add holiday" }).click();
  await expect(section.locator("[data-holiday]")).toHaveText([/^4 January to 8 January 2027/]);
  await expect.poll(async () => (await workload(page)).holidays).toEqual([{ from: "2027-01-04", to: "2027-01-08" }]);
  await section.locator("[data-holiday]").getByRole("button", { name: /^Remove/ }).click();
  await expect(section.locator("[data-holiday]")).toHaveCount(0);
  await expect.poll(async () => (await workload(page)).holidays).toEqual([]);

  await daily.getByRole("button", { name: "No limit" }).click();
  await expect.poll(async () => (await workload(page)).dailyMinutes).toBeNull();
});

test("the_study_settings_that_sync_are_saved", async ({ page }) => {
  await library(page);
  await yourTime(page);
  const study = top(page).locator("section[aria-labelledby=study]");
  const pick = async (group: string, name: string) => {
    const button = top(page).getByRole("group", { name: group, exact: true }).getByRole("button", { name, exact: true });
    await button.click();
    await expect(button).toHaveAttribute("aria-pressed", "true");
  };
  await expect(study.getByRole("group", { name: "New cards a day", exact: true }).getByRole("button", { name: "20", exact: true })).toHaveAttribute("aria-pressed", "true");
  await pick("New cards a day", "30");
  await pick("Study early before a holiday", "Off");
  const time = top(page).locator("section[aria-labelledby=your-time]");
  await time.getByText("More", { exact: true }).click();
  await pick("Current topics' share", "75%");
  await pick("Cards count as current for", "7 days");
  await pick("Learn-by window", "10 days before");
  await expect(time.getByRole("group", { name: "In those last days", exact: true }).getByRole("button", { name: "Cards you'd likely forget", exact: true })).toHaveAttribute("aria-pressed", "true");
  await pick("Last days before a learn-by date", "3 days");
  await pick("In those last days", "Every card");
  await expect.poll(async () => await workload(page)).toMatchObject({ newPerDay: 30, earlyDays: 0, currentShare: 75, currentDays: 7, nearDays: 10, finalDays: 3, finalCards: "every_card" });
});

test("a_holiday_that_ends_before_it_starts_is_not_added", async ({ page }) => {
  await library(page);
  const section = await yourTime(page);
  await section.getByLabel("From", { exact: true }).fill("2027-01-08");
  await section.getByLabel("To", { exact: true }).fill("2027-01-04");
  await section.getByRole("button", { name: "Add holiday" }).click();
  await expect(section.locator("[data-holiday-problem]")).toHaveText("A holiday ends on or after the day it starts.");
  expect((await workload(page)).holidays).toEqual([]);
});

test("a_decks_learn_by_dates_and_nice_mark_are_saved", async ({ page }) => {
  const { deck } = await library(page);
  await openDeck(page);
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  const course = top(page).locator("section[data-course]");
  await course.getByLabel("Learn by", { exact: true }).fill("2027-03-01");
  await course.getByRole("button", { name: "Add date" }).click();
  await course.getByLabel("Learn by", { exact: true }).fill("2027-02-01");
  await course.getByRole("button", { name: "Add date" }).click();
  await expect(course.locator("[data-assessment]")).toHaveText([/^Learn by 1 February 2027/, /^Learn by 1 March 2027/]);
  const saved = () =>
    page.evaluate(async (deck) => {
      const found = (await (window as unknown as { kataFake: Fake }).kataFake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((d) => d.id === deck);
      return { assessments: found?.assessments, nice: found?.nice };
    }, deck);
  await expect.poll(saved).toEqual({ assessments: ["2027-02-01", "2027-03-01"], nice: false });
  await course.locator("[data-assessment]").first().getByRole("button", { name: /^Remove/ }).click();
  await course.getByRole("button", { name: "Nice to learn" }).click();
  await expect(course.getByRole("button", { name: "Nice to learn" })).toHaveAttribute("aria-pressed", "true");
  await expect(course).toContainText("Cards in this deck can wait when your day is full.");
  await expect.poll(saved).toEqual({ assessments: ["2027-03-01"], nice: true });
});

test("a_card_is_marked_nice_to_learn_in_the_editor", async ({ page }) => {
  const { ids } = await library(page);
  const id = ids[0] ?? "";
  await openDeck(page);
  await top(page).locator(`[data-card="${id}"]`).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await still(page);
  await top(page).getByRole("button", { name: "Edit" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Edit card");
  await still(page);
  await top(page).getByText("More", { exact: true }).click();
  const nice = top(page).getByRole("button", { name: "Nice to learn" });
  await nice.click();
  await expect(nice).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => page.evaluate(async (id) => (await (window as unknown as { kataFake: Fake }).kataFake.cardForEdit(id))?.nice, id)).toBe(true);
});

test("with_a_daily_time_a_deck_offers_todays_part_and_everything_due", async ({ page }) => {
  await page.goto("/");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: { setSetting(n: string, v: string): Promise<void> } }).kataFake.setSetting("daily_minutes", "5");
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly("Anatomy") }) }).click();
  await still(page);
  const today = top(page).locator("[data-mode=review]");
  const all = top(page).locator("[data-mode=review-all]");
  await expect(today).toContainText(/^Review today's \d+/);
  await expect(all).toContainText(/^\d+ due in all/);
  const share = Number(/Review today's (\d+)/.exec((await today.textContent()) ?? "")?.[1]);
  await all.click();
  const left = page.locator("[data-review] [data-left]");
  await expect(left).toHaveText(/^\d+ left$/);
  expect(Number(/^(\d+)/.exec((await left.textContent()) ?? "")?.[1])).toBeGreaterThan(share);
});

test("a_deck_with_an_assessment_says_the_minutes_a_day_its_new_cards_take", async ({ page }) => {
  const { deck } = await library(page, 100);
  const until = await page.evaluate(async (deck) => {
    const fake = (window as unknown as { kataFake: { setSetting(n: string, v: string): Promise<void>; setDeckCourse(d: string, c: { assessments: string[] }): Promise<void> } }).kataFake;
    const inDays = (n: number) => {
      const day = new Date();
      day.setDate(day.getDate() + n);
      return day;
    };
    const date = inDays(7);
    const text = `${String(date.getFullYear())}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
    await fake.setDeckCourse(deck, { assessments: [text] });
    await fake.setSetting("daily_minutes", "60");
    window.dispatchEvent(new Event("focus"));
    return new Intl.DateTimeFormat("en-AU", { day: "numeric", month: "long", year: "numeric" }).format(inDays(4));
  }, deck);
  await openDeck(page);
  // 100 new cards over the 5 days before the last 2: 20 a day at 25 s each.
  const plan = top(page).locator("[data-plan]");
  // Shown as minutes a day and a date stamp (decision 126 b); said as the sentence, read as text.
  await expect(plan).toMatchAriaSnapshot(`- paragraph: About 9 minutes a day learns its new cards by ${until}.`);
  await expect(plan).toContainText("9 min a day");
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: { setSetting(n: string, v: string): Promise<void> } }).kataFake.setSetting("daily_minutes", "5");
    window.dispatchEvent(new Event("focus"));
  });
  await expect(plan).toMatchAriaSnapshot(
    `- paragraph: About 9 minutes a day learns its new cards by ${until}. That's more than your daily time.`,
  );
  await expect(plan).toContainText("More than your daily time.");
});
