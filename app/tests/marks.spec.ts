// SPDX-License-Identifier: AGPL-3.0-or-later
// Marks and colour (decisions 125 and 126): colour at the summary, one
// meaning per colour, marks for card states, and dates without colour.
// Due is the same brick on every page (decision 171).
import { expect, test, type Locator, type Page } from "@playwright/test";

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

/** A colour token as the page computes it, for comparing with an element's. */
async function token(page: Page, name: string): Promise<string> {
  return page.evaluate((name) => {
    const probe = document.createElement("i");
    probe.style.color = `var(${name})`;
    document.body.append(probe);
    const colour = getComputedStyle(probe).color;
    probe.remove();
    return colour;
  }, name);
}

async function colourOf(target: Locator): Promise<string> {
  return target.evaluate((el) => getComputedStyle(el).color);
}

async function openDeck(page: Page, name: string, load = true): Promise<Locator> {
  if (load) await page.goto("/");
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly(name) }) }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(name);
  return top(page);
}

test("due_in_the_figures_strip_is_red_and_mastered_green", async ({ page }) => {
  const deck = await openDeck(page, "Anatomy");
  const due = deck.locator("[data-figure=due] b");
  expect(Number((await due.textContent())?.replace(/,/g, ""))).toBeGreaterThan(0);
  expect(await colourOf(due)).toBe(await token(page, "--due"));
  expect(await colourOf(deck.locator("[data-figure=mastered] b"))).toBe(await token(page, "--done"));
  // Only the summary carries colour: the card count stays ink.
  expect(await colourOf(deck.locator("[data-figure=cards] b"))).toBe(await token(page, "--ink"));
});

test("a_zero_due_is_not_red", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  // A deck whose only card is new: nothing due.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: string | null): Promise<string>; addCards(d: string, c: { kind: string; front: string; back: string; extra: string; choices: string[] }[]): Promise<string[]> } }).kataFake;
    const id = await fake.createDeck("Rivers", null);
    await fake.addCards(id, [{ kind: "basic", front: "Longest river?", back: "The Nile", extra: "", choices: [] }]);
    window.dispatchEvent(new Event("focus"));
  });
  const name = "Rivers";
  const deck = await openDeck(page, name, false);
  expect(await colourOf(deck.locator("[data-figure=due] b"))).toBe(await token(page, "--ink"));
});

test("the_progress_key_has_a_dot_in_each_colour", async ({ page }) => {
  const deck = await openDeck(page, "Anatomy");
  const dots = deck.locator("[data-progress] dt [data-key]");
  await expect(dots).toHaveCount(3);
  const colours = await dots.evaluateAll((els) => els.map((el) => getComputedStyle(el).backgroundColor));
  const bar = await deck.locator("[data-progress] [data-bar] [data-part]").evaluateAll((els) => els.map((el) => getComputedStyle(el).backgroundColor));
  expect(colours).toEqual(bar);
});

test("dates_carry_no_colour", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  const muted = await token(page, "--muted");
  // The plan line: minutes a day, and its date as a stamp in muted ink.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; name: string }[] }>; setDeckCourse(d: string, c: { assessments: string[] }): Promise<void>; setSetting(n: string, v: string): Promise<void> } }).kataFake;
    await fake.setSetting("daily_minutes", "60");
    const { decks } = await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() });
    const id = decks.find((d) => d.name === "Anatomy")?.id ?? "";
    const day = new Date();
    day.setDate(day.getDate() + 30);
    await fake.setDeckCourse(id, { assessments: [`${String(day.getFullYear())}-${String(day.getMonth() + 1).padStart(2, "0")}-${String(day.getDate()).padStart(2, "0")}`] });
    window.dispatchEvent(new Event("focus"));
  });
  const deck = await openDeck(page, "Anatomy", false);
  const plan = deck.locator("[data-plan]");
  await expect(plan).toContainText(/\d+ min a day/);
  await expect(plan).toMatchAriaSnapshot(`- paragraph: /^About \\d+ minutes? a day learns its new cards by /`);
  expect(await colourOf(plan.locator("[data-plan-date]"))).toBe(muted);
});

