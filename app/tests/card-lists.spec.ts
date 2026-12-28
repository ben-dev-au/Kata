// SPDX-License-Identifier: AGPL-3.0-or-later
// A deck page's cards filtered, sorted and in columns, over the made-up
// library: a deck with two others inside it.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { setTextSize } from "./text-size";

const BREAKPOINT = 760;

type Query = { text: string; deck: string | null; own?: boolean; states?: string[]; decks?: string[]; sort?: { key: string; reversed: boolean } };
type Row = { id: string; deck: string; front: string };
type Fake = {
  browse(query: Query, after: string | null, limit: number): Promise<{ total: number | null; rows: Row[] }>;
  deckNamed(name: string): string;
  moveDecks(ids: string[], parent: string, collection: null): Promise<void>;
  suspendElsewhere(id: string): void;
  setArchived(kind: string, id: string, archived: boolean): Promise<void>;
};

const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
const top = (page: Page) => page.locator("[data-page][data-top]");
const menu = (page: Page) => top(page).locator("[data-popover-panel=filter]");
const fronts = (page: Page) => top(page).locator("[data-card-list] [data-front]");

/** What the core itself says of Anatomy's cards, by the decks' names. */
async function core(page: Page, query: Omit<Partial<Query>, "deck" | "decks"> & { decks?: string[] }): Promise<{ total: number; fronts: string[] }> {
  return page.evaluate(async (q) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const { decks, ...rest } = q;
    const page = await fake.browse({ text: "", deck: fake.deckNamed("Anatomy"), ...rest, ...(decks && { decks: decks.map((d) => fake.deckNamed(d)) }) }, null, 5);
    return { total: page.total ?? -1, fronts: page.rows.map((r) => r.front) };
  }, query);
}

async function openAnatomy(page: Page): Promise<void> {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    for (const inside of ["Histology", "Physiology"]) await fake.moveDecks([fake.deckNamed(inside)], fake.deckNamed("Anatomy"), null);
    window.dispatchEvent(new Event("focus"));
  });
  const deck = page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Anatomy$/ }) });
  await expect(page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Histology$/ }) })).toHaveCount(0);
  await deck.click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
}

async function sortBy(page: Page, key: string): Promise<void> {
  await top(page).getByRole("group", { name: "Sort cards" }).getByRole("button", { name: /^Sort by/ }).click();
  await top(page).locator(`[data-sort-option=${key}]`).click();
}

async function first(page: Page, wanted: string[]): Promise<void> {
  await expect.poll(async () => (await fronts(page).allTextContents()).slice(0, wanted.length)).toEqual(wanted);
}

const count = (page: Page): Locator => top(page).locator("[data-cards-count]");

test("a_deck_s_filters_narrow_its_cards_and_go_when_it_is_left", async ({ page }) => {
  await openAnatomy(page);
  const all = (await core(page, {})).total;
  await top(page).locator("[data-popover=filter]").click();
  await menu(page).getByRole("checkbox", { name: "Mastered" }).uncheck();
  const rest = (await core(page, { states: ["due", "learning", "new"] })).total;
  await expect(count(page)).toHaveText(`${String(rest)} of ${String(all)}`);

  // Its decks: its own cards, and each deck inside it.
  await menu(page).getByRole("button", { name: "Deck" }).click();
  await expect(menu(page).locator("[data-tick]")).toHaveText(["Anatomy only", "Histology", "Physiology"]);
  await menu(page).getByRole("checkbox", { name: "Histology" }).check();
  const histology = (await core(page, { states: ["due", "learning", "new"], decks: ["Histology"] })).total;
  await expect(count(page)).toHaveText(`${String(histology)} of ${String(all)}`);
  await page.keyboard.press("Escape");
  await expect(top(page).locator("[data-filter-chip]")).toHaveText(["All but mastered", "Histology"]);

  // Its own cards are in one deck: nothing to choose between, and none left hidden.
  await top(page).locator("[data-scope=own]").click();
  await expect(top(page).locator("[data-filter-chip]")).toHaveText(["All but mastered"]);
  // A new list: the room kept for the last one goes with it.
  await expect(top(page).locator("[data-card-list]").locator("xpath=..")).not.toHaveAttribute("style", /min-height/);
  await top(page).locator("[data-popover=filter]").click();
  await expect(menu(page).locator("[data-filter=decks]")).toHaveCount(0);
  await page.keyboard.press("Escape");

  await top(page).getByRole("button", { name: /^Back to / }).click();
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Anatomy$/ }) }).click();
  await expect(count(page)).toHaveText(String(all));
  await expect(top(page).locator("[data-filtered]")).toHaveCount(0);
});

