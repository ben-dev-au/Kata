// SPDX-License-Identifier: AGPL-3.0-or-later
// The deck card and the Ready panel on Home (decisions 120 and 124 to 135):
// names in line, the bar and its learn-by post, time or the next review,
// the day's ring with its key, the main number setting, and the sort.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  deckNamed(name: string): string;
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  setDeckCourse(deck: string, change: { assessments?: string[] }): Promise<void>;
}

function home(page: Page): Locator {
  return page.locator("[data-page=home]");
}

/** The deck named exactly `name`. */
function deck(page: Page, name: string): Locator {
  const named = new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
  return home(page).locator("[data-deck]").filter({ has: page.locator("[data-name]", { hasText: named }) });
}

/** The names' left edges, a section at a time. */
async function nameEdges(page: Page): Promise<number[][]> {
  return home(page)
    .locator("[data-collection-section]")
    .evaluateAll((sections) => sections.map((s) => [...s.querySelectorAll("[data-name]")].map((el) => Math.round(el.getBoundingClientRect().left))));
}

test("names_line_up_on_every_card", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  const edges = await nameEdges(page);
  expect(edges.flat().length).toBeGreaterThan(3);
  for (const section of edges) {
    // A tilted pile moves its card by a pixel or so at most.
    expect(Math.max(...section) - Math.min(...section)).toBeLessThanOrEqual(2);
  }
});

test("the_card_says_time_or_the_next_review", async ({ page }) => {
  await page.goto("/");
  // Cards left today: about how long they take.
  const busy = home(page).locator("[data-deck]").filter({ has: page.locator("[data-time]") }).first();
  await expect(busy.locator("[data-time]")).toHaveText(/^\d+ min$/);
  await expect(busy.locator("[data-next]")).toHaveCount(0);
  // Nothing left: when it comes round again, and a faint 0 in its ring.
  await page.goto("/?library=resting");
  const resting = deck(page, "Spanish verbs");
  await expect(resting.locator("[data-next]")).toHaveText(/^(later today|tomorrow|[A-Z][a-z]{2}|\d{1,2} [A-Z][a-z]{2})$/);
  await expect(resting.locator("[data-time]")).toHaveCount(0);
  await expect(resting.locator("[data-left]")).toHaveText("0");
  await expect(resting).toHaveAccessibleName(/^Spanish verbs, resting, next review /);
});

test("a_deck_done_today_closes_its_ring_with_a_tick", async ({ page }) => {
  await page.goto("/?library=resting");
  const done = deck(page, "Anatomy");
  await expect(done.locator("[data-tick]")).toBeVisible();
  await expect(done.locator("[data-ring]")).toHaveAttribute("data-finished", "true");
  await expect(done.locator("[data-arc]")).toHaveCount(1);
  await expect(done.locator("[data-arc=done]")).toHaveCount(1);
  await expect(done).toHaveAccessibleName(/^Anatomy, done today/);
});

test("the_learn_by_date_sits_at_the_bar_s_end", async ({ page }) => {
  await page.clock.install({ time: new Date(2026, 11, 14, 9, 0) });
  await page.goto("/");
  const name = await home(page).locator("[data-deck] [data-name]").first().innerText();
  await page.evaluate(async (named) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setDeckCourse(fake.deckNamed(named), { assessments: ["2026-11-02", "2027-02-10", "2027-05-01"] });
    window.dispatchEvent(new Event("focus"));
  }, name);
  const card = deck(page, name);
  const post = card.locator("[data-learn-by]");
  // The soonest still to come, not one already past.
  await expect(post).toHaveText("10 Feb");
  const bar = await card.locator("[data-bar]").boundingBox();
  const at = await post.boundingBox();
  expect(bar).not.toBeNull();
  expect(at).not.toBeNull();
  if (bar && at) {
    expect(at.x).toBeGreaterThanOrEqual(bar.x + bar.width);
    expect(at.x - (bar.x + bar.width)).toBeLessThan(12);
    expect(Math.abs(at.y + at.height / 2 - (bar.y + bar.height / 2))).toBeLessThan(6);
  }
});

