// SPDX-License-Identifier: AGPL-3.0-or-later
// Drafts in Browse over the made-up library: the chip shows only while
// cards wait, each draft says who wrote it and from what, and Keep and
// Discard act on one or all, Discard all asking first.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Note {
  by: string;
  source: string | null;
  passage: string | null;
}

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  addDraftCard(deck: string, kind: string, front: string, back: string, note: Note): string;
  suggestChange(id: string, change: { front: string | null; back: string | null; extra: string | null; tags: string[] | null; note: Note }): void;
  changedElsewhere(): void;
  draftIds(): Promise<string[]>;
  failWrites(fail: boolean): void;
  browseAsked(query: string, card: string | null): void;
  browse(query: { text: string; state: null; deck: string | null }, after: null, limit: number): Promise<{ total: number | null }>;
}

const DESKTOP: Note = { by: "Claude Desktop", source: "Cell notes", passage: "Ribosomes make protein." };

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function drafts(page: Page): Locator {
  return page.locator("[data-page=browse] [data-drafts]");
}

/** An empty library with a deck holding one card, and `count` drafts in it. */
async function library(page: Page, count: number): Promise<{ deck: string; card: string; drafts: string[] }> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  return page.evaluate(
    async ({ count, note }) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      const deck = await fake.createDeck("Cells", null);
      const card = fake.addCard(deck, "basic", "Mitochondria", "Powerhouse");
      const drafts = Array.from({ length: count }, (_, i) => fake.addDraftCard(deck, "basic", `Ribosome ${String(i)}`, "Makes protein", note));
      window.dispatchEvent(new Event("focus"));
      return { deck, card, drafts };
    },
    { count, note: DESKTOP },
  );
}

async function openBrowse(page: Page): Promise<void> {
  await page.keyboard.press("ControlOrMeta+2");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
}

function chip(page: Page): Locator {
  return page.locator("[data-page=browse] [data-drafts-chip]");
}

test("the_drafts_chip_appears_with_drafts", async ({ page }) => {
  const { deck } = await library(page, 0);
  await openBrowse(page);
  await expect(page.locator("[data-page=browse] [data-count-heading]")).toHaveText("1 card");
  await expect(chip(page)).toHaveCount(0);
  await page.evaluate(
    ({ deck, note }) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      fake.addDraftCard(deck, "basic", "Ribosome 0", "Makes protein", note);
      fake.addDraftCard(deck, "basic", "Ribosome 1", "Makes protein", note);
      window.dispatchEvent(new Event("focus"));
    },
    { deck, note: DESKTOP },
  );
  await expect(chip(page)).toHaveText("Drafts 2");
  await expect(page.locator("[data-page=browse] [data-count-heading]")).toHaveText("1 card");
  await chip(page).click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(2);
  const first = drafts(page).locator("[data-draft]").first();
  await expect(first).toContainText("Ribosome 0");
  await expect(first.locator("[data-from]")).toHaveText("From Claude Desktop, in Cell notes");
  await expect(first.locator("[data-passage]")).toHaveText("Ribosomes make protein.");
});

test("keeping_a_draft_moves_it_to_its_deck", async ({ page }) => {
  await library(page, 2);
  await openBrowse(page);
  await chip(page).click();
  const first = drafts(page).locator("[data-draft]").first();
  await first.getByRole("button", { name: "Keep" }).click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(1);
  await expect(chip(page)).toHaveText("Drafts 1");
  await drafts(page).getByRole("button", { name: "Keep all" }).click();
  await expect(chip(page)).toHaveCount(0);
  await expect(drafts(page)).toHaveCount(0);
  await expect(page.locator("[data-page=browse] [data-count-heading]")).toHaveText("3 cards");
  const kept = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "Ribosome", state: null, deck: null }, null, 10)).total;
  });
  expect(kept).toBe(2);
});

test("discard_all_asks_first", async ({ page }) => {
  await library(page, 3);
  await openBrowse(page);
  await chip(page).click();
  await drafts(page).getByRole("button", { name: "Discard all" }).click();
  const ask = drafts(page).locator("[data-discard-ask]");
  await expect(ask).toContainText("Discard all 3 waiting? Drafts go to Recently deleted.");
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(3);
  await drafts(page).getByRole("button", { name: "Discard all" }).click();
  await drafts(page).locator("[data-discard-ask]").getByRole("button", { name: "Discard 3" }).click();
  await expect(chip(page)).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.draftIds())).toEqual([]);
});