test("a_sort_goes_across_the_decks_inside_and_is_kept_for_the_next_visit", async ({ page }) => {
  await openAnatomy(page);
  await first(page, (await core(page, {})).fronts);
  await expect(top(page).locator("[data-sort-key]")).toHaveText("Deck order");
  await expect(top(page).locator("[data-sort-way]")).toHaveCount(0);
  await sortBy(page, "question");
  await first(page, (await core(page, { sort: { key: "question", reversed: false } })).fronts);
  await top(page).locator("[data-sort-way]").click();
  await expect(top(page).locator("[data-sort-way]")).toHaveText("Z to A");
  await first(page, (await core(page, { sort: { key: "question", reversed: true } })).fronts);
  await page.reload();
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Rust$/ }) }).click();
  await expect(top(page).locator("[data-sort-key]")).toHaveText("Question");
  await expect(top(page).locator("[data-sort-way]")).toHaveText("Z to A");
});

test("a_deck_with_none_inside_says_deck_order_until_dates_are_asked_for", async ({ page }) => {
  await page.goto("/");
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Rust$/ }) }).click();
  // An imported card can hold an older date than its place in the deck.
  await expect(top(page).locator("[data-sort-key]")).toHaveText("Deck order");
  await expect(top(page).locator("[data-sort-way]")).toHaveCount(0);
  await sortBy(page, "added");
  await expect(top(page).locator("[data-sort-key]")).toHaveText("Date added");
  await expect(top(page).locator("[data-sort-way]")).toHaveText("Oldest first");
  const before = (await fronts(page).allTextContents())[0];
  await top(page).locator("[data-sort-way]").click();
  await expect(top(page).locator("[data-sort-way]")).toHaveText("Newest first");
  await expect(fronts(page).first()).not.toHaveText(before ?? "");
  await expect(top(page).locator("[data-row-deck]")).toHaveCount(0);
});

test("each_card_names_its_deck_and_shows_its_columns", async ({ page }) => {
  await openAnatomy(page);
  await expect(top(page).locator("[data-row-deck]").first()).toHaveText("Anatomy");
  const heads = top(page).locator("[data-card-heads] [data-card-column]");
  if (wide(page)) {
    await expect(heads).toHaveText(["Card", "Due", "Last studied"]);
    // A column's head sorts by it, and turns it round.
    await heads.filter({ hasText: "Last studied" }).click();
    await expect(top(page).locator("[data-sort-way]")).toHaveText("Newest first");
    await heads.filter({ hasText: "Last studied" }).click();
    await expect(top(page).locator("[data-sort-way]")).toHaveText("Oldest first");
    await top(page).locator("[data-popover=columns]").click();
    await top(page).locator("[data-popover-panel=columns]").getByRole("checkbox", { name: "Type" }).check();
    await top(page).locator("[data-popover-panel=columns]").getByRole("checkbox", { name: "Due" }).uncheck();
    await page.keyboard.press("Escape");
    await expect(top(page).locator("[data-card-list] [data-row]").first().locator("[data-cell]")).toHaveCount(2);
    await expect(top(page).locator("[data-cell=kind]").first()).toContainText(/Basic|Reversed|Cloze|Typed|Multiple choice/);
  } else {
    await expect(top(page).locator("[data-popover=columns]")).toBeHidden();
    await expect(heads).toHaveCount(0);
    for (const [key, name] of [["due", "Due"], ["studied", "Last studied"], ["added", "Added"], ["known", "How well known"]] as const) {
      await sortBy(page, key);
      await expect(heads).toHaveText(["Card", name]);
    }
  }
});

