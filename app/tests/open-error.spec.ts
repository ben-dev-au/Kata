// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "@playwright/test";

test("open_error_names_the_cause", async ({ page }) => {
  await page.goto("/?fail=newer");
  await expect(page.locator("[data-open-error=newer]")).toBeVisible();
  await expect(page.locator("[data-cause]")).toContainText("newer version of Kata");
  await expect(page.locator("[data-folder]")).toContainText("au.ben-dev.kata");
  await expect(page.locator("[data-shell]")).toHaveCount(0);
});

test("an open library shows the shell", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-shell]")).toBeAttached();
  await expect(page.locator("[data-open-error]")).toHaveCount(0);
});
