// SPDX-License-Identifier: AGPL-3.0-or-later
// Motion: pages slide from the right on the phone (and rise on the
// desktop), review grows out of its button and back, reduce motion means
// none, settings changed mid-slide leave nothing half-way, and nothing
// runs longer than 240 ms.
import { expect, test, type Locator, type Page } from "@playwright/test";

const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= 760;

/** Record every Web Animation made: its length and whether it moves things. */
async function recordAnimations(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const seen: { length: number; moves: boolean; target: string }[] = [];
    Object.assign(window, { __animations: seen });
    const original = Element.prototype.animate;
    Element.prototype.animate = function (this: Element, keyframes, options) {
      const animation = original.call(this, keyframes, options);
      const timing = animation.effect?.getTiming();
      const length = Number(timing?.duration ?? 0) + Number(timing?.delay ?? 0) + Number(timing?.endDelay ?? 0);
      const text = JSON.stringify(keyframes ?? "");
      const moves = /transform|translate|scale/.test(text) && !/^\[?\{?"?transform"?:?"?none"?\}?\]?$/.test(text);
      seen.push({ length, moves, target: (this as HTMLElement).dataset["page"] ?? (this as HTMLElement).dataset["review"] ?? this.localName });
      return animation;
    };
  });
}

const recorded = (page: Page) => page.evaluate(() => (window as unknown as { __animations: { length: number; moves: boolean; target: string }[] }).__animations);

/** Pause every running animation at `ms`, run `look`, then let them finish. */
async function at<T>(page: Page, ms: number, look: () => Promise<T>): Promise<T> {
  await page.evaluate((t) => {
    for (const a of document.getAnimations()) {
      a.pause();
      a.currentTime = t;
    }
  }, ms);
  return look();
}

async function settle(page: Page): Promise<void> {
  await page.evaluate(() => {
    for (const a of document.getAnimations()) a.finish();
  });
}

/** Pause every animation as it is made, so each moment can be read however busy the machine is. */
async function freezeAnimations(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const original = Element.prototype.animate;
    Element.prototype.animate = function (this: Element, keyframes, options) {
      const animation = original.call(this, keyframes, options);
      if ((window as unknown as { __freeze?: boolean }).__freeze) animation.pause();
      return animation;
    };
  });
}

const freeze = (page: Page, on: boolean) => page.evaluate((v) => Object.assign(window, { __freeze: v }), on);

const left = (l: Locator) => l.evaluate((el) => el.getBoundingClientRect().left);
const opacity = (l: Locator) => l.evaluate((el) => Number(getComputedStyle(el).opacity));

test("pages_slide_from_the_right", async ({ page }) => {
  await freezeAnimations(page);
  await page.goto("/");
  const deck = page.locator("[data-deck]").first();
  await expect(deck).toBeVisible();
  const home = page.locator("[data-page=home]");
  const homeLeft = await left(home);
  await freeze(page, true);
  await deck.click();
  const opened = page.locator("[data-page=deck]");
  await expect(opened).toBeAttached();
  if (wide(page)) {
    expect(await at(page, 0, () => opacity(opened))).toBeLessThan(0.1);
  } else {
    const width = await page.evaluate(() => window.innerWidth);
    expect(await at(page, 0, () => left(opened))).toBeGreaterThan(width * 0.9);
    const midway = await at(page, 100, () => left(opened));
    expect(midway).toBeGreaterThan(0);
    expect(midway).toBeLessThan(width * 0.9);
    // The page beneath moves a little left and stays in sight while it does.
    expect(await at(page, 100, () => left(home))).toBeLessThan(homeLeft);
    await expect(home).toHaveCSS("visibility", "visible");
  }
  await settle(page);
  expect(await left(opened)).toBeCloseTo(homeLeft, 0);
  expect(await opacity(opened)).toBe(1);
  await expect(home).toHaveCSS("visibility", "hidden");

  // Back: it leaves the same way.
  await opened.getByRole("button", { name: "Back", exact: true }).click();
  if (!wide(page)) {
    const width = await page.evaluate(() => window.innerWidth);
    await at(page, 120, async () => {
      await expect(opened).toHaveCSS("visibility", "visible");
      await expect(home).toHaveCSS("visibility", "visible");
    });
    expect(await at(page, 239, () => left(opened))).toBeGreaterThan(width * 0.8);
  }
  await settle(page);
  await freeze(page, false);
  await expect(opened).toHaveCount(0);
  expect(await left(home)).toBeCloseTo(homeLeft, 0);
  expect(await opacity(home)).toBe(1);
});

test("review_grows_from_its_button_and_back", async ({ page }) => {
  await freezeAnimations(page);
  await page.goto("/");
  const button = page.locator("[data-review-open]");
  await expect(button).toBeVisible();
  const from = await button.boundingBox();
  await freeze(page, true);
  await button.click();
  const layer = page.locator("[data-review]");
  await expect(layer).toBeAttached();
  const start = await at(page, 0, () => layer.boundingBox());
  expect(start && from && Math.abs(start.x - from.x) < 4 && Math.abs(start.width - from.width) < 4).toBe(true);
  await settle(page);
  const full = await page.evaluate(() => [window.innerWidth, window.innerHeight]);
  const open = await layer.boundingBox();
  expect([Math.round(open?.width ?? 0), Math.round(open?.height ?? 0)]).toEqual(full);
  // Focus waits on what comes next: the first card's "Show answer".
  await expect(page.locator("[data-review] [data-show]")).toBeFocused();

  await page.locator("[data-review-close]").click();
  const end = await at(page, 239, () => layer.boundingBox());
  expect(end && from && Math.abs(end.width - from.width) < from.width).toBe(true);
  await settle(page);
  await freeze(page, false);
  await expect(layer).toHaveCount(0);
  await expect(button).toBeFocused();
});

