// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "@playwright/test";

const ground = (page: import("@playwright/test").Page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);

test("scheme_setting_overrides_the_system", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto("/");
  await expect(page.locator("[data-shell]")).toBeAttached();
  expect(await ground(page)).toBe("rgb(20, 22, 25)");
  await page.evaluate(() => (document.documentElement.dataset["scheme"] = "light"));
  expect(await ground(page)).toBe("rgb(226, 227, 225)");
  await page.emulateMedia({ colorScheme: "light" });
  await page.evaluate(() => (document.documentElement.dataset["scheme"] = "dark"));
  expect(await ground(page)).toBe("rgb(20, 22, 25)");
});

test("the fonts are bundled and load", async ({ page }) => {
  const fetched: string[] = [];
  page.on("request", (r) => fetched.push(r.url()));
  await page.goto("/");
  await page.evaluate(async () => {
    await document.fonts.load('400 15px "IBM Plex Sans"');
    await document.fonts.load('400 15px "IBM Plex Mono"');
  });
  expect(await page.evaluate(() => document.fonts.check('400 15px "IBM Plex Sans"'))).toBe(true);
  expect(fetched.every((url) => url.startsWith("http://localhost:4173/"))).toBe(true);
  expect(fetched.some((url) => url.endsWith("IBMPlexSans-Regular-Latin1.woff2"))).toBe(true);
});
