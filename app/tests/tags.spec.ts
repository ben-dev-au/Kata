// SPDX-License-Identifier: AGPL-3.0-or-later
// A card's tags in its editor, and suspending it from its own page.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  addCards(deck: string, cards: { kind: string; front: string; back: string; extra: string; choices: string[]; tags: string[] }[]): Promise<string[]>;
  cardForEdit(id: string): Promise<{ back: string; tags: string[] } | null>;
  browse(query: { text: string; deck: string | null }, after: null, limit: number): Promise<{ rows: { id: string; front: string }[] }>;
  failWrites(fail: boolean): void;
  slowWrites(ms: number): void;
  deleteCard(id: string): Promise<void>;
}

const top = (page: Page): Locator => page.locator("[data-page][data-top]");
const tags = (page: Page): Locator => top(page).locator("[data-tag-field]");
const input = (page: Page): Locator => tags(page).getByRole("textbox", { name: "Tags" });

/** A new card's page, its Front written and its tags open. */
async function writeNew(page: Page, front: string): Promise<void> {
  await library(page, [[]]);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await still(page);
  await top(page).locator("[data-field=front] .cm-content").click();
  await page.keyboard.type(front);
  await top(page).locator("details.more summary").click();
  await input(page).click();
}

/** The tags of the card `text` finds. */
const tagsOf = (page: Page, text: string) =>
  page.evaluate(async (text) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const id = (await fake.browse({ text, deck: null }, null, 1)).rows[0]?.id ?? "";
    return (await fake.cardForEdit(id))?.tags;
  }, text);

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

test("a_tag_being_typed_is_saved_as_any_other_text_is", async ({ page }) => {
  const [id = ""] = await library(page, [["exam"]]);
  await edit(page, id);
  await input(page).click();
  await input(page).pressSequentially("unfin");
  // Nothing ends it, and the cursor stays: a window closed now has it all the same.
  await expect.poll(() => stored(page, id)).toEqual(["exam", "unfin"]);
  await input(page).pressSequentially("ished");
  await expect.poll(() => stored(page, id)).toEqual(["exam", "unfinished"]);
  await expect(tags(page).locator("[data-tag]")).toHaveText(["exam"]);
  await input(page).fill("");
  await expect.poll(() => stored(page, id)).toEqual(["exam"]);
});

test("a_shortcut_on_the_text_leaves_it_to_be_typed", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await input(page).click();
  await input(page).pressSequentially("chaptr");
  await page.keyboard.press("ControlOrMeta+a");
  await expect(input(page)).toHaveValue("chaptr");
  await page.keyboard.type("chapter ");
  await expect(tags(page).locator("[data-tag]")).toHaveText(["chapter"]);
});

test("a_tag_too_long_stays_to_be_shortened", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await input(page).fill("x".repeat(121));
  await page.keyboard.press("Enter");
  await expect(tags(page)).toContainText("A tag is at most 120 characters.");
  await expect(input(page)).toHaveValue("x".repeat(121));
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Enter");
  await expect(tags(page).locator("[data-tag]")).toHaveText(["x".repeat(120)]);
});

test("a_card_with_a_two_word_tag_is_added_again_after_it_is_deleted_elsewhere", async ({ page }) => {
  const [id = ""] = await library(page, [["west europe"]]);
  await edit(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.deleteCard(id), id);
  await top(page).locator("[data-field=front] .cm-content").click();
  await page.keyboard.press("End");
  await page.keyboard.type(" mine");
  await top(page).locator("[data-card-gone]").getByRole("button", { name: "Add it as a new card" }).click();
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  const again = await page.evaluate(async () => (await (window as unknown as { kataFake: Fake }).kataFake.browse({ text: "mine", deck: null }, null, 1)).rows[0]?.id ?? "");
  expect(await stored(page, again)).toEqual(["west europe"]);
});

test("a_tag_typed_as_a_card_is_added_starts_the_next", async ({ page }) => {
  await library(page, [[]]);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await still(page);
  await top(page).locator("[data-field=front] .cm-content").click();
  await page.keyboard.type("Peru");
  await top(page).locator("details.more summary").click();
  await input(page).click();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(700));
  await page.keyboard.press("ControlOrMeta+Enter");
  await page.keyboard.type("nex");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await expect(input(page)).toHaveValue("nex");
  await expect(input(page)).toBeFocused();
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

test("a_comma_then_a_space_ends_one_tag", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await input(page).click();
  await input(page).pressSequentially(" exam, hard,  west ");
  await expect(tags(page).locator("[data-tag]")).toHaveText(["exam", "hard", "west"]);
  await expect(input(page)).toHaveValue("");
});

