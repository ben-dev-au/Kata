// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, type Locator, type Page } from "@playwright/test";
import type { SettingsPageName } from "../src/nav/settings-pages";

/** One of Settings' pages, opened from its list; the page itself, without the list a Mac keeps beside it. */
export async function openTopic(page: Page, topic: SettingsPageName): Promise<Locator> {
  await page.locator("[data-place=settings]").first().click();
  const top = page.locator("[data-page][data-top]");
  await top.locator(`[data-page-link=${topic}]`).click();
  // On a Mac the first topic is open already, on Settings' own page.
  const shown = top.locator(`[data-shown-page=${topic}]`);
  await expect(shown).toBeVisible();
  return shown;
}
