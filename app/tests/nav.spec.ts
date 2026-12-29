// SPDX-License-Identifier: AGPL-3.0-or-later
// Navigation at both sizes: tabs or sidebar, the four places, the page
// stack and back, the keyboard, resizing, and the largest text.
import { expect, test, type Page } from "@playwright/test";

const BREAKPOINT = 760;
const isWide = (page: Page) => (page.viewportSize()?.width ?? 0) >= BREAKPOINT;

/** The control that opens `place` at this size. */
function placeControl(page: Page, place: string) {
  return page.locator(isWide(page) ? "[data-sidebar]" : "[data-tabs]").locator(`[data-place=${place}]`);
}

const top = (page: Page) => page.locator("[data-page][data-top]");

test("tabs_on_phone_sidebar_on_desktop", async ({ page }) => {
  await page.goto("/");
  if (isWide(page)) {
    await expect(page.locator("[data-sidebar]")).toBeVisible();
    await expect(page.locator("[data-tabs]")).toHaveCount(0);
    const sidebar = page.locator("[data-sidebar]");
    await expect(sidebar.getByRole("searchbox")).toBeVisible();
    for (const name of ["Languages", "Medicine", "Programming"]) {
      await expect(sidebar.getByText(name, { exact: true })).toBeVisible();
    }
  } else {
    await expect(page.locator("[data-tabs]")).toBeVisible();
    await expect(page.locator("[data-sidebar]")).toHaveCount(0);
    await expect(page.locator("[data-tabs] button")).toHaveText(["Home", "Browse", "Stats", "Settings"]);
  }
});

test("each_place_opens_its_shell", async ({ page }) => {
  await page.goto("/");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  for (const [place, heading] of [["browse", "Browse"], ["stats", "Stats"], ["settings", isWide(page) ? "Daily time" : "Settings"], ["home", "Home"]] as const) {
    await placeControl(page, place).click();
    await expect(top(page)).toHaveAttribute("data-page", place);
    await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(heading);
    await expect(placeControl(page, place)).toHaveAttribute("aria-current", "page");
  }
});

test("back_returns_and_keeps_scroll", async ({ page }) => {
  await page.goto("/?library=large");
  const home = page.locator("[data-page=home]");
  const decks = home.locator("[data-deck]");
  await expect(decks).toHaveCount(40);
  await decks.nth(30).scrollIntoViewIfNeeded();
  const scrolled = await home.evaluate((el) => el.scrollTop);
  expect(scrolled).toBeGreaterThan(200);
  const name = (await decks.nth(30).locator("[data-name]").textContent()) ?? "";

  const backs = isWide(page) ? ["button", "Escape", "ControlOrMeta+BracketLeft"] : ["button"];
  for (const how of backs) {
    await decks.nth(30).click();
    // Clicking may scroll the row fully into view first; back keeps what was there when it opened.
    const atOpen = await home.evaluate((el) => el.scrollTop);
    expect(Math.abs(atOpen - scrolled)).toBeLessThan(400);
    await expect(top(page)).toHaveAttribute("data-page", "deck");
    await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(name);
    if (how === "button") {
      await top(page).getByRole("button", { name: /^Back to / }).click();
    } else {
      await page.keyboard.press(how);
    }
    await expect(top(page)).toHaveAttribute("data-page", "home");
    expect(await home.evaluate((el) => el.scrollTop), how).toBe(atOpen);
    await expect(decks.nth(30), `${how}: focus returns to the deck`).toBeFocused();
  }
});

test("a place resets the stack", async ({ page }) => {
  await page.goto("/");
  await page.locator("[data-deck]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await placeControl(page, "home").click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(page.locator("[data-page]")).toHaveCount(1);
});

test("keyboard_opens_each_place", async ({ page }) => {
  await page.goto("/");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  for (const [key, place] of [["2", "browse"], ["3", "stats"], ["4", "settings"], ["1", "home"]] as const) {
    await page.keyboard.press(`ControlOrMeta+${key}`);
    await expect(top(page)).toHaveAttribute("data-page", place);
  }
});

test("place shortcuts follow the key's position, whatever the layout", async ({ page }) => {
  await page.goto("/");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.keyboard.press("ControlOrMeta+3");
  await expect(top(page)).toHaveAttribute("data-page", "stats");
  // On an AZERTY keyboard the 1 key types "&" without Shift.
  await page.evaluate(() =>
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "&", code: "Digit1", metaKey: true, ctrlKey: true, bubbles: true })),
  );
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("the page is the main landmark", async ({ page }) => {
  await page.goto("/");
  const main = page.getByRole("main");
  await expect(main).toHaveCount(1);
  await expect(main.locator("[data-page][data-top]")).toHaveCount(1);
});