test("card_rows_show_a_mark_not_a_state_word", async ({ page }) => {
  const deck = await openDeck(page, "Anatomy");
  const rows = deck.locator("[data-card-list] [data-card]");
  await expect(rows.first()).toBeVisible();
  const colours: Record<string, string> = {
    due: await token(page, "--due"),
    learning: await token(page, "--learn"),
    new: await token(page, "--muted"),
    mastered: await token(page, "--done"),
  };
  const words: Record<string, string> = { due: "Due", learning: "Learning", new: "New", mastered: "Mastered" };
  for (const row of (await rows.all()).slice(0, 12)) {
    const state = (await row.getAttribute("data-state")) ?? "";
    // The word is gone from sight, but a screen reader still hears it.
    await expect(row.locator("[data-row-detail]", { hasText: words[state] ?? "?" })).toHaveCount(0);
    await expect(row).toHaveAccessibleName(new RegExp(`${words[state] ?? "?"}\\.`));
    expect(await row.locator("svg.mark").evaluate((el) => getComputedStyle(el).color)).toBe(colours[state]);
  }
});

test("a_due_card_s_mark_is_red", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.keyboard.press("ControlOrMeta+2");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await top(page).locator("[data-popover=filter]").click();
  for (const other of ["learning", "new", "mastered"]) await top(page).locator(`[data-popover-panel=filter] [data-tick=${other}] input`).uncheck();
  await page.keyboard.press("Escape");
  const row = top(page).locator("[data-card-list] [data-card][data-state=due]").first();
  await expect(row).toBeVisible();
  expect(await row.locator("svg.mark").evaluate((el) => getComputedStyle(el).color)).toBe(await token(page, "--due"));
  // In Browse the detail is the deck alone.
  await expect(row.locator("[data-row-detail]")).toHaveText(/^[^,]+$/);
});

test("the_ready_panel_has_no_red_underline", async ({ page }) => {
  await page.goto("/");
  const ready = page.locator("[data-page=home] [data-review-open]");
  await expect(ready).toBeVisible();
  const reds = [await token(page, "--danger"), await token(page, "--due")];
  const shadows = await page.locator("[data-page=home] [data-ready] *").evaluateAll((els) => els.map((el) => getComputedStyle(el).boxShadow));
  expect(shadows.some((s) => reds.some((red) => s.includes(red)))).toBe(false);
});

test("green_on_home_is_mastered_and_never_done_today", async ({ page }) => {
  // One colour, one meaning (decision 170): what's done today steps back in grey.
  await page.goto("/");
  const panel = page.locator("[data-page=home] [data-ready]");
  await expect(panel.locator("[data-ready-day]")).toBeVisible();
  const [green, spent, red] = [await token(page, "--done"), await token(page, "--spent"), await token(page, "--due")];
  const stroke = (at: Locator) => at.evaluate((el) => getComputedStyle(el).stroke);
  const ground = (at: Locator) => at.evaluate((el) => getComputedStyle(el).backgroundColor);
  expect(await stroke(panel.locator("[data-arc=done]"))).toBe(spent);
  expect(await ground(panel.locator("[data-key=done] i"))).toBe(spent);
  expect(await stroke(panel.locator("[data-arc=due]"))).toBe(red);
  expect(await ground(panel.locator("[data-key=due] i"))).toBe(red);
  expect(await ground(page.locator("[data-page=home] [data-deck] [data-bar] .m").first())).toBe(green);

  // A deck finished today: its ring and the table's tick.
  await page.goto("/?library=resting");
  expect(await stroke(page.locator("[data-page=home] [data-finished] [data-arc=done]"))).toBe(spent);
  await page.locator("[data-page=home] [data-layout=table]").click();
  expect(await colourOf(page.getByRole("img", { name: "Done today" }))).toBe(spent);
});