test("the_ready_panel_shows_the_day_s_ring_and_its_key", async ({ page }) => {
  await page.goto("/");
  const panel = home(page).locator("[data-ready]");
  const day = panel.locator("[data-ready-day]");
  await expect(day).toBeVisible();
  const cards = Number(await day.getAttribute("data-cards"));
  expect(cards).toBeGreaterThan(0);
  await expect(day.locator("[data-ring] [data-left]")).toHaveText(cards.toLocaleString("en-AU"));
  // The key: a colour bar, a number and a word, for each part of the ring.
  for (const [key, word] of [["done", "done today"], ["new", "new"], ["due", "due"]] as const) {
    await expect(day.locator(`[data-key=${key}]`)).toContainText(word);
  }
  const fresh = Number(await day.locator("[data-key=new] b").innerText());
  const due = Number((await day.locator("[data-key=due] b").innerText()).replace(/,/g, ""));
  expect(fresh + due).toBe(cards);
  await expect(day.locator("[data-ready-time]")).toHaveText(/^\d+ min$/);
  await expect(panel).toHaveAccessibleName(new RegExp(`^${cards.toLocaleString("en-AU")} to do today: `));
  // A tray, not one more pile: no shadow under it.
  expect(await panel.evaluate((el) => getComputedStyle(el).boxShadow)).toMatch(/inset/);
  await expect(panel.getByRole("button", { name: "Review all" })).toBeVisible();
});

test("due_counts_add_up_and_new_cards_sit_beside_them", async ({ page }) => {
  // Decision 161: the day's new cards are shared, so no deck counts them as its own.
  await page.goto("/");
  const due = Number((await home(page).locator("[data-ready-day] [data-key=due] b").innerText()).replace(/,/g, ""));
  const shown = await home(page)
    .locator("[data-deck]")
    .evaluateAll((decks) => decks.map((d) => ({ id: d.getAttribute("data-deck") ?? "", ring: d.querySelector("[data-left]")?.textContent ?? "0", due: d.getAttribute("data-due") })));
  expect(shown.length).toBeGreaterThan(3);
  for (const d of shown) expect(d.ring.replace(/,/g, "")).toBe(d.due);
  expect(shown.reduce((sum, d) => sum + Number(d.due), 0)).toBe(due);
  if ((page.viewportSize()?.width ?? 0) >= 1000) {
    const busy = shown.find((d) => d.due !== "0");
    await expect(page.locator(`[data-sidebar-deck="${busy?.id ?? ""}"] .due`)).toHaveText(busy?.ring ?? "");
  }
  const fresh = home(page).locator("[data-deck] [data-new]").first();
  await expect(fresh).toHaveText(/^up to \d+ new$/);
});

test("a_deck_with_only_new_cards_says_so_plainly", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const id = await fake.createDeck("Only new", null);
    for (let i = 0; i < 4; i += 1) fake.addCard(id, "basic", `Front ${String(i)}`, "Back");
    window.dispatchEvent(new Event("focus"));
  });
  const card = deck(page, "Only new");
  await expect(card.locator("[data-left]")).toHaveText("0");
  const fresh = card.locator("[data-new]");
  await expect(fresh).toHaveText("up to 4 new");
  // Where nothing is due the new cards lead, in ink rather than muted.
  const ink = await card.locator("[data-name]").evaluate((el) => getComputedStyle(el).color);
  await expect(fresh).toHaveCSS("color", ink);
  await expect(card).toHaveAccessibleName(/^Only new, 0 due, up to 4 new, /);
});

test("the_minutes_setting_swaps_the_main_number", async ({ page }) => {
  await page.goto("/");
  const busy = home(page).locator("[data-deck]").filter({ has: page.locator("[data-time]") }).first();
  const minutes = (await busy.locator("[data-time]").innerText()).replace(" min", "");
  const cards = await busy.locator("[data-left]").innerText();
  expect(minutes).not.toBe(cards);
  const name = await busy.locator("[data-name]").innerText();
  await page.locator("[data-place=you]").first().click();
  await page.locator("[data-main-number=minutes]").click();
  await page.locator("[data-place=home]").first().click();
  const same = deck(page, name);
  await expect(same.locator("[data-left]")).toHaveText(minutes);
  // The line under the bar now says the cards instead.
  await expect(same.locator("[data-cards]")).toHaveText(`${cards} due`);
});