test("escape closes review, and the place keys wait until it has", async ({ page }) => {
  await page.goto("/");
  await page.locator("[data-review-open]").click();
  await settle(page);
  await page.keyboard.press("ControlOrMeta+2");
  await expect(page.locator("[data-page][data-top]")).toHaveAttribute("data-page", "home");
  await page.keyboard.press("Escape");
  await settle(page);
  await expect(page.locator("[data-review]")).toHaveCount(0);
  await expect(page.locator("[data-page][data-top]")).toHaveAttribute("data-page", "home");
});

async function moveAround(page: Page): Promise<void> {
  await page.locator("[data-deck]").first().click();
  await page.locator("[data-page=deck]").getByRole("button", { name: "Back", exact: true }).click();
  await expect(page.locator("[data-page=deck]")).toHaveCount(0);
  await page.locator("[data-review-open]").click();
  await page.locator("[data-review-close]").click();
  await expect(page.locator("[data-review]")).toHaveCount(0);
}

test("reduce_motion_means_no_movement", async ({ page }) => {
  await recordAnimations(page);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await expect(page.locator("[data-deck]").first()).toBeVisible();
  await moveAround(page);
  expect((await recorded(page)).filter((a) => a.moves)).toEqual([]);
  expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
});

test("kata's own reduce motion setting means no movement", async ({ page }) => {
  await recordAnimations(page);
  await page.addInitScript(() => localStorage.setItem("kata.reduce-motion", "on"));
  await page.goto("/");
  await expect(page.locator("[data-deck]").first()).toBeVisible();
  await moveAround(page);
  expect((await recorded(page)).filter((a) => a.moves)).toEqual([]);
});

test("changing_motion_or_scheme_mid_slide_settles", async ({ page }) => {
  await page.goto("/");
  const deck = page.locator("[data-deck]").first();
  await expect(deck).toBeVisible();
  const home = page.locator("[data-page=home]");
  const homeLeft = await left(home);
  for (const change of ["scheme", "motion"] as const) {
    await deck.click();
    await page.evaluate(() => {
      for (const a of document.getAnimations()) a.pause();
    });
    if (change === "scheme") {
      await page.evaluate(() => (document.documentElement.dataset["scheme"] = "dark"));
      await page.evaluate(() => {
        for (const a of document.getAnimations()) a.play();
      });
    } else {
      await page.emulateMedia({ reducedMotion: "reduce" });
    }
    const opened = page.locator("[data-page=deck]");
    await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0);
    expect(await left(opened), change).toBeCloseTo(homeLeft, 0);
    expect(await opacity(opened), change).toBe(1);
    await expect(opened).toHaveCSS("visibility", "visible");
    await expect(home).toHaveCSS("visibility", "hidden");
    await opened.getByRole("button", { name: "Back", exact: true }).click();
    await expect(opened).toHaveCount(0);
    await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0);
    expect(await left(home), change).toBeCloseTo(homeLeft, 0);
    await expect(home).toHaveCSS("visibility", "visible");
  }
});

test("motion switched off while a page slides out still closes it", async ({ page }) => {
  await page.goto("/");
  const deck = page.locator("[data-deck]").first();
  await expect(deck).toBeVisible();
  await deck.click();
  const opened = page.locator("[data-page=deck]");
  await expect.poll(() => page.evaluate(() => document.getAnimations().length)).toBe(0);
  await opened.getByRole("button", { name: "Back", exact: true }).click();
  await page.evaluate(() => {
    for (const a of document.getAnimations()) a.pause();
  });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(opened).toHaveCount(0);
  await expect(page.locator("[data-page=home]")).toHaveCSS("visibility", "visible");
});

test("every_animation_is_240_ms_or_less", async ({ page }) => {
  await recordAnimations(page);
  await page.goto("/");
  await expect(page.locator("[data-deck]").first()).toBeVisible();
  await moveAround(page);
  await page.keyboard.press("ControlOrMeta+2");
  await page.locator("[data-page=browse] [data-collection]").first().click();
  await expect(page.locator("[data-page=collection]")).toBeAttached();
  const css = await page.evaluate(() => document.getAnimations().map((a) => Number(a.effect?.getTiming().duration ?? 0)));
  const all = await recorded(page);
  expect(all.length).toBeGreaterThan(2);
  for (const a of all) expect(a.length, a.target).toBeLessThanOrEqual(240);
  for (const length of css) expect(length).toBeLessThanOrEqual(240);
});

test("review closed while still growing shrinks into its button", async ({ page }) => {
  await freezeAnimations(page);
  await page.goto("/");
  const button = page.locator("[data-review-open]");
  await expect(button).toBeVisible();
  const from = await button.boundingBox();
  await freeze(page, true);
  await button.click();
  const layer = page.locator("[data-review]");
  await at(page, 60, async () => undefined);
  await page.locator("[data-review-close]").evaluate((el: HTMLElement) => el.click());
  const end = await at(page, 239.9, () => layer.boundingBox());
  expect(end && from && Math.abs(end.x - from.x) < 6 && Math.abs(end.width - from.width) < 6, JSON.stringify([end, from])).toBe(true);
  await settle(page);
  await freeze(page, false);
  await expect(layer).toHaveCount(0);
});