test("keyboard_reaches_every_control", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-deck]").first()).toBeVisible();
  const controls = await page.evaluate(() => {
    const all = [...document.querySelectorAll<HTMLElement>("button, input, select, a[href], [tabindex]:not([tabindex='-1'])")];
    return all.filter((el) => !el.closest("[inert]")).length;
  });
  expect(controls).toBeGreaterThan(5);
  const seen = new Set<string>();
  for (let i = 0; i < controls + 5; i++) {
    await page.keyboard.press("Tab");
    const focused = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      if (!el || el === document.body) return null;
      el.dataset["tabSeen"] = "1";
      // A field's ring may be drawn on the label around it.
      const ringed = [el, el.closest("label")].some((r) => {
        const style = r && getComputedStyle(r);
        return style !== null && style.outlineStyle !== "none" && Number.parseFloat(style.outlineWidth) >= 2;
      });
      return { ring: ringed, label: el.outerHTML.slice(0, 80) };
    });
    if (focused) {
      expect(focused.ring, `no focus ring on ${focused.label}`).toBe(true);
      seen.add(focused.label);
    }
  }
  const missed = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("button, input, select, a[href], [tabindex]:not([tabindex='-1'])")]
      .filter((el) => !el.closest("[inert]") && el.dataset["tabSeen"] !== "1")
      .map((el) => el.outerHTML.slice(0, 80)),
  );
  expect(missed).toEqual([]);
});

test("resizing_across_the_breakpoint_keeps_the_page", async ({ page }) => {
  await page.goto("/");
  const start = page.viewportSize() ?? { width: 390, height: 844 };
  await placeControl(page, "browse").click();
  await page.locator("[data-page=browse] [data-collection]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  const heading = await top(page).getByRole("heading", { level: 1 }).textContent();

  await page.setViewportSize({ width: isWide(page) ? 600 : 1000, height: start.height });
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(heading ?? "");
  await expect(placeControl(page, "browse")).toHaveAttribute("aria-current", "page");

  await page.setViewportSize(start);
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page)).toHaveAttribute("data-page", "browse");
});

test("largest_text_size_still_fits", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(() => (document.documentElement.style.fontSize = "200%"));
  const problems = await page.evaluate(() => {
    const found: string[] = [];
    const doc = document.documentElement;
    if (doc.scrollWidth > doc.clientWidth) found.push(`page scrolls sideways: ${doc.scrollWidth} > ${doc.clientWidth}`);
    // The sidebar's decks scroll, and Settings stays in view: at the end of the list all of them are clear of it.
    document.querySelector("[data-sidebar-list]")?.scrollTo(0, 100_000);
    const nav = [...document.querySelectorAll<HTMLElement>("[data-tabs] button, [data-sidebar] button, [data-sidebar] label")];
    for (const el of nav) {
      if (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1) found.push(`clipped: ${el.textContent}`);
    }
    const rects = nav.map((el) => [el.textContent, el.getBoundingClientRect()] as const);
    for (const [i, [a, ra]] of rects.entries()) {
      for (const [b, rb] of rects.slice(i + 1)) {
        const overlap = ra.left < rb.right - 0.5 && rb.left < ra.right - 0.5 && ra.top < rb.bottom - 0.5 && rb.top < ra.bottom - 0.5;
        if (overlap) found.push(`overlap: ${a} and ${b}`);
      }
    }
    const pages = document.querySelector("[data-pages]")?.getBoundingClientRect();
    const tabs = document.querySelector("[data-tabs]")?.getBoundingClientRect();
    if (pages && tabs && pages.bottom > tabs.top + 0.5) found.push("pages run under the tabs");
    const visible = [...document.querySelectorAll<HTMLElement>("[data-page][data-top] button")];
    for (const el of visible) {
      if (el.scrollWidth > el.clientWidth + 1) found.push(`clipped: ${el.textContent}`);
    }
    return found;
  });
  expect(problems).toEqual([]);
});

