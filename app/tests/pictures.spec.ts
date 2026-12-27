// SPDX-License-Identifier: AGPL-3.0-or-later
// Picture cards on the real page: where the boxes land, what a hand does to
// the picture, and that none of it is refused by the content policy.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { near, pinch, serveCell, still, within } from "./picture-media";

const NAME = `${"0123456789abcdef".repeat(4)}.svg`;

const box = (n: string, at: string, name: string, form = "rect") => `{{c${n}::image-occlusion:${form}:${at}:name=${name}:oi=1}}`;
const PARTS = [
  box("1", "left=.042:top=.27:width=.126:height=.056", "Nucleus"),
  box("2", "left=.04:top=.504:width=.122:height=.096", "Mitochondrion"),
  box("3", "left=.826:top=.482:width=.108:height=.058:angle=2500", "Vacuole"),
  box("2", "left=.826:top=.728:rx=.078:ry=.029", "Mitochondrion", "ellipse"),
];
const FRONT = `What is this part?\n\n![A plant cell](media/${NAME})\n\n${PARTS.join("\n")}`;

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}
const card = (page: Page) => page.locator("[data-review-card]");
const sheet = (page: Page) => card(page).locator("[data-picture-sheet]");

async function withCard(page: Page, front = FRONT): Promise<void> {
  await page.addInitScript(() => {
    const seen: string[] = [];
    Object.assign(window, { refusedByPolicy: seen });
    document.addEventListener("securitypolicyviolation", (e) => seen.push(`${e.violatedDirective} ${e.blockedURI}`));
  });
  await serveCell(page);
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async (front) => {
    const made = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    made.addCard(await made.createDeck("Plant cells", null), "picture", front, "");
    window.dispatchEvent(new Event("focus"));
  }, front);
  await page.locator("[data-page=home] [data-deck]", { hasText: "Plant cells" }).click();
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toBeVisible();
}

async function review(page: Page, front = FRONT): Promise<void> {
  await withCard(page, front);
  await top(page).locator("[data-mode=review]").click();
  await expect.poll(() => sheet(page).locator("img").evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(900);
  await still(page);
}

const scale = (page: Page) => sheet(page).evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a);

test("boxes_land_on_the_parts_they_cover", async ({ page }) => {
  await review(page);
  const image = sheet(page).locator("img");
  near(await within(sheet(page).locator("[data-look=asked]"), image), [4.2, 27, 12.6, 5.6]);
  const covered = sheet(page).locator("[data-look=covered]");
  await expect(covered).toHaveCount(3);
  near(await within(covered.nth(0), image), [4, 50.4, 12.2, 9.6]);
  near(await within(covered.nth(2), image), [82.6, 72.8, 15.6, 5.8]);
  // Turned a quarter about its top left corner, in the picture's own shape (3 by 2): it hangs to the left, tall.
  near(await within(covered.nth(1), image), [82.6 - (5.8 * 2) / 3, 48.2, (5.8 * 2) / 3, (10.8 * 3) / 2]);
  expect(await page.evaluate(() => (window as unknown as { refusedByPolicy: string[] }).refusedByPolicy)).toEqual([]);
});

test("the_whole_picture_and_its_answer_fit_without_scrolling", async ({ page }) => {
  await review(page);
  await page.keyboard.press("Space");
  await expect(card(page).locator("[data-asked-names]")).toHaveText("Nucleus");
  await still(page);
  expect(await card(page).evaluate((el) => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(1);
});

test("two_fingers_zoom_and_never_grade", async ({ page }) => {
  await review(page);
  await page.keyboard.press("Space");
  await still(page);
  const asked = await card(page).getAttribute("data-prompt");
  await pinch(card(page).locator("[data-picture]"), 80, 240, 150);
  await expect.poll(() => scale(page)).toBeCloseTo(3, 1);
  await still(page);
  expect(await card(page).getAttribute("data-prompt")).toBe(asked);
  await expect(card(page)).not.toHaveClass(/lifted/);
  await pinch(card(page).locator("[data-picture]"), 240, 40);
  await expect.poll(() => scale(page)).toBe(1);
});

test("a_zoomed_picture_is_moved_and_the_card_is_not", async ({ page }) => {
  await review(page);
  await page.getByRole("button", { name: "Zoom in" }).click();
  await page.keyboard.press("Space");
  await still(page);
  expect(await scale(page)).toBe(2);
  const asked = await card(page).getAttribute("data-prompt");
  const at = await card(page).locator("[data-picture]").boundingBox();
  const before = await sheet(page).boundingBox();
  const home = await card(page).boundingBox();
  if (!at || !before) throw new Error("no picture");
  await page.mouse.move(at.x + at.width * 0.8, at.y + at.height * 0.6);
  await page.mouse.down();
  await page.mouse.move(at.x + at.width * 0.4, at.y + at.height * 0.6, { steps: 5 });
  expect((await card(page).boundingBox())?.x).toBeCloseTo(home?.x ?? 0, 0);
  await page.mouse.up();
  const after = await sheet(page).boundingBox();
  expect(before.x - (after?.x ?? 0)).toBeGreaterThan(at.width * 0.35);
  expect(await card(page).getAttribute("data-prompt")).toBe(asked);
});

test("a_picture_not_zoomed_drags_to_grade_as_any_card", async ({ page }) => {
  await review(page);
  await page.keyboard.press("Space");
  await still(page);
  const asked = (await card(page).getAttribute("data-prompt")) ?? "";
  const at = await card(page).locator("[data-picture]").boundingBox();
  if (!at) throw new Error("no picture");
  await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
  await page.mouse.down();
  await page.mouse.move(at.x + at.width / 2 + 120, at.y + at.height / 2, { steps: 6 });
  await page.mouse.up();
  await expect(card(page)).not.toHaveAttribute("data-prompt", asked);
});

test("a_new_card_starts_whole_again", async ({ page }) => {
  await review(page);
  await page.getByRole("button", { name: "Zoom in" }).click();
  await page.keyboard.press("Space");
  await page.keyboard.press("2");
  await expect(card(page)).toHaveAttribute("data-prompt", /c2$/);
  await still(page);
  expect(await scale(page)).toBe(1);
  await expect(sheet(page).locator("[data-look=asked]")).toHaveCount(2);
});

test("a_box_that_cannot_be_read_is_said_on_the_cards_page", async ({ page }) => {
  await withCard(page, `${FRONT}\n{{c7::image-occlusion:star:left=.1}}`);
  await top(page).locator("[data-card-list] [data-card]").first().click();
  await expect(top(page).locator("[data-broken-boxes]")).toContainText("A box can't be read, so it asks nothing.");
  await expect(top(page).locator("[data-broken-boxes]")).toContainText("image-occlusion:star");
});

test("a_list_names_the_card_by_its_question", async ({ page }) => {
  await withCard(page);
  await expect(top(page).locator("[data-card] [data-front]")).toHaveText("What is this part?");
  await expect(top(page).locator("[data-card-list]")).not.toContainText("Nucleus");
  await top(page).locator("[data-card]").click();
  await expect(top(page).locator("[data-picture-names] li")).toHaveText([/1\s*Nucleus/, /2\s*Mitochondrion/, /3\s*Vacuole/]);
});
