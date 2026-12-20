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
    await expect(page.locator("[data-page=home] [data-ready]")).toBeVisible();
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

/** The smallest valid PNG: a 1 by 1 transparent pixel. */
const PNG = Buffer.from("89504e470d0a1a0a0000000d4948445200000001000000010806000000" + "1f15c4890000000d49444154789c6300010000050001" + "0d0a2db40000000049454e44ae426082", "hex");
const NAME = `${"0123456789abcdef".repeat(4)}.png`;

test("a_card_image_shows_under_the_policy", async ({ page }) => {
  await watch(page);
  // The `kata-media` scheme, at the address systems without custom schemes use.
  const asked: string[] = [];
  await page.route("http://kata-media.localhost/**", async (route) => {
    asked.push(route.request().url());
    await route.fulfill({ status: 200, contentType: "image/png", headers: { "X-Content-Type-Options": "nosniff" }, body: PNG });
  });
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async (name) => {
    const made = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const deck = await made.createDeck("Pictures", null);
    made.addCard(deck, "basic", `Which cell?\n\n![a neuron](media/${name})`, "A neuron");
    window.dispatchEvent(new Event("focus"));
  }, NAME);
  await page.locator("[data-page=home] [data-deck]", { hasText: "Pictures" }).click();
  await top(page).locator("[data-card-list] [data-card]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  const image = top(page).locator(`img[alt="a neuron"]`);
  await expect(image).toHaveAttribute("src", `http://kata-media.localhost/${NAME}`);
  await expect.poll(() => image.evaluate((img: HTMLImageElement) => img.complete && img.naturalWidth)).toBe(1);
  expect(asked).toEqual([`http://kata-media.localhost/${NAME}`]);
  expect(await refused(page)).toEqual([]);
});

test("the_policy_lets_the_app_fetch_one_file_from_the_download_host", async ({ page }) => {
  const wanted = "https://cdn.jsdelivr.net/npm/@wasm-fmt/clang-format@23.1.6/clang-format.wasm";
  // Nothing goes out: the one file is answered here, and anything else on the host stops here.
  await page.route("https://cdn.jsdelivr.net/**", (route) => (route.request().url() === wanted ? route.fulfill({ status: 200, body: "ok" }) : route.abort()));
  await watch(page);
  await page.goto("/");
  const fetched = await page.evaluate(async (wanted) => {
    const reach = (url: string) => fetch(url).then((r) => `got ${String(r.status)}`, () => "failed");
    return [await reach(wanted), await reach("https://cdn.jsdelivr.net/npm/some-other-package/index.js")];
  }, wanted);
  expect(fetched).toEqual(["got 200", "failed"]);
  expect((await refused(page)).filter((r) => r.startsWith("connect-src"))).toHaveLength(1);
});
