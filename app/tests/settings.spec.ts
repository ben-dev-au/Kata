// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings has a page for each topic (decision 173): on a Mac a list beside
// the page open, on a phone the list first. Everything the app keeps about
// itself is reached from there (decision 174).
import { expect, test, type Page } from "@playwright/test";
import { setTextSize } from "./text-size";

const top = (page: Page) => page.locator("[data-page][data-top]");
const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= 760;
const title = (page: Page) => top(page).getByRole("heading", { level: 1 });
const TOPICS = ["Daily time", "Study sessions", "Editor", "Appearance", "Sync and backups", "Connections", "About", "Import", "Archived", "Recently deleted"];

async function openSettings(page: Page, library = "stacks"): Promise<void> {
  await page.goto(`/?library=${library}`);
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.locator("[data-place=settings]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "settings");
}

test("settings_lists_every_topic_in_its_group", async ({ page }) => {
  await openSettings(page);
  const list = top(page).getByRole("navigation", { name: "Settings" });
  await expect(list.locator("[data-page-link] [data-topic]")).toHaveText(TOPICS);
  await expect(list.locator("[data-topic-group]")).toHaveText(["Studying", "This app", "Library"]);
});

test("a_phone_shows_the_list_first_with_each_pages_setting", async ({ page }) => {
  test.skip(wide(page), "the Mac shows a page beside the list");
  await openSettings(page);
  await expect(title(page)).toHaveText("Settings");
  const says = (topic: string) => top(page).locator(`[data-page-link=${topic}] [data-topic-now]`);
  await expect(says("daily-time")).toHaveText("No limit, 20 new a day");
  await expect(says("study-sessions")).toHaveText("Two grading buttons");
  await expect(says("editor-settings")).toHaveText("Code fits 60 characters");
  await expect(says("appearance")).toHaveText("Match system");
  await expect(says("about")).toHaveText("Kata 0.1.0");
  await expect(says("archived")).toHaveText("Nothing archived");
  // Changed on its page, and so in the list on the way back.
  await top(page).locator("[data-page-link=appearance]").click();
  await expect(title(page)).toHaveText("Appearance");
  await top(page).locator("[data-setting=scheme] [data-choice=dark]").click();
  await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await expect(says("appearance")).toHaveText("Dark");
});

test("a_mac_shows_the_first_topic_beside_the_list", async ({ page }) => {
  test.skip(!wide(page), "the phone shows the list alone");
  await openSettings(page);
  await expect(title(page)).toHaveText("Daily time");
  const list = top(page).getByRole("navigation", { name: "Settings" });
  await expect(list.locator("[aria-current=page]")).toHaveText("Daily time");
  await list.locator("[data-page-link=appearance]").click();
  await expect(title(page)).toHaveText("Appearance");
  await expect(title(page)).toBeFocused();
  await expect(list.locator("[aria-current=page]")).toHaveText("Appearance");
  const [listBox, titleBox] = [await list.boundingBox(), await title(page).boundingBox()];
  expect(titleBox?.x ?? 0).toBeGreaterThan((listBox?.x ?? 0) + (listBox?.width ?? 0));
});

test("on_a_mac_one_back_leaves_settings_however_many_topics_were_opened", async ({ page }) => {
  test.skip(!wide(page), "the phone goes back through the list");
  await openSettings(page);
  for (const topic of ["appearance", "about"]) await top(page).locator(`[data-page-link=${topic}]`).click();
  await expect(title(page)).toHaveText("About");
  await expect(top(page).getByRole("button", { name: /^Back/ })).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.locator("[data-place=settings]").first().click();
  await top(page).locator("[data-page-link=about]").click();
  await top(page).getByRole("button", { name: "Back to Home" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("the_sidebar_keeps_only_settings_at_its_foot_and_always_in_view", async ({ page }) => {
  test.skip(!wide(page), "the phone has tabs");
  await page.goto("/?library=wide");
  const side = page.locator("[data-sidebar]");
  await expect(side.locator("[data-sidebar-deck]").first()).toBeVisible();
  await expect(side.locator(".foot button")).toHaveText(["Settings"]);
  await page.setViewportSize({ width: 1280, height: 420 });
  const list = side.locator("[data-sidebar-list]");
  expect(await list.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
  const inView = () => side.locator("[data-place=settings]").evaluate((el) => el.getBoundingClientRect().bottom <= window.innerHeight);
  expect(await inView()).toBe(true);
  // The last deck still scrolls clear of the foot.
  await list.evaluate((el) => el.scrollTo(0, el.scrollHeight));
  const gap = await side.evaluate((el) => {
    const last = [...el.querySelectorAll("[data-sidebar-deck]")].at(-1)?.getBoundingClientRect().bottom ?? Infinity;
    return (el.querySelector(".foot")?.getBoundingClientRect().top ?? 0) - last;
  });
  expect(gap).toBeGreaterThanOrEqual(0);
});

test("choosing_settings_leaves_the_sidebar_where_it_was", async ({ page }) => {
  test.skip(!wide(page), "the phone has no sidebar");
  await page.goto("/");
  const languages = page.locator("[data-sidebar-collection]").first();
  const before = await languages.boundingBox();
  await page.locator("[data-place=settings]").focus();
  await page.keyboard.press("Enter");
  await expect(top(page)).toHaveAttribute("data-page", "settings");
  expect((await languages.boundingBox())?.y).toBe(before?.y);
});

for (const size of [100, 200]) {
  test(`a_deck_reached_by_keyboard_is_never_behind_settings_at_${String(size)}_percent`, async ({ page, browserName }) => {
    test.skip(!wide(page), "the phone has no sidebar");
    await page.goto("/?library=wide");
    const decks = page.locator("[data-sidebar-deck]");
    await expect(decks.nth(40)).toBeAttached();
    await setTextSize(page, `${String(size)}%`);
    await decks.first().focus();
    for (let i = 1; i <= 40; i++) {
      // Safari's Tab passes over buttons; with Option it stops at each.
      await page.keyboard.press(browserName === "webkit" ? "Alt+Tab" : "Tab");
      await expect(decks.nth(i)).toBeFocused();
      const room = await decks.nth(i).evaluate((el) => (document.querySelector("[data-sidebar] .foot")?.getBoundingClientRect().top ?? 0) - el.getBoundingClientRect().bottom);
      // Space for its focus ring too.
      expect(room, `deck ${String(i)}`).toBeGreaterThanOrEqual(4);
    }
  });
}

test("only_one_item_looks_chosen_with_connections_open", async ({ page }) => {
  test.skip(!wide(page), "the phone has tabs");
  await openSettings(page);
  await top(page).locator("[data-page-link=connections]").click();
  await expect(title(page)).toHaveText("Connections");
  await expect(page.locator("[data-sidebar] [aria-current=page]")).toHaveText(["Settings"]);
});

test("settings_fits_at_every_width_and_text_size", async ({ page }) => {
  await openSettings(page);
  for (const topic of ["daily-time", "study-sessions", "editor-settings", "appearance"]) {
    await top(page).locator(`[data-page-link=${topic}]`).click();
    await expect(top(page)).toHaveAttribute("data-page", topic);
    const sizes = wide(page) ? ([[760, "100%"], [1280, "100%"], [1280, "150%"]] as const) : ([[320, "100%"], [390, "100%"], [390, "200%"]] as const);
    for (const [width, size] of sizes) {
      await page.setViewportSize({ width, height: 800 });
      await setTextSize(page, size);
      const out = await top(page).evaluate((el) => {
        const edge = el.getBoundingClientRect();
        const pad = parseFloat(getComputedStyle(el).paddingRight);
        return [...el.querySelectorAll("button, p, h1, h2, input")].filter((p) => p.getBoundingClientRect().right > edge.right - pad + 1).map((p) => p.textContent);
      });
      expect(out, `${topic}, ${String(width)} px at ${size}`).toEqual([]);
    }
    await page.setViewportSize({ width: wide(page) ? 1280 : 390, height: 800 });
    await setTextSize(page, "100%");
    if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
  }
});

test("a_switch_says_whether_it_is_on", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=study-sessions]").click();
  const accents = top(page).getByRole("switch", { name: "Accents count" });
  await expect(accents).toHaveAttribute("aria-checked", "true");
  await expect(accents).toContainText("On");
  await accents.click();
  await expect(accents).toHaveAttribute("aria-checked", "false");
  await expect(accents).toContainText("Off");
});
