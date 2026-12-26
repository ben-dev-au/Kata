// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings has a page for each topic (decision 173): on a Mac a list beside
// the page open, on a phone the list first. Everything the app keeps about
// itself is reached from there (decision 174).
import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { setTextSize } from "./text-size";

const top = (page: Page) => page.locator("[data-page][data-top]");
const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= 760;
const title = (page: Page) => top(page).getByRole("heading", { level: 1 });
/** How a topic is set, under its name on a phone. */
const says = (page: Page, topic: string) => top(page).locator(`[data-page-link=${topic}] [data-topic-now]`);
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
  await expect(says(page, "daily-time")).toHaveText("No limit, 20 new a day");
  await expect(says(page, "study-sessions")).toHaveText("Two grading buttons");
  await expect(says(page, "editor-settings")).toHaveText("Code fits 60 characters");
  await expect(says(page, "appearance")).toHaveText("Match system");
  await expect(says(page, "archived")).toHaveText("Nothing archived");
  // Changed on its page, and so in the list on the way back.
  await top(page).locator("[data-page-link=appearance]").click();
  await expect(title(page)).toHaveText("Appearance");
  await top(page).locator("[data-setting=scheme] [data-choice=dark]").click();
  await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await expect(says(page, "appearance")).toHaveText("Dark");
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
  // Every topic is opened and measured at each size.
  test.slow();
  await openSettings(page);
  const topics = await top(page).locator("[data-page-link]").evaluateAll((els) => els.map((el) => el.getAttribute("data-page-link") ?? ""));
  const sizes = wide(page) ? ([[760, "100%"], [852, "130%"], [1000, "100%"], [1000, "150%"], [1280, "100%"], [1280, "150%"]] as const) : ([[320, "100%"], [390, "100%"], [390, "200%"]] as const);
  for (const topic of topics) {
    await top(page).locator(`[data-page-link=${topic}]`).click();
    await expect(top(page).locator(`[data-shown-page=${topic}]`)).toBeVisible();
    for (const [width, size] of sizes) {
      await page.setViewportSize({ width, height: 800 });
      await setTextSize(page, size);
      const { out, rems } = await top(page).evaluate((el) => {
        const edge = el.getBoundingClientRect();
        const pad = parseFloat(getComputedStyle(el).paddingRight);
        return {
          out: [...el.querySelectorAll("button, p, h1, h2, input")].filter((p) => p.getBoundingClientRect().right > edge.right - pad + 1).map((p) => p.textContent),
          rems: (el.querySelector("[data-shown-page]")?.getBoundingClientRect().width ?? 0) / parseFloat(getComputedStyle(document.documentElement).fontSize),
        };
      });
      const at = `${topic}, ${String(width)} px at ${size}`;
      expect(out, at).toEqual([]);
      // Beside the sidebar, never less room than any other page is promised.
      if (await page.locator("[data-sidebar]").count()) expect(rems, at).toBeGreaterThanOrEqual(14);
    }
    await page.setViewportSize({ width: wide(page) ? 1280 : 390, height: 800 });
    await setTextSize(page, "100%");
    if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
  }
});

