// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo's Start again: offered on You, and when the demo's library
// won't open (the one way back to the sample decks without clearing the
// browser's data). A start again that fails says so and stays put.
import { expect, test, type Page } from "@playwright/test";

const top = (page: Page) => page.locator("[data-page][data-top]");

/** Acts, and waits for the page to load again. */
async function reloads(page: Page, act: () => Promise<void>): Promise<void> {
  await Promise.all([page.waitForEvent("load"), act()]);
}

/** Acts, and says whether the page is still the same one once the failure
 *  note shows (a failed start again shows it in place of reloading). */
async function stays(page: Page, act: () => Promise<void>): Promise<boolean> {
  await page.evaluate(() => ((window as unknown as { stayed: boolean }).stayed = true));
  await act();
  await expect(page.locator("[data-start-again-failed]")).toBeVisible();
  return page.evaluate(() => (window as unknown as { stayed?: boolean }).stayed === true);
}

test("start_again_is_offered_when_the_demo_library_wont_open", async ({ page }) => {
  await page.goto("/?fail=damaged&build=demo");
  const screen = page.locator("[data-open-error=damaged]");
  await expect(screen.locator("[data-start-again]")).toBeVisible();
  await expect(screen).toContainText("Nothing has been changed or deleted.");
  await reloads(page, () => screen.locator("[data-start-again]").click());
});

test("a_failed_start_again_on_the_error_screen_no_longer_says_nothing_changed", async ({ page }) => {
  await page.goto("/?fail=damaged&build=demo");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(() => (window as unknown as { kataFake: { startAgainFails(on: boolean): void } }).kataFake.startAgainFails(true));
  const screen = page.locator("[data-open-error=damaged]");
  expect(await stays(page, () => screen.locator("[data-start-again]").click())).toBe(true);
  await expect(screen.locator("[data-start-again-failed]")).toBeVisible();
  await expect(screen).not.toContainText("Nothing has been changed or deleted.");
});

test("no_start_again_when_another_tab_or_a_newer_page_has_the_demo_or_outside_it", async ({ page }) => {
  for (const reason of ["locked", "newer"]) {
    await page.goto(`/?fail=${reason}&build=demo`);
    await expect(page.locator(`[data-open-error=${reason}]`)).toBeVisible();
    await expect(page.locator("[data-start-again]")).toHaveCount(0);
  }
  await page.goto("/?fail=damaged");
  await expect(page.locator("[data-open-error=damaged]")).toBeVisible();
  await expect(page.locator("[data-start-again]")).toHaveCount(0);
});

test("a_start_again_that_fails_says_so_and_stays", async ({ page }) => {
  await page.goto("/?library=stacks&build=demo");
  await page.locator("[data-place=you]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "you");
  await page.evaluate(() => (window as unknown as { kataFake: { startAgainFails(on: boolean): void } }).kataFake.startAgainFails(true));
  expect(await stays(page, () => top(page).locator("[data-start-again]").click())).toBe(true);
  await expect(top(page).locator("[data-start-again-failed]")).toContainText("Reload the page");
});