test("the largest text never squeezes the page beside the sidebar", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-deck]").first()).toBeVisible();
  // The largest iOS Dynamic Type size sets the root to about 53 px.
  for (const [width, size] of [[760, "331%"], [1024, "331%"], [760, "200%"], [1280, "200%"]] as const) {
    await page.setViewportSize({ width, height: 800 });
    await page.evaluate((s) => {
      document.documentElement.style.fontSize = s;
      window.dispatchEvent(new Event("resize"));
    }, size);
    await expect
      .poll(async () =>
        page.evaluate(() => {
          if (document.querySelector("[data-tabs]")) return "tabs";
          const column = document.querySelector("[data-pages]")?.getBoundingClientRect().width ?? 0;
          const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
          return column >= 20 * rem ? "room" : `squeezed to ${column} px`;
        }),
      )
      .toMatch(/^(tabs|room)$/);
  }
});

test("long_names_in_the_sidebar_show_two_lines_at_most", async ({ page }) => {
  test.skip(!isWide(page), "the sidebar is the wide layout's");
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  const long = "Gross and microscopic anatomy of the upper limb ".repeat(3).slice(0, 120).trim();
  await page.evaluate(async (name) => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; renameDeck(id: string, n: string): Promise<void>; createCollection(n: string): Promise<string>; moveDecks(ids: string[], parent: string | null, c: string | null): Promise<void> } }).kataFake;
    const deck = fake.deckNamed("Anatomy");
    await fake.renameDeck(deck, name);
    await fake.moveDecks([deck], null, await fake.createCollection(name));
    window.dispatchEvent(new Event("focus"));
  }, long);
  const sidebar = page.locator("[data-sidebar]");
  const deck = sidebar.getByRole("button", { name: new RegExp(`^${long}`) });
  await expect(deck).toBeVisible();
  const lines = async (selector: string, near: ReturnType<typeof page.locator>) =>
    near.locator(selector).first().evaluate((el) => el.getBoundingClientRect().height / parseFloat(getComputedStyle(el).lineHeight));
  expect(await lines(".name", deck)).toBeLessThanOrEqual(2.05);
  // The whole name is still what a screen reader hears.
  await expect(deck).toHaveAccessibleName(new RegExp(`^${long}`));
  const heading = sidebar.locator(".collection", { hasText: long.slice(0, 40) });
  expect(await heading.evaluate((el) => el.getBoundingClientRect().height / parseFloat(getComputedStyle(el).lineHeight))).toBeLessThanOrEqual(2.05);
  // Pointing at a cut-short name shows the whole of it.
  await expect(deck.locator(".name")).toHaveAttribute("title", long);
  // A heading's title would be read twice by VoiceOver; Home shows it in full.
  await expect(heading).not.toHaveAttribute("title");
});

test("settings_goes_back_to_the_screen_it_was_chosen_from", async ({ page }) => {
  await page.goto("/");
  const ways = isWide(page) ? ["button", "Escape"] : ["button"];
  for (const how of ways) {
    await placeControl(page, "home").click();
    await page.locator("[data-page=home] [data-deck]").first().click();
    await expect(top(page)).toHaveAttribute("data-page", "deck");
    const deck = (await top(page).getByRole("heading", { level: 1 }).textContent()) ?? "";
    await placeControl(page, "settings").click();
    await expect(top(page)).toHaveAttribute("data-page", "settings");
    if (how === "button") await top(page).getByRole("button", { name: /^Back to / }).click();
    else await page.keyboard.press(how);
    await expect(top(page)).toHaveAttribute("data-page", "deck");
    await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(deck);
    await expect(placeControl(page, "home")).toHaveAttribute("aria-current", "page");
  }
  // Chosen straight after starting, it still goes back to Home.
  await page.goto("/");
  await placeControl(page, "settings").click();
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
});