test("adding_a_card_puts_the_cursor_in_its_front_whatever_is_left_in_tags", async ({ page }) => {
  await writeNew(page, "Peru");
  await input(page).fill("x".repeat(121));
  await top(page).locator("[data-field=front] .cm-content").click();
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await expect(top(page).locator("[data-field=front] .cm-content")).toBeFocused();
});

test("add_takes_a_tag_still_being_typed_where_a_tap_leaves_the_cursor", async ({ page }) => {
  await writeNew(page, "Peru");
  await input(page).pressSequentially("south");
  // As on an iPhone: a button tapped doesn't take the cursor out of the field.
  await top(page).getByRole("button", { name: /^Add card/ }).evaluate((button) => (button as HTMLButtonElement).click());
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  expect(await tagsOf(page, "Peru")).toEqual(["south"]);
  await expect(tags(page).locator("[data-tag]")).toHaveText(["south"]);
  await expect(input(page)).toHaveValue("");
});

test("the_note_on_a_long_tag_goes_by_what_is_in_the_field", async ({ page }) => {
  await writeNew(page, "Peru");
  const note = tags(page).getByText("A tag is at most 120 characters.");
  await input(page).fill("x".repeat(121));
  // Added with the cursor still in Tags: the note says why the tag stayed behind.
  await top(page).getByRole("button", { name: /^Add card/ }).evaluate((button) => (button as HTMLButtonElement).click());
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Added to Capitals.");
  await expect(note).toBeVisible();
  await input(page).press("Backspace");
  await expect(note).toHaveCount(0);
});

test("a_tag_too_long_holds_leaving_an_open_card", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await top(page).locator("[data-field=back] .cm-content").click();
  await page.keyboard.type("Lima ");
  await input(page).fill("x".repeat(121));
  const back = top(page).getByRole("button", { name: /^Back to / });
  await back.click();
  const held = top(page).locator("[data-leave-held]");
  await expect(held).toContainText("A tag isn't saved: it's too long.");
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  // Shortened, it is saved, and nothing holds the page.
  await input(page).focus();
  await page.keyboard.press("Backspace");
  await expect(held).toHaveCount(0);
  await input(page).fill("y".repeat(121));
  await back.click();
  await held.getByRole("button", { name: "Leave without that tag" }).click();
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  // Only the tag that can't be one goes: the rest is saved.
  const saved = () => page.evaluate(async (id) => (window as unknown as { kataFake: Fake }).kataFake.cardForEdit(id), id);
  await expect.poll(async () => (await saved())?.back).toContain("Lima");
  expect((await saved())?.tags).toEqual([]);
});

test("a_tag_too_long_holds_adding_a_deleted_card_again", async ({ page }) => {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.deleteCard(id), id);
  await top(page).locator("[data-field=back] .cm-content").click();
  await page.keyboard.type("Lima ");
  await input(page).fill("x".repeat(121));
  const again = top(page).getByRole("button", { name: "Add it as a new card" });
  await again.click();
  await expect(top(page).locator("[data-editor-note]")).toContainText("A tag isn't saved: it's too long.");
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  await input(page).focus();
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Enter");
  await again.click();
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  expect(await tagsOf(page, "Q0")).toEqual(["x".repeat(120)]);
});

/** Paste an image into `field`, one Kata keeps or, as `bytes`, one it refuses. */
async function pasteImage(field: Locator, bytes = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]): Promise<void> {
  await field.evaluate((content, bytes) => {
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [new File([new Uint8Array(bytes)], "chart.png", { type: "image/png" })], types: ["Files"], getData: () => "" } });
    content.dispatchEvent(event);
  }, bytes);
}

/** An open card deleted elsewhere, "Lima" typed in its back, and the library slow to write: its back, and the button that adds it again. */
async function deletedWhileOpen(page: Page): Promise<{ back: Locator; again: Locator }> {
  const [id = ""] = await library(page, [[]]);
  await edit(page, id);
  await page.evaluate((id) => (window as unknown as { kataFake: Fake }).kataFake.deleteCard(id), id);
  const back = top(page).locator("[data-field=back] .cm-content");
  await back.click();
  await page.keyboard.type("Lima ");
  const again = top(page).getByRole("button", { name: "Add it as a new card" });
  await expect(again).toBeVisible();
  return { back, again };
}

const slow = (page: Page, ms: number) => page.evaluate((ms) => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(ms), ms);
const total = (page: Page) => page.evaluate(async () => (await (window as unknown as { kataFake: Fake }).kataFake.browse({ text: "", deck: null }, null, 5)).rows.length);

