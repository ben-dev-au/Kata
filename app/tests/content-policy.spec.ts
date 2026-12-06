// SPDX-License-Identifier: AGPL-3.0-or-later
// Every screen works under the release app's content policy (the test
// server sends it): nothing it draws is refused.
import { expect, test, type Page } from "@playwright/test";

function top(page: Page) {
  return page.locator("[data-page][data-top]");
}

async function watch(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const seen: string[] = [];
    (window as unknown as { refused: string[] }).refused = seen;
    document.addEventListener("securitypolicyviolation", (e) => seen.push(`${e.effectiveDirective} ${e.blockedURI.slice(0, 40)} ${location.search}`));
  });
}

async function refused(page: Page): Promise<string[]> {
  // A frame for any late report.
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(resolve)));
  return page.evaluate(() => (window as unknown as { refused: string[] }).refused);
}

test("the_test_server_sends_the_apps_policy", async ({ page }) => {
  const response = await page.goto("/");
  expect(response?.headers()["content-security-policy"]).toContain("img-src 'self'");
});

test("no_screen_breaks_the_content_policy", async ({ page }) => {
  await watch(page);
  for (const url of ["/", "/?library=resting", "/?library=empty"]) {
    await page.goto(url);
    await expect(page.locator("[data-date-stamp]")).toBeVisible();
    expect(await refused(page), url).toEqual([]);
  }
  await page.goto("/");
  await page.locator("[data-page=home] [data-deck]").first().click();
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toBeVisible();
  await top(page).locator("[data-card-list] [data-card]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await page.keyboard.press("ControlOrMeta+k");
  await top(page).getByRole("searchbox", { name: "Search cards" }).fill("neuron");
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toBeVisible();
  expect(await refused(page)).toEqual([]);
});
