// SPDX-License-Identifier: AGPL-3.0-or-later
// A card's tags in its editor, and suspending it from its own page.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCards(deck: string, cards: { kind: string; front: string; back: string; extra: string; choices: string[]; tags: string[] }[]): Promise<string[]>;
  cardForEdit(id: string): Promise<{ back: string; tags: string[] } | null>;
  browse(query: { text: string; deck: string | null }, after: null, limit: number): Promise<{ rows: { id: string; front: string }[] }>;
  failWrites(fail: boolean): void;
}

const top = (page: Page): Locator => page.locator("[data-page][data-top]");
const tags = (page: Page): Locator => top(page).locator("[data-tag-field]");
const input = (page: Page): Locator => tags(page).getByRole("textbox", { name: "Tags" });

/** Wait until no page is sliding, so a press lands where it aims. */
async function still(page: Page): Promise<void> {
  await expect
    .poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running" && a.effect instanceof KeyframeEffect && a.effect.target?.matches("[data-page]")).length))
    .toBe(0);
}

/** One deck, a card in it for each list of tags, and its page open; the cards' ids. */
async function library(page: Page, cards: string[][]): Promise<string[]> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  const ids = await page.evaluate(async (cards) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const deck = await fake.createDeck("Capitals", null);
    const made = await fake.addCards(deck, cards.map((tags, i) => ({ kind: "basic", front: `Q${String(i)}`, back: "A", extra: "", choices: [], tags })));
    window.dispatchEvent(new Event("focus"));
    return made;
  }, cards);
  await page.locator("[data-page=home] [data-deck]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await still(page);
  return ids;
}

async function openCard(page: Page, id: string): Promise<void> {
  await top(page).locator(`[data-card="${id}"]`).click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await still(page);
}

async function edit(page: Page, id: string): Promise<void> {
  await openCard(page, id);
  await top(page).locator("[data-edit-card]").click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await still(page);
  await top(page).locator("details.more").evaluate((el) => ((el as HTMLDetailsElement).open = true));
}

const stored = (page: Page, id: string) => page.evaluate(async (id) => (await (window as unknown as { kataFake: Fake }).kataFake.cardForEdit(id))?.tags, id);

test("a_tag_is_typed_offered_and_taken_off", async ({ page }) => {
  const [id = ""] = await library(page, [["europe"], ["exam", "west"]]);
  await edit(page, id);
  await expect(tags(page).locator("[data-tag]")).toHaveText(["europe"]);
  await input(page).click();
  // Those in use, less its own.
  await expect(tags(page).locator("[data-offered-tag]")).toHaveText(["exam", "west"]);
  await input(page).pressSequentially("we");
  await expect(tags(page).locator("[data-offered-tag]")).toHaveText(["west"]);
  await tags(page).locator("[data-offered-tag=west]").click();
  await expect(input(page)).toBeFocused();
  await expect(input(page)).toHaveValue("");
  // A space ends one, and one it has already isn't added twice.
  await input(page).pressSequentially("hard Europe ");
  await expect(tags(page).locator("[data-tag]")).toHaveText(["europe", "west", "hard"]);
  await expect.poll(() => stored(page, id)).toEqual(["europe", "west", "hard"]);
  await tags(page).getByRole("button", { name: "Remove tag west" }).click();
  await expect(input(page)).toBeFocused();
  await page.keyboard.press("Backspace");
  await expect.poll(() => stored(page, id)).toEqual(["europe"]);
});

test("a_tag_still_being_typed_is_kept_on_leaving", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await input(page).click();
  await input(page).pressSequentially("unfinished");
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect.poll(() => stored(page, id)).toEqual(["unfinished"]);
  await expect(top(page).locator("[data-card-tags]")).toHaveText("unfinished");
});

test("a_new_card_takes_its_tags_and_the_next_keeps_them", async ({ page }) => {
  await library(page, [[]]);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await still(page);
  await top(page).locator("[data-field=front] .cm-content").click();
  await page.keyboard.type("Peru");
  await top(page).locator("details.more summary").click();
  await input(page).click();
  // Straight from the field: what is typed goes in with the card.
  await input(page).pressSequentially("south");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  const id = await page.evaluate(async () => (await (window as unknown as { kataFake: Fake }).kataFake.browse({ text: "Peru", deck: null }, null, 1)).rows[0]?.id ?? "");
  expect(await stored(page, id)).toEqual(["south"]);
  await expect(tags(page).locator("[data-tag]")).toHaveText(["south"]);
  await expect(input(page)).toBeVisible();
});

test("a_card_is_suspended_and_brought_back", async ({ page }) => {
  const [id = ""] = await library(page, [["exam"]]);
  await openCard(page, id);
  const button = top(page).locator("[data-suspend-card]");
  const state = top(page).locator("[data-card-state]");
  await expect(state).toHaveText("New");
  await expect(top(page).locator("[data-card-tags]")).toHaveText("exam");
  await button.click();
  await expect(state).toHaveText("Suspended: not asked until you bring it back");
  await expect(button).toHaveText("Bring back");
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page).locator(`[data-card="${id}"]`)).toHaveAttribute("data-suspended", "true");
  await still(page);
  await openCard(page, id);
  await button.click();
  await expect(button).toHaveText("Suspend");
  await expect(state).toHaveText("New");
});

test("a_suspend_that_cannot_be_saved_says_so", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await openCard(page, id);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(true));
  await top(page).locator("[data-suspend-card]").click();
  await expect(top(page).locator("[data-suspend-problem]")).toHaveText("Kata couldn't save that. Try again.");
  await expect(top(page).locator("[data-card-state]")).toHaveText("New");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(false));
  await top(page).locator("[data-suspend-card]").click();
  await expect(top(page).locator("[data-suspend-card]")).toHaveText("Bring back");
  await expect(top(page).locator("[data-suspend-problem]")).toHaveCount(0);
});