test("a_window_too_narrow_for_two_columns_shows_the_list_then_the_page", async ({ page }) => {
  test.skip(!wide(page), "a phone always does");
  await page.setViewportSize({ width: 800, height: 800 });
  await openSettings(page);
  await expect(page.locator("[data-sidebar]")).toBeVisible();
  await expect(title(page)).toHaveText("Settings");
  await top(page).locator("[data-page-link=about]").click();
  await expect(title(page)).toHaveText("About");
  await expect(top(page).locator("[data-page-link]")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(title(page)).toHaveText("Settings");
  await page.keyboard.press("Escape");
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("leaving_settings_puts_focus_on_the_page_it_goes_to", async ({ page }) => {
  await openSettings(page);
  if (wide(page)) await top(page).locator("[data-page-link=about]").click();
  await top(page).getByRole("button", { name: "Back to Home" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(title(page)).toBeFocused();
});

test("pressing_the_open_topic_keeps_what_was_typed", async ({ page }) => {
  test.skip(!wide(page), "a phone's list has no open topic");
  await openSettings(page);
  await top(page).getByLabel("From", { exact: true }).fill("2027-01-04");
  await top(page).locator("[data-page-link=daily-time]").click();
  await expect(top(page).getByLabel("From", { exact: true })).toHaveValue("2027-01-04");
});

test("a_connection_that_isnt_working_says_so_in_the_list", async ({ page }) => {
  test.skip(wide(page), "the Mac's list has no summaries");
  await page.goto("/?library=stacks");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const { kataFake } = window as unknown as { kataFake: { takePort(port: number): void; setConnections(on: boolean, port: number, allowed: string[]): Promise<unknown> } };
    kataFake.takePort(8765);
    await kataFake.setConnections(true, 8765, []);
  });
  await page.locator("[data-place=settings]").first().click();
  await expect(says(page, "connections")).toHaveText("On, but not working");
});

test("a_change_still_saving_when_the_page_closes_shows_in_the_list", async ({ page }) => {
  test.skip(wide(page), "the Mac's list has no summaries");
  await openSettings(page);
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; kataFake: { setConnections(...args: unknown[]): Promise<unknown> } };
    const save = w.kataFake.setConnections.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.setConnections = async (...args) => {
      await held;
      return save(...args);
    };
  });
  await top(page).locator("[data-page-link=connections]").click();
  await top(page).getByRole("switch", { name: "Let other apps use Kata" }).click();
  await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await expect(says(page, "connections")).toHaveText("Off");
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  await expect(says(page, "connections")).toHaveText("On");
});

test("a_setting_that_cant_be_saved_says_so_where_it_was_pressed", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=daily-time]").click();
  await top(page).getByText("More about how a day is shared").click();
  const last = top(page).locator("[data-setting=finalCards]");
  await last.scrollIntoViewIfNeeded();
  await page.evaluate(() => {
    (window as unknown as { kataFake: { setSetting: () => Promise<never> } }).kataFake.setSetting = () => Promise.reject(new Error("locked"));
  });
  await last.getByRole("button", { name: "Every card" }).click();
  await expect(top(page).locator("[data-setting-problem]")).toBeInViewport();
});

test("dates_typed_while_a_holiday_saves_are_kept", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=daily-time]").click();
  const [from, to] = [top(page).getByLabel("From", { exact: true }), top(page).getByLabel("To", { exact: true })];
  await from.fill("2027-01-04");
  await to.fill("2027-01-08");
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; saves: number; kataFake: { setSetting(...args: unknown[]): Promise<unknown> } };
    const save = w.kataFake.setSetting.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.saves = 0;
    w.kataFake.setSetting = async (...args) => {
      w.saves += 1;
      await held;
      return save(...args);
    };
  });
  await top(page).getByRole("button", { name: "Add holiday" }).click();
  await expect(top(page).locator("[data-holiday]")).toHaveCount(1);
  await from.fill("2027-04-02");
  // The next save starts only once the holiday's is done with.
  await top(page).getByRole("button", { name: "Tuesday" }).click();
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  await expect.poll(() => page.evaluate(() => (window as unknown as { saves: number }).saves)).toBe(2);
  await expect(from).toHaveValue("2027-04-02");
});

test("a_holiday_that_cant_be_saved_keeps_its_dates", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=daily-time]").click();
  const [from, to] = [top(page).getByLabel("From", { exact: true }), top(page).getByLabel("To", { exact: true })];
  await from.fill("2027-01-04");
  await to.fill("2027-01-08");
  await page.evaluate(() => {
    (window as unknown as { kataFake: { setSetting: () => Promise<never> } }).kataFake.setSetting = () => Promise.reject(new Error("locked"));
  });
  await top(page).getByRole("button", { name: "Add holiday" }).click();
  await expect(top(page).locator("[data-setting-problem]")).toBeVisible();
  await expect(top(page).locator("[data-holiday]")).toHaveCount(0);
  await expect(from).toHaveValue("2027-01-04");
  await expect(to).toHaveValue("2027-01-08");
});

test("about_says_the_version_and_the_licence", async ({ page }) => {
  const { version } = JSON.parse(readFileSync(join(import.meta.dirname, "..", "package.json"), "utf8")) as { version: string };
  await openSettings(page);
  if (!wide(page)) await expect(says(page, "about")).toHaveText(`Kata ${version}`);
  await top(page).locator("[data-page-link=about]").click();
  await expect(top(page).locator("[data-version]")).toHaveText(`Kata ${version}`);
  await expect(top(page)).toContainText("Free software under the GNU Affero General Public License, version 3 or later.");
});