test("a_column_s_head_keeps_the_keyboard_s_place_as_it_sorts", async ({ page }) => {
  test.skip(!wide(page), "a phone's list has the one column");
  await openAnatomy(page);
  const head = top(page).locator("[data-card-heads] [data-card-column=due]");
  await head.focus();
  await page.keyboard.press("Enter");
  await expect(top(page).locator("[data-sort-way]")).toHaveText("Soonest first");
  await expect(head).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(top(page).locator("[data-sort-way]")).toHaveText("Latest first");
  await expect(head).toBeFocused();
});

test("a_card_in_an_archived_deck_says_so_where_its_day_would_be", async ({ page }) => {
  await openAnatomy(page);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("Histology"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await sortBy(page, "due");
  await top(page).locator("[data-popover=filter]").click();
  await menu(page).getByRole("button", { name: "Deck" }).click();
  await menu(page).getByRole("checkbox", { name: "Histology" }).check();
  await page.keyboard.press("Escape");
  await expect(top(page).locator("[data-cell=due]").first()).toContainText("Archived");
});

test("a_suspended_card_says_so", async ({ page }) => {
  await openAnatomy(page);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    fake.suspendElsewhere((await fake.browse({ text: "", deck: fake.deckNamed("Anatomy") }, null, 1)).rows[0]?.id ?? "");
    window.dispatchEvent(new Event("focus"));
  });
  const row = top(page).locator("[data-card-list] [data-card]").first();
  await expect(row).toHaveAttribute("data-suspended", "true");
  await expect(row).toContainText("Suspended");
  await top(page).locator("[data-popover=filter]").click();
  await menu(page).getByRole("button", { name: "Suspended" }).click();
  await menu(page).getByRole("radio", { name: "Only suspended cards" }).check();
  await expect(count(page)).toHaveText("1 of 310");
  await menu(page).getByRole("radio", { name: "Left out" }).check();
  await expect(count(page)).toHaveText("309 of 310");
});

test("each_row_keeps_its_mark_beside_its_question_and_inside_its_card", async ({ page }) => {
  await openAnatomy(page);
  for (const size of ["", "200%"]) {
    await setTextSize(page, size);
    for (const key of ["order", "known"]) {
      await sortBy(page, key);
      const row = top(page).locator("[data-card-list] [data-card]").first();
      await expect(row).toBeVisible();
      const off = await row.evaluate((el) => {
        const box = (e: Element | null | undefined) => (e as Element).getBoundingClientRect();
        const [card, mark, text] = [box(el), box(el.querySelector("svg")), box(el.querySelector("[data-front]")?.parentElement)];
        return { level: Math.abs((mark.top + mark.bottom) / 2 - (text.top + text.bottom) / 2), above: card.top - text.top, below: text.bottom - card.bottom, beside: text.left - mark.right };
      });
      expect(off.level, `${size} ${key}`).toBeLessThan(2);
      expect(off.above).toBeLessThanOrEqual(0);
      expect(off.below).toBeLessThanOrEqual(0);
      expect(off.beside).toBeGreaterThan(0);
    }
  }
});

test("the_filter_and_sort_fit_one_line_and_the_menu_the_screen", async ({ page }) => {
  await openAnatomy(page);
  await top(page).locator("[data-popover=filter]").click();
  await menu(page).getByRole("checkbox", { name: "Mastered" }).uncheck();
  const at = await menu(page).evaluate((e) => ({ left: e.getBoundingClientRect().left, right: e.getBoundingClientRect().right }));
  expect(at.left).toBeGreaterThanOrEqual(0);
  expect(at.right).toBeLessThanOrEqual(page.viewportSize()?.width ?? 0);
  // A press elsewhere closes it.
  await top(page).getByRole("heading", { name: "Cards", exact: true }).click();
  await expect(menu(page)).toHaveCount(0);
  await sortBy(page, "due");
  const tops = await top(page).locator("[data-list-tools] > *:visible").evaluateAll((els) => els.filter((e) => e.getBoundingClientRect().width > 0).map((e) => Math.round(e.getBoundingClientRect().top)));
  expect(new Set(tops).size).toBe(1);
});
