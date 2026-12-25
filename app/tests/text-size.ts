// SPDX-License-Identifier: AGPL-3.0-or-later
import type { Page } from "@playwright/test";

/** Sets the root text size, and waits until the page has laid itself out for it. */
export async function setTextSize(page: Page, size: string): Promise<void> {
  await page.evaluate(async (s) => {
    document.documentElement.style.fontSize = s;
    // The app hears of it from a ResizeObserver, which reports with the next frame.
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  }, size);
}