test("an_image_on_its_way_goes_in_a_deleted_card_added_again", async ({ page }) => {
  const { back, again } = await deletedWhileOpen(page);
  await slow(page, 300);
  await pasteImage(back);
  // Pressed before the image is kept.
  await again.click();
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  const added = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.cardForEdit((await fake.browse({ text: "Q0", deck: null }, null, 1)).rows[0]?.id ?? ""))?.back;
  });
  expect(added).toMatch(/!\[\]\(media\/[0-9a-f]{64}\.png\)/);
});

test("leaving_while_a_deleted_card_waits_to_be_added_again_adds_nothing", async ({ page }) => {
  const { back, again } = await deletedWhileOpen(page);
  await top(page).getByRole("button", { name: /^Back to / }).click();
  const leave = top(page).locator("[data-leave-held]").getByRole("button", { name: "Leave without saving" });
  await expect(leave).toBeVisible();
  await slow(page, 1_000);
  await pasteImage(back);
  await again.click();
  await leave.click();
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  const at = await top(page).getAttribute("data-page");
  // Long past the image and the add that would have followed it: one page left, and no card.
  await page.waitForTimeout(2_500);
  expect(await total(page)).toBe(0);
  await expect(top(page)).toHaveAttribute("data-page", at ?? "");
});

test("an_image_refused_is_said_before_a_deleted_card_is_added_again", async ({ page }) => {
  const { back, again } = await deletedWhileOpen(page);
  await slow(page, 300);
  await pasteImage(back, [1, 2, 3]);
  await again.click();
  await expect(top(page).locator("[data-editor-note]")).toHaveText("Only PNG, JPEG, GIF, WebP and SVG images can go in cards.");
  await page.waitForTimeout(700);
  await expect(top(page)).toHaveAttribute("data-page", "editor");
  // Known now, it is added without it.
  await again.click();
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  expect(await total(page)).toBe(1);
});

test("a_tag_filtered_by_is_unticked_from_the_keyboard_however_the_cards_now_write_it", async ({ page }) => {
  const [first = ""] = await library(page, [["Cells"], ["cells"], []]);
  const rows = top(page).locator("[data-card]");
  await expect(rows).toHaveCount(3);
  await top(page).locator("[data-popover=filter]").click();
  const menu = top(page).locator("[data-popover-panel=filter]");
  await menu.getByRole("button", { name: "Tags" }).click();
  await menu.getByRole("checkbox", { name: "Cells", exact: true }).check();
  await expect(rows).toHaveCount(2);
  await expect(top(page).locator("[data-filtered]")).toContainText("Cells");
  // Only the card that writes it small is left.
  await page.evaluate(async (id) => {
    await (window as unknown as { kataFake: Fake }).kataFake.deleteCard(id);
    window.dispatchEvent(new Event("focus"));
  }, first);
  const box = menu.getByRole("checkbox", { name: "cells", exact: true });
  await expect(box).toBeChecked();
  await expect(menu.getByRole("checkbox")).toHaveCount(1);
  await box.focus();
  await page.keyboard.press("Space");
  await expect(box).not.toBeChecked();
  await expect(box).toBeFocused();
  await expect(rows).toHaveCount(2);
  await page.keyboard.press("Space");
  await expect(rows).toHaveCount(1);
});

test("an_image_refused_is_said_before_a_new_card_is_added_without_it", async ({ page }) => {
  await writeNew(page, "Peru");
  await slow(page, 300);
  await pasteImage(top(page).locator("[data-field=front] .cm-content"), [1, 2, 3]);
  const add = top(page).locator(".add");
  await add.click();
  const note = top(page).locator("[data-editor-note]");
  await expect(note).toHaveText("Only PNG, JPEG, GIF, WebP and SVG images can go in cards.");
  await page.waitForTimeout(700);
  expect(await total(page)).toBe(1);
  await add.click();
  await expect(note).toHaveText("Added to Capitals.");
  expect(await total(page)).toBe(2);
});

test("nothing_is_typed_in_a_deleted_card_while_it_is_added_again", async ({ page }) => {
  const { back, again } = await deletedWhileOpen(page);
  await slow(page, 1_000);
  await again.click();
  // What is typed now would be in no card.
  await back.evaluate((content) => (content as HTMLElement).focus());
  await page.keyboard.type("more");
  await expect(back).toBeVisible();
  await expect(back).not.toContainText("more");
  await expect(top(page)).not.toHaveAttribute("data-page", "editor");
  expect(await total(page)).toBe(1);
});
