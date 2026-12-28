// SPDX-License-Identifier: AGPL-3.0-or-later
// Each page says what it is and where back goes (decision 175), and the
// parts of every page have one kind of heading.
import { expect, test, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

const top = (page: Page) => page.locator("[data-page][data-top]");
const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= 760;
const openDeck = async (page: Page, name: string) => {
  await page.goto("/");
  await page.locator("[data-page=home] [data-deck]").filter({ hasText: name }).first().click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
};

test("a_deck_page_says_it_is_a_deck_and_where", async ({ page }) => {
  await openDeck(page, "Anatomy");
  await expect(top(page).locator("[data-deck-path]")).toHaveText("Deck in Medicine");
  // More than one shape: an empty square looks like a sign the font lacks.
  expect(await top(page).locator("[data-deck-path] svg path").count()).toBeGreaterThan(1);
  await openDeck(page, "German");
  await expect(top(page).locator("[data-deck-path]")).toHaveText("Deck, not in a collection");
});

test("a_deck_inside_one_in_no_collection_says_so_plainly", async ({ page }) => {
  await page.goto("/");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const { kataFake } = window as unknown as { kataFake: { deckNamed(name: string): string; createDeck(name: string, collection: null): Promise<string>; moveDecks(ids: string[], parent: string, collection: null): Promise<void> } };
    const inside = await kataFake.createDeck("Cases", null);
    await kataFake.moveDecks([inside], kataFake.deckNamed("German"), null);
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").filter({ hasText: "German" }).first().click();
  await top(page).locator("[data-deck]").filter({ hasText: "Cases" }).first().click();
  await expect(top(page).locator("h1")).toHaveText("Cases");
  await expect(top(page).locator("[data-deck-path]")).toHaveText(/^Deck,\s*not in a collection\s*›\s*German$/);
});

test("a_collection_page_says_it_is_one_and_what_it_holds", async ({ page }) => {
  await openDeck(page, "Anatomy");
  await top(page).getByRole("button", { name: "Medicine", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await expect(top(page).locator("[data-kind]")).toHaveText("Collection, 3 decks");
});

test("back_names_the_page_it_goes_to", async ({ page }) => {
  await openDeck(page, "Anatomy");
  await expect(top(page).getByRole("button", { name: "Back to Home" })).toHaveText("Home");
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await expect(top(page).getByRole("button", { name: "Back to Anatomy" })).toHaveText("Anatomy");
  await page.locator("[data-place=browse]").first().click();
  await top(page).locator("[data-card]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await expect(top(page).getByRole("button", { name: "Back to Browse" })).toBeVisible();
});

test("a_long_name_is_cut_short_in_back", async ({ page }) => {
  await page.goto("/?library=names");
  await page.locator("[data-page=home] [data-deck]").first().click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  const back = top(page).getByRole("button", { name: /^Back to / });
  await expect(back).toBeVisible();
  const { width, height, room } = await back.evaluate((el) => ({ width: el.getBoundingClientRect().width, height: el.getBoundingClientRect().height, room: (el.closest("[data-page]")?.clientWidth ?? 0) - 36 }));
  expect(width).toBeLessThanOrEqual(Math.min(320, room) + 1);
  expect(height).toBeLessThanOrEqual(50);
});

test("the_sidebar_marks_collections_apart_from_their_decks", async ({ page }) => {
  test.skip(!wide(page), "the phone has no sidebar");
  await page.goto("/");
  const side = page.locator("[data-sidebar]");
  await expect(side.locator("[data-sidebar-collection]")).toHaveText(["Languages", "Medicine", "Programming", "Not in a collection"]);
  await expect(side.locator("[data-sidebar-collection] svg")).toHaveCount(3);
  // The decks line up with each other, in from their collection's name.
  const lefts = await side.locator("[data-sidebar-deck] .name").evaluateAll((els) => [...new Set(els.map((el) => Math.round(el.getBoundingClientRect().left)))]);
  expect(lefts).toHaveLength(1);
});

test("every_page_heads_its_parts_alike", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  const root = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
  const heads = () =>
    top(page)
      .locator("h2.section")
      .evaluateAll((els) => els.map((el) => ({ text: el.textContent, size: getComputedStyle(el).fontSize, rule: getComputedStyle(el).boxShadow !== "none" })));
  const check = async (name: string) => {
    const found = await heads();
    expect(found.length, name).toBeGreaterThan(0);
    for (const head of found) expect(head, `${name}, ${head.text}`).toMatchObject({ size: `${String(root * 1.0625)}px`, rule: true });
  };
  for (const place of ["browse", "stats"]) {
    await page.locator(`[data-place=${place}]`).first().click();
    await expect(top(page).locator("h2.section").first()).toBeVisible();
    await check(place);
  }
  for (const topic of ["daily-time", "sync", "connections"] as const) {
    await page.locator("[data-place=home]").first().click();
    await openTopic(page, topic);
    await expect(top(page).locator("h2.section").nth(1)).toBeVisible();
    await check(topic);
  }
});
