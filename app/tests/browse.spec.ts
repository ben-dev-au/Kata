// SPDX-License-Identifier: AGPL-3.0-or-later
// Browse over the made-up library: search as you type, the state and deck
// chips, answers that come late, and the ways in (Cmd+K, the sidebar).
import { expect, test, type Locator, type Page } from "@playwright/test";

const BREAKPOINT = 760;

type Query = { text: string; deck: string | null; states?: string[]; decks?: string[]; kinds?: string[]; tags?: string[]; forgotten?: boolean; suspended?: boolean };
type Fake = {
  browse(query: Query, after: string | null, limit: number): Promise<{ total: number | null }>;
  deckNamed(name: string): string | undefined;
  decks(day: { zone: string; now: number }): Promise<{ decks: { startedCards: number; newTaken: number }[] }>;
};

function wide(page: Page): boolean {
  return (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function field(page: Page): Locator {
  return page.locator("[data-page=browse]").getByRole("searchbox", { name: "Search cards" });
}

function heading(page: Page): Locator {
  return page.locator("[data-page=browse] [data-count-heading]");
}

/** Filter Browse to one state: every other unticked. */
async function onlyState(page: Page, state: string): Promise<void> {
  await top(page).locator("[data-popover=filter]").click();
  for (const other of ["due", "learning", "new", "mastered"].filter((s) => s !== state)) {
    await top(page).locator(`[data-popover-panel=filter] [data-tick=${other}] input`).uncheck();
  }
  await page.keyboard.press("Escape");
}

/** How many cards the core itself says match. */
async function expected(page: Page, query: Partial<Query>): Promise<number> {
  return page.evaluate(async (q) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    return (await fake.browse({ text: "", deck: null, ...q }, null, 1)).total ?? -1;
  }, query);
}

function cards(count: number): string {
  return count === 1 ? "1 card" : `${count.toLocaleString("en-AU")} cards`;
}

async function openBrowse(page: Page, url = "/"): Promise<void> {
  await page.goto(url);
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.keyboard.press("ControlOrMeta+2");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
}

test("typing_filters_as_you_go", async ({ page }) => {
  await page.clock.install();
  await openBrowse(page);
  await expect(heading(page)).toHaveText(cards(await expected(page, {})));
  // Count the searches the screen starts (first pages), not those this test asks for.
  await page.evaluate(() => {
    const w = window as unknown as { kataFake: Fake; searches: string[] };
    const real = w.kataFake.browse.bind(w.kataFake);
    w.searches = [];
    w.kataFake.browse = (query, after, limit) => {
      if (after === null && limit > 1) {
        w.searches.push(query.text);
      }
      return real(query, after, limit);
    };
  });
  // Keys 20 ms apart are one search, after the typing stops. The page's
  // clock moves 20 ms after each key, however slowly the keys arrive.
  await page.clock.pauseAt(Date.now() + 60_000);
  for (const key of "mitochondria") {
    await field(page).press(key);
    await page.clock.runFor(20);
  }
  await page.clock.runFor(1_000);
  const one = await expected(page, { text: "mitochondria" });
  expect(one).toBeGreaterThan(0);
  await expect(heading(page)).toHaveText(cards(one));
  expect(await page.evaluate(() => (window as unknown as { searches: string[] }).searches)).toEqual(["mitochondria"]);
  await page.clock.resume();
  await expect(top(page).locator("[data-collection]")).toHaveCount(0);
  await field(page).pressSequentially(" anatomy");
  const two = await expected(page, { text: "mitochondria anatomy" });
  expect(two).toBeGreaterThan(0);
  expect(two).toBeLessThan(one);
  await expect(heading(page)).toHaveText(cards(two));
  const row = top(page).locator("[data-card-list] [data-card]").first();
  await expect(row).toBeVisible();
  await expect(row.locator("[data-front]")).not.toBeEmpty();
  await expect(row.locator("[data-row-deck]")).not.toBeEmpty();
  // Cleared, the collections come back.
  await field(page).fill("");
  await expect(top(page).locator("[data-collection]").first()).toBeVisible();
});

test("ticks_leave_out_what_is_unticked", async ({ page }) => {
  await openBrowse(page);
  await top(page).locator("[data-popover=filter]").click();
  const menu = top(page).locator("[data-popover-panel=filter]");
  await expect(menu.getByRole("checkbox")).toHaveCount(4);
  await menu.getByRole("checkbox", { name: "Mastered" }).uncheck();
  const rest = await expected(page, { states: ["due", "learning", "new"] });
  expect(rest).toBeLessThan(await expected(page, {}));
  await expect(heading(page)).toHaveText(cards(rest));
  await expect(menu.locator("[data-filter=states] [data-filter-setting]")).toHaveText("All but mastered");
  // Each other line opens in its place.
  await menu.getByRole("button", { name: "Type of card" }).click();
  await menu.getByRole("checkbox", { name: "Cloze" }).uncheck();
  const both = await expected(page, { states: ["due", "learning", "new"], kinds: ["basic", "reversed", "typed", "multiple_choice"] });
  await expect(heading(page)).toHaveText(cards(both));
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(top(page).locator("[data-popover=filter]")).toBeFocused();
  await expect(top(page).locator("[data-popover-count]")).toHaveText("2");
  // What is filtered stays in view; a cross takes one away, Clear the rest.
  await expect(top(page).locator("[data-filter-chip]")).toHaveText(["All but mastered", "All but cloze"]);
  await top(page).locator("[data-filter-chip=states]").click();
  await expect(heading(page)).toHaveText(cards(await expected(page, { kinds: ["basic", "reversed", "typed", "multiple_choice"] })));
  await expect(top(page).locator("[data-clear-filters]")).toBeFocused();
  await top(page).locator("[data-clear-filters]").click();
  await expect(heading(page)).toHaveText(cards(await expected(page, {})));
  await expect(top(page).locator("[data-filtered]")).toHaveCount(0);
});

test("decks_tags_and_the_rest_filter_too", async ({ page }) => {
  await openBrowse(page);
  await top(page).locator("[data-popover=filter]").click();
  const menu = top(page).locator("[data-popover-panel=filter]");
  const id = await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.deckNamed("Anatomy") ?? "");
  await menu.getByRole("button", { name: "Deck" }).click();
  await menu.getByRole("checkbox", { name: "Anatomy" }).check();
  await expect(heading(page)).toHaveText(cards(await expected(page, { decks: [id] })));
  await menu.getByRole("checkbox", { name: "Anatomy" }).uncheck();
  await menu.getByRole("button", { name: "Tags" }).click();
  await menu.getByRole("checkbox", { name: "tricky" }).check();
  const tricky = await expected(page, { tags: ["tricky"] });
  expect(tricky).toBeGreaterThan(0);
  await expect(heading(page)).toHaveText(cards(tricky));
  await menu.getByRole("checkbox", { name: "tricky" }).uncheck();
  await menu.getByRole("button", { name: "Often forgotten" }).click();
  await menu.getByRole("checkbox").check();
  const forgotten = await expected(page, { forgotten: true });
  expect(forgotten).toBeGreaterThan(0);
  await expect(heading(page)).toHaveText(cards(forgotten));
  await menu.getByRole("checkbox").uncheck();
  await menu.getByRole("button", { name: "Suspended" }).click();
  await menu.getByRole("radio", { name: "Only suspended cards" }).check();
  await expect(heading(page)).toHaveText("0 cards");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try another filter.");
});

