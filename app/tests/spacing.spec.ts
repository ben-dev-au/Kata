// SPDX-License-Identifier: AGPL-3.0-or-later
// Home's spacing steps on the other pages (decision 172): 24 px above a
// part's heading, 16 px inside a panel or a "nothing here" box.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";
import { setTextSize } from "./text-size";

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

test("piles_never_reach_each_other_or_the_line_above", async ({ page }) => {
  // Loose sheets turn, and a turn swings a wide pile's corners further.
  // Without motion, so an opened pile is measured where it ends.
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const width of [390, 700, 1280, 1800]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/");
    await expect(page.locator("[data-page=home] [data-sheet]").first()).toBeAttached();
    for (const where of ["home", "expanded", "choosing", "collection"]) {
      if (where === "expanded") {
        // Spanish verbs, with French and Japanese kana inside it.
        await page.evaluate(async () => {
          const fake = (window as unknown as { kataFake: { deckNamed(name: string): string; moveDecks(ids: string[], parent: string, collection: null): Promise<void> } }).kataFake;
          await fake.moveDecks([fake.deckNamed("French"), fake.deckNamed("Japanese kana")], fake.deckNamed("Spanish verbs"), null);
          window.dispatchEvent(new Event("focus"));
        });
        // Kept open from the width before, it isn't pressed again.
        const expand = top(page).locator("[data-expand]").first();
        if ((await expand.getAttribute("aria-expanded")) === "false") await expand.click();
        await expect(top(page).locator(".kids .item")).toHaveCount(2);
      }
      if (where === "choosing") {
        await top(page).locator("[data-select]").click();
        await expect(top(page).locator("[data-choose]").first()).toBeVisible();
      }
      if (where === "collection") {
        await top(page).locator("[data-select]").click();
        await page.locator("[data-page=home] [data-open-collection]").first().click();
        await expect(top(page)).toHaveAttribute("data-page", "collection");
        await expect(top(page).locator("[data-sheet]").first()).toBeAttached();
      }
      const seen = await top(page).evaluate((el) => {
        const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
        // Offsets from the page, which may still be sliding in.
        const from = el.getBoundingClientRect();
        const piles = [...el.querySelectorAll(".item")].map((item) => {
          const parts = [...item.querySelectorAll(".card, [data-sheet]")].map((part) => part.getBoundingClientRect());
          return { left: item.getBoundingClientRect().left, right: item.getBoundingClientRect().right, top: Math.min(...parts.map((r) => r.top)) - from.top, bottom: Math.max(...parts.map((r) => r.bottom)) - from.top };
        });
        const heads = [...el.querySelectorAll("[data-section-head], [data-kind]")].map((head) => ({ left: head.getBoundingClientRect().left, right: head.getBoundingClientRect().right, top: head.getBoundingClientRect().top - from.top, bottom: head.getBoundingClientRect().bottom - from.top }));
        const gaps = piles.map((pile) => {
          const above = [...heads, ...piles].filter((other) => other !== pile && other.left < pile.right && pile.left < other.right && other.top < pile.top).map((other) => pile.top - other.bottom);
          return Math.min(...above) / rem;
        });
        return { gaps, sheets: el.querySelectorAll("[data-sheet]").length };
      });
      expect(seen.sheets).toBeGreaterThan(3);
      expect(Math.min(...seen.gaps), `${where} at ${String(width)}: ${seen.gaps.map((g) => g.toFixed(2)).join(", ")}`).toBeGreaterThanOrEqual(0.7);
    }
  }
});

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

test("a_deck_s_side_stands_beside_its_cards_only_with_room_for_both", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "a phone has one column");
  await page.goto("/");
  await expect(top(page).locator("[data-ready-day]")).toBeVisible();
  await top(page).locator("[data-deck]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  const places = () =>
    top(page).evaluate((el) => {
      const box = (within: string) => el.querySelector(within)?.getBoundingClientRect() ?? new DOMRect();
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
      return { beside: box(".side").left >= box("[data-study]").right, studyRem: box("[data-study]").width / rem };
    });
  for (const { width, text, beside } of [
    { width: 1280, text: "16px", beside: true },
    { width: 1010, text: "16px", beside: true },
    { width: 1000, text: "16px", beside: false },
    { width: 800, text: "16px", beside: false },
    { width: 1280, text: "32px", beside: false },
  ]) {
    await page.setViewportSize({ width, height: 860 });
    await setTextSize(page, text);
    await expect.poll(async () => (await places()).beside, `${String(width)} at ${text}`).toBe(beside);
    // Never squeezed to nothing beside it.
    expect((await places()).studyRem, `${String(width)} at ${text}`).toBeGreaterThan(beside ? 21.9 : 18);
  }
});