test("a_suggestion_shows_what_it_changes", async ({ page }) => {
  const { card } = await library(page, 0);
  await page.evaluate(
    ({ card, note }) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      fake.suggestChange(card, { front: null, back: "The cell's power plant", extra: null, tags: null, note: { ...note, by: "Claude Code", source: null, passage: null } });
      window.dispatchEvent(new Event("focus"));
    },
    { card, note: DESKTOP },
  );
  await openBrowse(page);
  await expect(chip(page)).toHaveText("Drafts 1");
  await chip(page).click();
  const change = drafts(page).locator("[data-suggestion]");
  await expect(change.locator("[data-from]")).toHaveText("Suggested by Claude Code");
  await expect(change.locator("[data-field]")).toHaveCount(1);
  await expect(change.locator("[data-field=back] [data-now]")).toContainText("Powerhouse");
  await expect(change.locator("[data-field=back] [data-suggested]")).toContainText("The cell's power plant");
  await change.getByRole("button", { name: "Keep" }).click();
  await expect(chip(page)).toHaveCount(0);
});

test("a_change_through_the_api_shows_at_once", async ({ page }) => {
  const { deck } = await library(page, 0);
  await openBrowse(page);
  await expect(chip(page)).toHaveCount(0);
  await page.evaluate(
    ({ deck, note }) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      fake.addDraftCard(deck, "basic", "Golgi", "Packs", note);
      fake.changedElsewhere();
    },
    { deck, note: DESKTOP },
  );
  await expect(chip(page)).toHaveText("Drafts 1");
});

test("a_failed_keep_says_so_and_offers_to_try_again", async ({ page }) => {
  await library(page, 2);
  await openBrowse(page);
  await chip(page).click();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(true));
  await drafts(page).getByRole("button", { name: "Keep all" }).click();
  const failed = page.locator("[data-page=browse] [data-drafts-failed]");
  await expect(failed).toContainText("couldn't");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(false));
  await failed.getByRole("button", { name: "Try again" }).click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(2);
});

test("another_app_asking_to_show_one_card_opens_it", async ({ page }) => {
  const { card } = await library(page, 2);
  await page.evaluate((card) => (window as unknown as { kataFake: Fake }).kataFake.browseAsked("", card), card);
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await expect(top(page)).toContainText("Mitochondria");
});

test("another_app_asking_to_show_several_searches_browse", async ({ page }) => {
  await library(page, 2);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.browseAsked("Ribosome", null));
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await expect(top(page).getByRole("searchbox")).toHaveValue("Ribosome");
});

test("more_than_a_hundred_drafts_all_show", async ({ page }) => {
  await library(page, 101);
  await openBrowse(page);
  await chip(page).click();
  const more = drafts(page).getByRole("button", { name: /Show more/ });
  for (let i = 0; i < 5; i += 1) await more.click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(101);
  await expect(page.locator("[data-drafts-failed]")).toHaveCount(0);
});

test("a_draft_changed_since_it_showed_waits_and_says_so", async ({ page }) => {
  const { drafts: [draft] } = await library(page, 1);
  await openBrowse(page);
  await chip(page).click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(1);
  // Changed with no word to the screen, as one landing between a read and a press.
  await page.evaluate(
    ({ draft, note }) => (window as unknown as { kataFake: Fake }).kataFake.suggestChange(draft ?? "", { front: "Ribosomes", back: null, extra: null, tags: null, note }),
    { draft, note: DESKTOP },
  );
  await drafts(page).getByRole("button", { name: "Keep", exact: true }).click();
  await expect(drafts(page).locator("[data-changed]")).toHaveText("1 card changed since it showed, so it still waits: look at it again.");
  await expect(drafts(page).locator("[data-draft]")).toContainText("Ribosomes");
  expect(await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.draftIds())).toEqual([draft]);
  // A later Keep that fails says so, and the earlier count doesn't come back with the list.
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(true));
  await drafts(page).getByRole("button", { name: "Keep", exact: true }).click();
  const failed = page.locator("[data-page=browse] [data-drafts-failed]");
  await expect(failed).toContainText("couldn't");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(false));
  await failed.getByRole("button", { name: "Try again" }).click();
  await expect(drafts(page).locator("[data-draft]")).toHaveCount(1);
  await expect(drafts(page).locator("[data-changed]")).toHaveCount(0);
});