test("katas_own_reduce_motion_stops_the_switches_sliding", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=appearance]").click();
  const motion = top(page).getByRole("switch", { name: "Reduce motion" });
  const slides = () => motion.locator("i").evaluate((el) => parseFloat(getComputedStyle(el, "::after").transitionDuration) > 0);
  expect(await slides()).toBe(true);
  await motion.click();
  expect(await slides()).toBe(false);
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

test("a_holiday_half_typed_is_kept_as_the_window_narrows_and_widens", async ({ page }) => {
  test.skip(!wide(page), "a phone has one width");
  await openSettings(page);
  const from = top(page).getByLabel("From", { exact: true });
  await from.fill("2027-01-04");
  await page.setViewportSize({ width: 700, height: 800 });
  await expect(top(page).locator("[data-topic-now]").first()).toBeVisible();
  await top(page).locator("[data-page-link=daily-time]").click();
  await expect(from).toHaveValue("2027-01-04");
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(from).toHaveValue("2027-01-04");
});

test("holidays_added_either_side_of_leaving_the_page_are_all_kept", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=daily-time]").click();
  const [from, to] = [top(page).getByLabel("From", { exact: true }), top(page).getByLabel("To", { exact: true })];
  const add = async (first: string, last: string) => {
    await from.fill(first);
    await to.fill(last);
    await top(page).getByRole("button", { name: "Add holiday" }).click();
  };
  // Saves wait until let go: the second is still in the first page's queue as it closes.
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; kataFake: { setSetting(...args: unknown[]): Promise<unknown> } };
    const save = w.kataFake.setSetting.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.setSetting = async (...args) => {
      await held;
      return save(...args);
    };
  });
  await add("2027-01-04", "2027-01-08");
  await add("2027-04-02", "2027-04-05");
  await expect(top(page).locator("[data-holiday]")).toHaveCount(2);
  if (wide(page)) await top(page).locator("[data-page-link=about]").click();
  else await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await top(page).locator("[data-page-link=daily-time]").click();
  await add("2027-07-01", "2027-07-02");
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  const kept = () => page.evaluate(async () => (await (window as unknown as { kataFake: { workload(): Promise<{ holidays: { from: string }[] }> } }).kataFake.workload()).holidays.map((h) => h.from));
  await expect.poll(kept).toEqual(["2027-01-04", "2027-04-02", "2027-07-01"]);
  await expect(top(page).locator("[data-holiday]")).toHaveCount(3);
});

test("light_or_dark_reads_as_it_looks_when_it_cannot_be_kept", async ({ page }) => {
  await openSettings(page);
  await page.evaluate(() => {
    Storage.prototype.setItem = () => {
      throw new Error("full");
    };
  });
  await top(page).locator("[data-page-link=appearance]").click();
  await top(page).locator("[data-setting=scheme]").getByRole("button", { name: "Dark" }).click();
  await expect(page.locator("html")).toHaveAttribute("data-scheme", "dark");
  if (wide(page)) {
    await top(page).locator("[data-page-link=about]").click();
  } else {
    await top(page).getByRole("button", { name: "Back to Settings" }).click();
    await expect(says(page, "appearance")).toHaveText("Dark");
  }
  await top(page).locator("[data-page-link=appearance]").click();
  await expect(top(page).locator("[data-setting=scheme]").getByRole("button", { name: "Dark" })).toHaveAttribute("aria-pressed", "true");
});

test("daily_time_stays_as_it_was_as_the_window_widens", async ({ page }) => {
  test.skip(!wide(page), "a phone has one width");
  await page.setViewportSize({ width: 800, height: 800 });
  await openSettings(page);
  await top(page).locator("[data-page-link=daily-time]").click();
  await top(page).getByText("More about how a day is shared").click();
  const last = top(page).locator("[data-setting=finalCards]");
  await page.evaluate(() => {
    (window as unknown as { kataFake: { setSetting: () => Promise<never> } }).kataFake.setSetting = () => Promise.reject(new Error("locked"));
  });
  await last.getByRole("button", { name: "Every card" }).click();
  await expect(top(page).locator("[data-setting-problem]")).toBeVisible();
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(top(page).locator("[data-page-link]").first()).toBeVisible();
  await expect(top(page).locator("details")).toHaveAttribute("open", "");
  await expect(last).toBeVisible();
  await expect(top(page).locator("[data-setting-problem]")).toBeVisible();
});

