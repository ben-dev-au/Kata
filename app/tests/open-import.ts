// SPDX-License-Identifier: AGPL-3.0-or-later
// Opening the import page and choosing a made-up file.
import { expect, type Locator, type Page } from "@playwright/test";

export function top(page: Page): Locator {
  return page.locator("[data-page]").last();
}

export async function openImport(page: Page): Promise<void> {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.locator("[data-page=home]").getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "Import…" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "import");
}

export async function choose(page: Page, name: string, text = "made-up bytes"): Promise<void> {
  await top(page).locator("[data-choose-file]").setInputFiles({ name, mimeType: "application/octet-stream", buffer: Buffer.from(text) });
}

/** A deck's row in the import's table; "" is the row for everything. */
export function row(page: Page, path: string): Locator {
  return top(page).locator(`[data-import-table] [data-row="${path}"]`);
}

/** Opens a row's menu for `column` and picks a line of it. */
export async function setBy(page: Page, at: Locator, column: string, option: string): Promise<void> {
  await at.locator(`[data-cell=${column}]`).click();
  await page.locator(`[data-row-menu=${column}] [data-option="${option}"]`).click();
  await expect(page.locator("[data-row-menu]")).toHaveCount(0);
}