test("a_stale_answer_never_replaces_a_newer_one", async ({ page }) => {
  await openBrowse(page);
  // A search for "verb" answers late; any other at once.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const real = fake.browse.bind(fake);
    fake.browse = async (query, after, limit) => {
      const answer = await real(query, after, limit);
      if (query.text === "verb") {
        await new Promise((resolve) => setTimeout(resolve, 500));
      }
      return answer;
    };
  });
  await field(page).fill("verb");
  await page.waitForTimeout(250);
  await field(page).fill("neuron");
  const neuron = await expected(page, { text: "neuron" });
  expect(neuron).not.toBe(await expected(page, { text: "verb" }));
  await expect(heading(page)).toHaveText(cards(neuron));
  await page.waitForTimeout(700);
  await expect(heading(page)).toHaveText(cards(neuron));
});

test("cmd_k_opens_search_with_focus", async ({ page }) => {
  await openBrowse(page);
  await field(page).fill("enzyme");
  await page.keyboard.press("ControlOrMeta+1");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.keyboard.press("ControlOrMeta+k");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("enzyme");
  // Already on Browse, it focuses the field again.
  await top(page).locator("[data-popover=filter]").focus();
  await page.keyboard.press("ControlOrMeta+k");
  await expect(field(page)).toBeFocused();
});

