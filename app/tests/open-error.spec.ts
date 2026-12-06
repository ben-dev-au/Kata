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

test("the error screen keeps the pages' margins", async ({ page }) => {
  await page.goto("/?fail=locked");
  const width = page.viewportSize()?.width ?? 0;
  // The shell's page padding: 1.125rem on the phone, 2.75rem on the desktop.
  const margin = width >= 760 ? 44 : 18;
  for (const part of ["h1", "[data-cause]", "[data-folder]"]) {
    const box = await page.locator(`[data-open-error] ${part}`).boundingBox();
    expect(box?.x ?? 0, part).toBeGreaterThanOrEqual(margin);
    expect((box?.x ?? 0) + (box?.width ?? 0), part).toBeLessThanOrEqual(width - margin);
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});