test("a_daily_time_save_that_fails_is_not_said_on_connections", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=daily-time]").click();
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; kataFake: { setSetting(...args: unknown[]): Promise<unknown> } };
    const save = w.kataFake.setSetting.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.setSetting = async (name, ...rest) => {
      await held;
      if (name === "easy_days") throw new Error("locked");
      return save(name, ...rest);
    };
  });
  await top(page).getByRole("button", { name: "Tuesday" }).click();
  if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await top(page).locator("[data-page-link=connections]").click();
  await expect(top(page).getByText("Cards from assistants")).toBeVisible();
  // Its own save waits behind the one that fails, and is kept.
  await top(page).getByRole("button", { name: "Straight in" }).first().click();
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  const kept = () => page.evaluate(async () => (await (window as unknown as { kataFake: { workload(): Promise<{ assistantCards: string }> } }).kataFake.workload()).assistantCards);
  await expect.poll(kept).toBe("straight");
  const said = top(page).getByText("Kata couldn't save that. Try again.");
  await expect(said).toHaveCount(0);
  // Daily time says it on the way back, then not again.
  const backTo = async (topic: string) => {
    if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
    await top(page).locator(`[data-page-link=${topic}]`).click();
  };
  await backTo("daily-time");
  await expect(said).toBeVisible();
  await backTo("about");
  await backTo("daily-time");
  await expect(top(page).getByRole("button", { name: "Tuesday" })).toBeVisible();
  await expect(said).toHaveCount(0);
});

test("a_save_that_fails_twice_is_not_said_again_on_the_next_visit", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=connections]").click();
  await page.evaluate(() => {
    const w = window as unknown as { tries: number; kataFake: { setSetting: () => Promise<never> } };
    w.tries = 0;
    w.kataFake.setSetting = () => {
      w.tries += 1;
      return Promise.reject(new Error("locked"));
    };
  });
  const straight = top(page).getByRole("button", { name: "Straight in" }).first();
  const said = top(page).getByText("Kata couldn't save that. Try again.");
  for (const tries of [1, 2]) {
    await straight.click();
    await expect.poll(() => page.evaluate(() => (window as unknown as { tries: number }).tries)).toBe(tries);
    await expect(said).toBeVisible();
    await expect(straight).toHaveAttribute("aria-pressed", "false");
  }
  if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await top(page).locator("[data-page-link=about]").click();
  if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
  await top(page).locator("[data-page-link=connections]").click();
  await expect(straight).toBeVisible();
  await expect(said).toHaveCount(0);
});

test("a_failed_save_waits_until_connections_can_show_it", async ({ page }) => {
  await openSettings(page);
  await top(page).locator("[data-page-link=connections]").click();
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; failed: boolean; unread: boolean; kataFake: { setSetting: () => Promise<never>; connections(): Promise<unknown> } };
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.setSetting = async () => {
      await held;
      w.failed = true;
      throw new Error("locked");
    };
    const read = w.kataFake.connections.bind(w.kataFake);
    w.unread = true;
    w.kataFake.connections = () => (w.unread ? Promise.reject(new Error("locked")) : read());
  });
  const go = async (topic: string) => {
    if (!wide(page)) await top(page).getByRole("button", { name: "Back to Settings" }).click();
    await top(page).locator(`[data-page-link=${topic}]`).click();
  };
  await top(page).getByRole("button", { name: "Straight in" }).first().click();
  await go("about");
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  await page.waitForFunction(() => (window as unknown as { failed: boolean }).failed);
  await go("connections");
  await expect(top(page).getByText("Kata couldn't read Connections")).toBeVisible();
  await go("about");
  await page.evaluate(() => {
    (window as unknown as { unread: boolean }).unread = false;
  });
  await go("connections");
  await expect(top(page).getByText("Kata couldn't save that. Try again.")).toBeVisible();
});
