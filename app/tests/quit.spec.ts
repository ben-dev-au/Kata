// SPDX-License-Identifier: AGPL-3.0-or-later
// Quitting while answers are still saving (decision 99), over the made-up
// library: the quit is held and a calm dialog says how many, with Try
// again and Quit anyway.
import { expect, test, type Page } from "@playwright/test";

interface Fake {
  browse(query: { text: string; deck: null; state: null }, after: null, limit: number): Promise<{ rows: { id: string }[] }>;
  review(prompt: { card: string; key: string }, grade: string, mode: string, durationMs: number): Promise<unknown>;
  failWrites(fail: boolean): void;
  requestQuit(): Promise<void>;
  readonly gone: boolean;
  readonly kept: unknown[] | null;
}

/** Answer two cards while saving fails, then ask to quit, as closing the window does. */
async function quitWhileSaving(page: Page): Promise<void> {
  await page.goto("/");
  await expect(page.locator("[data-page=home]")).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const { rows } = await fake.browse({ text: "", deck: null, state: null }, null, 2);
    fake.failWrites(true);
    for (const row of rows) {
      await fake.review({ card: row.id, key: "front" }, "good", "flip", 1_000);
    }
    void fake.requestQuit();
  });
}

const fake = (page: Page) => page.evaluate(() => {
  const { gone, kept } = (window as unknown as { kataFake: Fake }).kataFake;
  return { gone, kept: kept?.length ?? null };
});

test("a_held_quit_says_what_is_still_saving_and_try_again_lets_it_go", async ({ page }) => {
  await quitWhileSaving(page);
  const dialog = page.locator("dialog[data-quit]");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("heading")).toHaveText("Still saving 2 answers");
  await expect(dialog.getByRole("button", { name: "Try again" })).toBeFocused();
  // Escape doesn't dismiss it: the app is on its way out.
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  // Still failing: the dialog stays, and says so.
  await dialog.getByRole("button", { name: "Try again" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Not saved yet.");
  expect(await fake(page)).toEqual({ gone: false, kept: null });
  await page.evaluate(() => {
    (window as unknown as { kataFake: Fake }).kataFake.failWrites(false);
  });
  await dialog.getByRole("button", { name: "Try again" }).click();
  await expect(dialog).toHaveCount(0);
  expect(await fake(page)).toEqual({ gone: true, kept: null });
});

test("quit_anyway_keeps_what_is_left_and_goes", async ({ page }) => {
  await quitWhileSaving(page);
  const dialog = page.locator("dialog[data-quit]");
  await dialog.getByRole("button", { name: "Quit anyway" }).click();
  await expect(dialog).toHaveCount(0);
  expect(await fake(page)).toEqual({ gone: true, kept: 2 });
});
