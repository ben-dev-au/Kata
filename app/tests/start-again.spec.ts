// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo's Start again: offered on You, and when the demo's library
// won't open (the one way back to the sample decks without clearing the
// browser's data). A start again that fails says so and stays put.
import { expect, test, type Page } from "@playwright/test";

const top = (page: Page) => page.locator("[data-page][data-top]");

async function reloads(page: Page, act: () => Promise<void>): Promise<boolean> {
  await page.evaluate(() => ((window as unknown as { stayed: boolean }).stayed = true));
  await act();
  await page.waitForLoadState("load");
  return page.evaluate(() => !(window as unknown as { stayed?: boolean }).stayed);
}

test("start_again_is_offered_when_the_demo_library_wont_open", async ({ page }) => {
  await page.goto("/?fail=damaged&build=demo");
  const screen = page.locator("[data-open-error=damaged]");
  await expect(screen.locator("[data-start-again]")).toBeVisible();
  await expect(screen).toContainText("Nothing has been changed or deleted.");
  expect(await reloads(page, () => screen.locator("[data-start-again]").click())).toBe(true);
});

test("no_start_again_when_another_tab_has_the_demo_or_outside_it", async ({ page }) => {
  await page.goto("/?fail=locked&build=demo");
  await expect(page.locator("[data-open-error=locked]")).toBeVisible();
  await expect(page.locator("[data-start-again]")).toHaveCount(0);
  await page.goto("/?fail=damaged");
  await expect(page.locator("[data-open-error=damaged]")).toBeVisible();
  await expect(page.locator("[data-start-again]")).toHaveCount(0);
});

test("a_start_again_that_fails_says_so_and_stays", async ({ page }) => {
  await page.goto("/?library=stacks&build=demo");
  await page.locator("[data-place=you]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "you");
  await page.evaluate(() => (window as unknown as { kataFake: { startAgainFails(on: boolean): void } }).kataFake.startAgainFails(true));
  const stayed = !(await reloads(page, async () => {
    await top(page).locator("[data-start-again]").click();
    await expect(top(page).locator("[data-start-again-failed]")).toBeVisible();
  }));
  expect(stayed).toBe(true);
  await expect(top(page).locator("[data-start-again-failed]")).toContainText("Reload the page");
});