test("the_sort_choice_stays_after_a_restart", async ({ page }) => {
  await page.goto("/");
  const names = home(page).locator("[data-collection-section]").first().locator("[data-name]");
  await expect(names.first()).toBeVisible();
  await home(page).getByRole("button", { name: /^Sort by / }).click();
  await page.getByRole("menuitemradio", { name: "Name" }).click();
  await expect(home(page).locator("[data-sort-key]")).toHaveText("Name");
  await home(page).locator("[data-sort-way]").click();
  await expect(home(page).locator("[data-sort-way]")).toHaveText("Z to A");
  const sorted = await names.allInnerTexts();
  expect(sorted).toEqual([...sorted].sort((a, b) => b.localeCompare(a, "en-AU", { numeric: true, sensitivity: "base" })));
  await page.reload();
  await expect(home(page).locator("[data-sort-key]")).toHaveText("Name");
  await expect(home(page).locator("[data-sort-way]")).toHaveText("Z to A");
  expect(await names.allInnerTexts()).toEqual(sorted);
});

test("new_is_the_same_blue_on_the_card_and_the_deck_page", async ({ page }) => {
  // One colour, one meaning (decision 132): blue is new wherever a bar shows it.
  await page.goto("/");
  const card = home(page).locator("[data-deck]").filter({ has: page.locator("[data-bar] .n") }).first();
  const blue = await card.locator("[data-bar] .n").evaluate((el) => getComputedStyle(el).backgroundColor);
  await card.click();
  const deckPage = page.locator("[data-page=deck][data-top]");
  await expect(deckPage.locator(".bar .new")).toHaveCSS("background-color", blue);
  await expect(deckPage.locator(".key.new")).toHaveCSS("background-color", blue);
});

/** How far apart the middles of two boxes are, up and down. */
async function offMiddle(a: Locator, b: Locator): Promise<number> {
  const [one, two] = [await a.boundingBox(), await b.boundingBox()];
  if (!one || !two) throw new Error("not drawn");
  return Math.abs(one.y + one.height / 2 - (two.y + two.height / 2));
}

test("the_sort_key_sits_level_with_its_way_and_the_view_toggle", async ({ page }) => {
  await page.goto("/");
  const key = home(page).locator("[data-sort-key]");
  expect(await offMiddle(key, home(page).locator("[data-sort-way]"))).toBeLessThanOrEqual(1);
  expect(await offMiddle(key, home(page).locator("[data-layout=table]"))).toBeLessThanOrEqual(1);
});

test("the_sort_key_is_pressed_anywhere_in_its_half", async ({ page }) => {
  await page.goto("/");
  const half = await home(page).locator("[data-sort-key]").locator("xpath=ancestor::*[contains(@class, 'field')]").boundingBox();
  if (!half) throw new Error("not drawn");
  const middle = half.x + half.width / 2;
  for (const [x, y] of [[middle, half.y + 2], [middle, half.y + half.height - 2], [half.x + half.width - 2, half.y + half.height / 2]] as const) {
    await page.mouse.click(x, y);
    await expect(page.getByRole("menuitemradio", { name: "Name" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menuitemradio")).toHaveCount(0);
  }
});

test("the_ready_panel_is_padded_once", async ({ page }) => {
  await page.goto("/");
  const panel = home(page).locator("[data-ready]");
  await expect(panel.locator("[data-ready-day]")).toBeVisible();
  // Its two halves carry the padding and meet its edges, so the line
  // between them runs the panel's whole height (or width, on a phone).
  expect(await panel.evaluate((el) => getComputedStyle(el).padding)).toBe("0px");
});