test("the_sidebar_search_carries_its_text", async ({ page }) => {
  test.skip(!wide(page), "The sidebar shows on wide screens only.");
  await page.goto("/");
  const side = page.locator("[data-sidebar]").getByRole("searchbox", { name: "Search cards" });
  await side.click();
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await expect(field(page)).toBeFocused();
  await page.keyboard.type("neuron");
  await expect(field(page)).toHaveValue("neuron");
  await expect(side).toHaveValue("neuron");
  await expect(heading(page)).toHaveText(cards(await expected(page, { text: "neuron" })));
  await page.keyboard.press("ControlOrMeta+1");
  await expect(side).toHaveValue("neuron");

  // From the keyboard: focus alone stays put; typing opens Browse.
  await side.fill("");
  await page.keyboard.press("ControlOrMeta+1");
  await side.focus();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.keyboard.type("enzyme");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await expect(field(page)).toBeFocused();
  await expect(field(page)).toHaveValue("enzyme");
});

test("no_matches_with_only_a_chip_doesnt_ask_for_fewer_words", async ({ page }) => {
  await openBrowse(page);
  // Nothing is mastered, as far as this page can tell.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const real = fake.browse.bind(fake);
    fake.browse = (query, after, limit) => real(query.states?.join() === "mastered" ? { ...query, text: "zzqqxx" } : query, after, limit);
  });
  await onlyState(page, "mastered");
  await expect(heading(page)).toHaveText("0 cards");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try another filter.");
});

test("the_no_matches_note_follows_the_search_not_the_typing", async ({ page }) => {
  await page.clock.install();
  await openBrowse(page);
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const real = fake.browse.bind(fake);
    fake.browse = (query, after, limit) => real(query.states?.join() === "mastered" ? { ...query, text: "zzqqxx" } : query, after, limit);
  });
  await onlyState(page, "mastered");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try another filter.");
  // Typed, not yet searched: the note still describes what is shown.
  await page.clock.pauseAt(Date.now() + 60_000);
  await field(page).fill("heart");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try another filter.");
  await page.clock.runFor(1_000);
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try fewer words, or clear the filter.");
});

test("an_empty_library_says_so_until_the_typing_is_searched", async ({ page }) => {
  await page.clock.install();
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.keyboard.press("ControlOrMeta+2");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards yet. Cards you add will show here.");
  await page.clock.pauseAt(Date.now() + 60_000);
  await field(page).fill("a");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards yet. Cards you add will show here.");
  await page.clock.runFor(1_000);
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try fewer words.");
});

test("no_matches_says_so", async ({ page }) => {
  await openBrowse(page);
  await field(page).fill("zzqqxx");
  await expect(top(page).locator("[data-no-matches]")).toHaveText("No cards match. Try fewer words.");
  await expect(heading(page)).toHaveText("0 cards");
  await expect(top(page).locator("[data-card-list] [data-card]")).toHaveCount(0);
});

test("fts_syntax_typed_in_the_field_is_searched_as_text", async ({ page }) => {
  await openBrowse(page);
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const typed = ['"', "*", "-", "AND", "NEAR(", "^", "&s", "::", "{{c1::", "🧠", "é", "a", "neuron OR", "x".repeat(400)];
  for (const text of typed) {
    await field(page).fill(text);
    const sent = text.slice(0, 200);
    await expect(heading(page), text).toHaveText(cards(await expected(page, { text: sent })));
    await expect(top(page).locator("[data-search-failed]")).toHaveCount(0);
  }
  expect(errors).toEqual([]);
});

test("home_and_browse_agree_on_what_is_due", async ({ page }) => {
  await page.goto("/");
  const items = page.locator("[data-page=home] [data-deck]");
  await expect(items.first()).toBeVisible();
  const due = (await items.evaluateAll((els) => els.map((el) => Number(el.getAttribute("data-due"))))).reduce((a, b) => a + b, 0);
  const listed = await expected(page, { states: ["due"] });
  expect(due).toBe(listed);
  // Review due also takes new cards, up to what may still be begun today.
  const fresh = await page.evaluate(async () => {
    const { decks } = await (window as unknown as { kataFake: Fake }).kataFake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() });
    return decks.reduce((sum, d) => sum + d.startedCards + d.newTaken, 0);
  });
  await expect(page.locator("[data-ready] [data-ready-day]")).toHaveAttribute("data-cards", String(listed + fresh));
  // A deck's own figure, and Browse filtered to it.
  await page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: /^Anatomy$/ }) }).click();
  const id = await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.deckNamed("Anatomy"));
  const inDeck = await expected(page, { states: ["due"], deck: id ?? "" });
  await expect(top(page).locator("[data-figure=due] b")).toHaveText(String(inDeck));
});
