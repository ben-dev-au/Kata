// SPDX-License-Identifier: AGPL-3.0-or-later
// Home's spacing steps on the other pages (decision 172): 24 px above a
// part's heading, 16 px inside a panel or a "nothing here" box.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

type Fake = {
  createDeck(name: string, collection: string | null): Promise<string>;
  createCollection(name: string): Promise<string>;
};

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

/** A length in px from the page's root size, so 17 px iPhone text scales with it. */
async function rem(page: Page, size: number): Promise<string> {
  const root = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
  return `${String(root * size)}px`;
}

async function style(target: Locator, name: "marginTop" | "paddingTop" | "paddingBottom"): Promise<string> {
  return target.evaluate((el, name) => getComputedStyle(el)[name], name);
}

async function openDeck(page: Page, name: string): Promise<void> {
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: new RegExp(`^${name}$`) }) }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(name);
}

/** Opens Home, then makes a deck or a collection with nothing in it. */
async function made(page: Page, kind: "deck" | "collection", name: string): Promise<void> {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.evaluate(
    async ([kind, name]) => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      if (kind === "deck") await fake.createDeck(name, null);
      else await fake.createCollection(name);
      window.dispatchEvent(new Event("focus"));
    },
    [kind, name] as const,
  );
}

test("the_deck_page_s_headings_and_panel_use_home_s_steps", async ({ page }) => {
  await page.goto("/");
  await openDeck(page, "Anatomy");
  const deck = top(page);
  // The cards heading never starts a column, so it always has the gap above it.
  const cards = deck.locator(".head", { has: page.getByRole("heading", { level: 2, name: "Cards" }) });
  expect(await style(cards, "marginTop")).toBe(await rem(page, 1.5));
  const panel = deck.locator("[data-progress] .panel");
  expect(await style(panel, "paddingTop")).toBe(await rem(page, 1));
  expect(await style(panel, "paddingBottom")).toBe(await rem(page, 1));
});

test("an_empty_deck_s_box_uses_home_s_step", async ({ page }) => {
  await made(page, "deck", "Blank slate");
  await openDeck(page, "Blank slate");
  const empty = top(page).getByText("This deck is empty.");
  expect(await style(empty, "paddingTop")).toBe(await rem(page, 1));
  expect(await style(empty, "paddingBottom")).toBe(await rem(page, 1));
});

test("an_empty_collection_s_box_uses_home_s_step", async ({ page }) => {
  await made(page, "collection", "Empty shelf");
  await page.keyboard.press("ControlOrMeta+2");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await top(page).locator("[data-collection]").filter({ hasText: "Empty shelf" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  const empty = top(page).getByText("Nothing here yet.");
  expect(await style(empty, "paddingTop")).toBe(await rem(page, 1));
  expect(await style(empty, "paddingBottom")).toBe(await rem(page, 1));
});

for (const [kind, words] of [["archived", "Nothing archived."], ["deleted", "Nothing deleted"]] as const) {
  test(`the_${kind}_page_s_empty_box_uses_home_s_step`, async ({ page }) => {
    await page.goto("/");
    await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
    await openTopic(page, kind);
    const empty = top(page).getByText(words);
    await expect(empty).toBeVisible();
    expect(await style(empty, "paddingTop")).toBe(await rem(page, 1));
    expect(await style(empty, "paddingBottom")).toBe(await rem(page, 1));
  });
}

test("deck_settings_headings_use_home_s_step", async ({ page }) => {
  await page.goto("/");
  await page.locator("[data-page=home] [data-deck]").first().click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  // From the bottom of the box before each heading to the heading.
  const gaps = await top(page).evaluate((el) => {
    const boxes = [...el.querySelectorAll(".panel")].map((p) => p.getBoundingClientRect().bottom);
    return [...el.querySelectorAll(".head")].slice(1).map((head) => {
      const at = head.getBoundingClientRect().top;
      return Math.round(at - Math.max(...boxes.filter((bottom) => bottom <= at + 1)));
    });
  });
  expect(gaps.length).toBeGreaterThanOrEqual(3);
  for (const gap of gaps) expect(`${String(gap)}px`, gaps.join(", ")).toBe(await rem(page, 1.5));
});
