// SPDX-License-Identifier: AGPL-3.0-or-later
// Home over made-up libraries (`?library=` picks one): the ready bar,
// ruled collections, deck stacks, and making decks.
import { expect, test, type Locator, type Page } from "@playwright/test";

const BREAKPOINT = 760;
const top = (page: Page) => page.locator("[data-page][data-top]");

function home(page: Page): Locator {
  return page.locator("[data-page=home]");
}

function wide(page: Page): boolean {
  return (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
}

/** The deck named exactly `name`, or whose name matches it. */
function deck(page: Page, name: string | RegExp): Locator {
  const named = typeof name === "string" ? new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`) : name;
  return home(page).locator("[data-deck]").filter({ has: page.locator("[data-name]", { hasText: named }) });
}

/** The sheets under a deck: beside its card, in the same item. */
function sheets(page: Page, name: string): Locator {
  return deck(page, name).locator("xpath=../..").locator("[data-sheet]");
}

async function numbers(items: Locator, attribute: string): Promise<number[]> {
  return items.evaluateAll((els, a) => els.map((el) => Number(el.getAttribute(a))), attribute);
}

async function openNew(page: Page, which: "New deck" | "New collection"): Promise<Locator> {
  await home(page).getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: which }).click();
  const dialog = page.getByRole("dialog", { name: which });
  await expect(dialog).toBeVisible();
  return dialog;
}

test("home_carries_no_date", async ({ page }) => {
  // Decision 165: the device already shows it.
  await page.goto("/");
  await expect(home(page).locator("[data-ready-day]")).toBeVisible();
  await expect(home(page).locator("[data-date-stamp]")).toHaveCount(0);
});

test("the_ready_bar_counts_what_is_due", async ({ page }) => {
  for (const url of ["/", "/?library=stacks"]) {
    await page.goto(url);
    const items = home(page).locator("[data-deck]");
    await expect(items.first()).toBeVisible();
    // Every card due, then new cards up to what the library may still begin
    // today (decision 47); the time is for every prompt, as a reversed card
    // is asked both ways.
    const ready = await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: { decks(day: { zone: string; now: number }): Promise<{ decks: { due: number; dueCards: number; startedCards: number; newTaken: number }[] }> } }).kataFake;
      const decks = (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks;
      // Each deck's share of the day's new-card slots, oldest cards first.
      const fresh = decks.reduce((sum, d) => sum + d.startedCards + d.newTaken, 0);
      return {
        cards: decks.reduce((sum, d) => sum + d.dueCards, 0) + fresh,
        prompts: decks.reduce((sum, d) => sum + d.due, 0) + fresh,
      };
    });
    const due = await numbers(items, "data-due");
    expect(due.reduce((a, b) => a + b, 0)).toBeGreaterThan(0);
    const total = ready.cards;
    const minutes = String(Math.max(1, Math.round(ready.prompts / 3)));
    const bar = home(page).locator("[data-ready]");
    await expect(bar.locator("[data-ready-day]")).toHaveAttribute("data-cards", String(total));
    await expect(bar.locator("[data-ready-time]")).toHaveText(`${minutes} min`);
    await expect(bar).toHaveAttribute("aria-label", new RegExp(`^${total.toLocaleString("en-AU")} to do today: .*, about ${minutes} min, `));
    await expect(bar.locator("[data-review-open]")).toHaveText("Review all");
  }
});

test("nothing_due_says_so", async ({ page }) => {
  await page.goto("/?library=resting");
  const bar = home(page).locator("[data-ready]");
  await expect(bar).toContainText("Nothing due");
  const mastered = (await numbers(home(page).locator("[data-deck]"), "data-mastered")).reduce((a, b) => a + b, 0);
  await expect(bar).toContainText("Your decks are resting.");
  // The library's bar stays, so the decks' bars keep their key (decision 169).
  await expect(bar.locator("[data-library-progress] [data-part=mastered] b")).toHaveText(mastered.toLocaleString("en-AU"));
  await expect(bar.locator("[data-review-open]")).toHaveCount(0);
  await expect(deck(page, "Spanish verbs")).toHaveAccessibleName(/^Spanish verbs, resting, .*60 of 60 mastered/);
  await expect(deck(page, "Rust")).toContainText("No cards yet");
});

test("an_empty_library_says_how_to_start", async ({ page }) => {
  await page.goto("/?library=empty");
  const bar = home(page).locator("[data-ready]");
  await expect(bar).toContainText("No decks yet. Add one to start.");
  await bar.getByRole("button", { name: "New", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "New deck" })).toBeVisible();
});

test("collections_are_ruled_and_ordered", async ({ page }) => {
  await page.goto("/?library=resting");
  const sections = home(page).locator("[data-collection-section]");
  await expect(home(page).getByRole("heading", { level: 2, name: "Collections" })).toBeVisible();
  await expect(sections.locator("h3")).toHaveText(["Languages", "Medicine", "Music", "Programming", "Not in a collection"]);
  await expect(sections.locator("[data-section-status]")).toHaveText([/^\d decks?, nothing due$/, /^\d decks?, nothing due$/, "Empty", /^\d decks?, nothing due$/, /^\d decks?, nothing due$/]);
  for (const section of await sections.all()) {
    const rule = await section.locator("[data-section-head]").evaluate((el) => getComputedStyle(el).boxShadow);
    expect(rule).not.toBe("none");
  }
  const lefts = new Set(await sections.evaluateAll((els) => els.map((el) => Math.round(el.getBoundingClientRect().left))));
  expect(lefts.size).toBe(wide(page) ? 3 : 1);
});

test("a_collection_has_a_folder_and_its_name_opens_its_page", async ({ page }) => {
  await page.goto("/");
  const medicine = home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) });
  await expect(medicine.locator("[data-section-head] [data-folder]")).toBeVisible();
  await expect(medicine.locator("[data-section-status]")).toHaveText(/^3 decks, \d+ due$/);
  await medicine.getByRole("button", { name: "Medicine", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Medicine");
  await top(page).getByRole("button", { name: "Back to Home" }).click();
  await expect(medicine.getByRole("button", { name: "Medicine", exact: true })).toBeFocused();
  // Decks outside every collection are no collection, so they have no folder.
  const loose = home(page).locator("[data-collection-section]").last();
  await expect(loose.locator("h3")).toHaveText("Not in a collection");
  await expect(loose.locator("[data-folder]")).toHaveCount(0);
});

for (const layout of ["stacks", "table"] as const) {
  test(`a_collection_starts_open_folds_away_and_stays_folded_in_${layout}`, async ({ page }) => {
    await page.goto("/");
    await home(page).locator(`[data-layout=${layout}]`).click();
    const medicine = home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) });
    const fold = medicine.locator("[data-fold]");
    await expect(fold).toHaveAttribute("aria-expanded", "true");
    await expect(medicine.locator("[data-deck]")).toHaveCount(3);
    await fold.click();
    await expect(fold).toHaveAttribute("aria-expanded", "false");
    await expect(medicine.locator("[data-deck]")).toHaveCount(0);
    // Folded, it still says what is in it.
    await expect(medicine.locator("[data-section-status]")).toHaveText(/^3 decks, \d+ due$/);
    await page.reload();
    await expect(fold).toHaveAttribute("aria-expanded", "false");
    await fold.click();
    await expect(medicine.locator("[data-deck]")).toHaveCount(3);
  });
}

test("a_deck_put_in_a_folded_collection_from_its_settings_is_shown_there", async ({ page }) => {
  await page.goto("/");
  const medicine = home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) });
  await medicine.locator("[data-fold]").click();
  await deck(page, "German").click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await top(page).getByRole("radio", { name: "Medicine" }).check();
  await expect.poll(() => page.evaluate(() => localStorage.getItem("kata.home.folded"))).toBeNull();
  await page.locator("[data-place=home]").first().click();
  await expect(medicine.locator("[data-deck]")).toHaveCount(4);
});

/** Folds Medicine and Languages, then moves German to Medicine from its settings, that move held until `letGo`. */
async function movingToMedicine(page: Page, others: "land" | "fail"): Promise<(name: string) => Locator> {
  await page.goto("/");
  const section = (name: string) => home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: name }) });
  for (const name of ["Medicine", "Languages"]) await section(name).locator("[data-fold]").click();
  await page.evaluate((fail) => {
    const w = window as unknown as { moves: number; letGo: () => void; kataFake: { moveDecks(...args: unknown[]): Promise<void> } };
    const move = w.kataFake.moveDecks.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.moves = 0;
    w.kataFake.moveDecks = async (...args) => {
      w.moves += 1;
      if (w.moves > 1 && fail) throw new Error("locked");
      await held;
      return move(...args);
    };
  }, others === "fail");
  await deck(page, "German").click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await top(page).getByRole("radio", { name: "Medicine" }).check();
  await expect.poll(() => moves(page)).toBe(1);
  return section;
}

const moves = (page: Page) => page.evaluate(() => (window as unknown as { moves: number }).moves);
const letGo = (page: Page) => page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());

test("only_the_collection_a_deck_ends_in_is_opened", async ({ page }) => {
  const section = await movingToMedicine(page, "land");
  // Another choice is made while the first is still being saved.
  await top(page).getByRole("radio", { name: "Languages" }).check();
  await letGo(page);
  await expect.poll(() => moves(page)).toBe(2);
  await page.locator("[data-place=home]").first().click();
  await expect(section("Languages").locator("[data-deck]", { hasText: "German" })).toHaveCount(1);
  await expect(section("Medicine").locator("[data-deck]")).toHaveCount(0);
});

test("a_deck_whose_next_move_fails_is_shown_where_it_is", async ({ page }) => {
  const section = await movingToMedicine(page, "fail");
  await top(page).getByRole("radio", { name: "Languages" }).check();
  await letGo(page);
  await expect(top(page).getByText("Kata couldn't move the deck. Try again.")).toBeVisible();
  await page.locator("[data-place=home]").first().click();
  await expect(section("Medicine").locator("[data-deck]", { hasText: "German" })).toHaveCount(1);
  await expect(section("Languages").locator("[data-deck]")).toHaveCount(0);
});

test("a_deck_put_back_to_its_first_choice_is_shown_there", async ({ page }) => {
  const section = await movingToMedicine(page, "land");
  await top(page).getByRole("radio", { name: "Languages" }).check();
  await top(page).getByRole("radio", { name: "Medicine" }).check();
  await letGo(page);
  await expect.poll(() => moves(page)).toBe(2);
  await page.locator("[data-place=home]").first().click();
  await expect(section("Medicine").locator("[data-deck]", { hasText: "German" })).toHaveCount(1);
});

test("collections_sit_level_with_the_sort_bar", async ({ page }) => {
  await page.goto("/");
  const sortKey = home(page).locator("[data-sort-key]");
  await expect(sortKey).toBeVisible();
  // Both in one frame: the page may still move as it loads.
  const [heading, sort] = await home(page).getByRole("heading", { level: 2, name: "Collections" }).evaluate((el, other) => [el.getBoundingClientRect().toJSON() as DOMRect, (other as Element).getBoundingClientRect().toJSON() as DOMRect] as const, await sortKey.elementHandle());
  const apart = Math.abs(heading.y + heading.height / 2 - (sort.y + sort.height / 2));
  if (wide(page)) expect(apart).toBeLessThanOrEqual(1);
  else expect(sort.y).toBeGreaterThan(heading.y + heading.height);
});

test("a_library_with_no_collections_heads_its_decks_plainly", async ({ page }) => {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    const { kataFake } = window as unknown as { kataFake: { createDeck(name: string, collection: null): Promise<unknown>; collections(): Promise<{ id: string }[]>; deleteCollection(id: string, keepDecks: boolean): Promise<unknown> } };
    for (const { id } of await kataFake.collections()) kataFake.deleteCollection(id, true);
    await kataFake.createDeck("Loose", null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(home(page).getByRole("heading", { level: 2 }).filter({ hasText: /^Decks$/ })).toBeVisible();
  await expect(home(page).locator("[data-section-head]")).toHaveCount(0);
  await expect(home(page).locator("[data-collection-section] [data-deck]").first()).toBeVisible();
});

test("a_stack_grows_with_what_is_due", async ({ page }) => {
  await page.goto("/?library=stacks");
  for (const [name, count] of [["One due", 1], ["Five due", 2], ["Nine due", 3], ["Forty due", 4]] as const) {
    await expect(sheets(page, name), name).toHaveCount(count);
  }
  await expect(sheets(page, "None due")).toHaveCount(0);
  // How far the sheets reach below the deck: a thicker stack for more due.
  const reach = (name: string) =>
    deck(page, name).evaluate((el) => Math.max(...[...(el.parentElement?.parentElement?.querySelectorAll("[data-sheet]") ?? [])].map((s) => s.getBoundingClientRect().bottom)) - el.getBoundingClientRect().bottom);
  expect(await reach("Forty due")).toBeGreaterThan(await reach("One due"));
});

test("stacks_are_the_same_each_launch", async ({ page }) => {
  await page.goto("/");
  const sheets = home(page).locator("[data-sheet]");
  await expect(sheets.first()).toBeAttached();
  const transforms = () => sheets.evaluateAll((els) => els.map((el) => getComputedStyle(el).transform));
  const first = await transforms();
  expect(new Set(first).size).toBeGreaterThan(3);
  await page.reload();
  await expect(sheets.first()).toBeAttached();
  expect(await transforms()).toEqual(first);
});

test("done_today_shows_a_tick", async ({ page }) => {
  await page.goto("/?library=resting");
  const done = deck(page, "Anatomy");
  await expect(done.locator("[data-tick]")).toBeVisible();
  await expect(done).toHaveAccessibleName(/^Anatomy, done today/);
  // Resting: a faint, empty ring, no tick (decision 129).
  const resting = deck(page, "Spanish verbs");
  await expect(resting.locator("[data-tick]")).toHaveCount(0);
  await expect(resting.locator("[data-left]")).toHaveText("0");
  await expect(resting).toHaveAccessibleName(/, resting/);
});

test("a_deck_with_cards_left_for_today_is_not_done_today", async ({ page }) => {
  await page.goto("/?library=resting");
  const done = deck(page, "Anatomy");
  await expect(done.locator("[data-tick]")).toBeVisible();
  // A new card still to learn today: the deck isn't done, whatever was reviewed.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    fake.addCard(fake.deckNamed("Anatomy"), "basic", "A new question", "Its answer");
    window.dispatchEvent(new Event("focus"));
  });
  await expect(done.locator("[data-tick]")).toHaveCount(0);
  await expect(done).not.toHaveAccessibleName(/^Anatomy, done today/);
});

test("a_new_deck_appears_in_its_collection", async ({ page }) => {
  await page.goto("/?library=resting");
  let dialog = await openNew(page, "New collection");
  await dialog.getByLabel("Name").fill("  Year 12 chemistry ");
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toBeHidden();
  await expect(home(page).locator("[data-collection-section] h3", { hasText: "Year 12 chemistry" })).toBeVisible();

  dialog = await openNew(page, "New deck");
  await dialog.getByLabel("Name").fill("Organic reactions");
  await dialog.getByRole("radio", { name: "Year 12 chemistry" }).check();
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toBeHidden();
  const section = home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Year 12 chemistry" }) });
  await expect(section.locator("[data-deck] [data-name]")).toHaveText(["Organic reactions"]);
  await expect(section.locator("[data-section-status]")).toHaveText("1 deck, nothing due");
  await expect(deck(page, "Organic reactions")).toContainText("No cards yet");
});

test("a_bad_name_is_refused_in_one_line", async ({ page }) => {
  await page.goto("/");
  const dialog = await openNew(page, "New deck");
  const before = await home(page).locator("[data-deck]").count();
  for (const [typed, line] of [
    ["   ", "Give it a name."],
    ["x".repeat(121), "Keep the name to 120 characters or fewer."],
  ] as const) {
    await dialog.getByLabel("Name").fill(typed);
    await dialog.getByRole("button", { name: "Create" }).click();
    const alert = dialog.getByRole("alert");
    await expect(alert).toHaveText(line);
    const lines = await alert.evaluate((el) => Math.round(el.getBoundingClientRect().height / parseFloat(getComputedStyle(el).lineHeight)));
    expect(lines).toBe(1);
    await expect(dialog).toBeVisible();
    await expect(dialog.getByLabel("Name")).toHaveAttribute("aria-invalid", "true");
  }
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toBeHidden();
  await expect(home(page).locator("[data-deck]")).toHaveCount(before);
});

test("long_and_right_to_left_names_fit", async ({ page }) => {
  await page.goto("/?library=names");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  for (const scale of ["100%", "200%"]) {
    await page.evaluate((s) => {
      document.documentElement.style.fontSize = s;
    }, scale);
    const width = page.viewportSize()?.width ?? 0;
    const page_ = home(page);
    const overflow = await page_.evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(overflow, scale).toBeLessThanOrEqual(0);
    for (const item of await page_.locator("[data-deck]").all()) {
      const box = await item.boundingBox();
      expect((box?.x ?? 0) + (box?.width ?? 0), scale).toBeLessThanOrEqual(width);
    }
  }
  const rtl = deck(page, /^עברית/);
  await expect(rtl.locator("[data-name]")).toHaveAttribute("dir", "auto");
});

test("a_create_saved_but_not_yet_shown_is_never_made_twice_and_says_the_library_is_unread", async ({ page }) => {
  await page.goto("/?library=resting");
  const dialog = await openNew(page, "New deck");
  await dialog.getByLabel("Name").fill("Saved once");
  // The deck is saved, but reading the library afterwards fails.
  await page.evaluate(() => {
    type Read = (...args: unknown[]) => Promise<unknown>;
    const w = window as unknown as { kataFake: { decks: Read }; kataMend: () => void };
    const decks = w.kataFake.decks.bind(w.kataFake);
    w.kataFake.decks = () => Promise.reject(new Error("unreadable"));
    w.kataMend = () => {
      w.kataFake.decks = decks;
    };
  });
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toBeHidden();
  const unread = page.locator("[data-library-unread]");
  await expect(unread.getByRole("alert")).toHaveText("Kata couldn't read your library.");
  // The line covers none of the page, scrolled to its end, once the page has made room for it as measured.
  const end = () =>
    page.locator("[data-top]").evaluate((section) => {
      section.scrollTop = section.scrollHeight;
      const last = [...section.querySelectorAll("*")].reduce((low, e) => Math.max(low, e.getBoundingClientRect().bottom), 0);
      return last;
    });
  const box = await unread.boundingBox();
  await expect.poll(end).toBeLessThanOrEqual(box?.y ?? 0);
  // Tried again and failed again: said again, as a new alert.
  await unread.getByRole("alert").evaluate((alert) => alert.setAttribute("data-seen", ""));
  await unread.getByRole("button", { name: "Try again" }).click();
  await expect(unread.locator("[role=alert]:not([data-seen])")).toHaveCount(1);
  await page.evaluate(() => {
    (window as unknown as { kataMend: () => void }).kataMend();
  });
  await unread.getByRole("button", { name: "Try again" }).focus();
  await page.keyboard.press("Enter");
  await expect(unread).toHaveCount(0);
  await expect(deck(page, "Saved once")).toHaveCount(1);
  // Focus goes to the page's title, not lost with the button.
  await expect(page.locator("[data-top] h1")).toBeFocused();
});

test("the_new_menu_closes_when_focus_leaves_it_and_its_button", async ({ page }) => {
  await page.goto("/");
  await home(page).getByRole("button", { name: "New", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "New deck" })).toBeFocused();
  // Back to the button keeps it open; on past the button closes it.
  await page.keyboard.press("Shift+Tab");
  await expect(home(page).getByRole("button", { name: "New", exact: true })).toBeFocused();
  await expect(page.getByRole("menu")).toBeVisible();
  await page.keyboard.press("Shift+Tab");
  await expect(page.getByRole("menu")).toBeHidden();
});

test("clicking_new_again_closes_the_menu_and_keeps_focus_on_it", async ({ page }) => {
  await page.goto("/");
  const button = home(page).getByRole("button", { name: "New", exact: true });
  await button.click();
  await expect(page.getByRole("menu")).toBeVisible();
  await button.click();
  await expect(page.getByRole("menu")).toBeHidden();
  await expect(button).toBeFocused();
  await expect(button).toHaveAttribute("aria-expanded", "false");
});

test("a_chosen_collection_deleted_elsewhere_says_so_when_read", async ({ page }) => {
  await page.goto("/");
  const dialog = await openNew(page, "New deck");
  await dialog.getByRole("radio", { name: "Programming" }).check();
  // A name refused first; the collection's message then takes its place.
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog.getByLabel("Name")).toHaveAttribute("aria-invalid", "true");
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { collections(): Promise<{ id: string; name: string }[]>; deleteCollection(id: string, keepDecks: boolean): Promise<unknown> } }).kataFake;
    const programming = (await fake.collections()).find((c) => c.name === "Programming");
    fake.deleteCollection(programming?.id ?? "", true);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(dialog.getByRole("radio", { name: "Programming" })).toHaveCount(0);
  // The choice falls back, and says why.
  await expect(dialog.getByRole("radio", { name: "No collection" })).toBeChecked();
  await expect(dialog.getByRole("alert")).toHaveText("That collection has been deleted, perhaps on another device.");
  // It's about the collection, not the name typed.
  await expect(dialog.getByLabel("Name")).not.toHaveAttribute("aria-invalid", "true");
  // Picking another answers it.
  await dialog.getByRole("radio", { name: "Medicine" }).check();
  await expect(dialog.getByRole("alert")).toHaveCount(0);
});

test("a_new_deck_into_a_collection_deleted_elsewhere_says_so", async ({ page }) => {
  await page.goto("/");
  const dialog = await openNew(page, "New deck");
  await dialog.getByLabel("Name").fill("Kanji");
  await dialog.getByRole("radio", { name: "Programming" }).check();
  // Deleted on another device, and not yet read here.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { collections(): Promise<{ id: string; name: string }[]>; deleteCollection(id: string, keepDecks: boolean): Promise<unknown> } }).kataFake;
    const programming = (await fake.collections()).find((c) => c.name === "Programming");
    fake.deleteCollection(programming?.id ?? "", true);
  });
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("That collection has been deleted, perhaps on another device.");
  await expect(dialog.getByRole("radio", { name: "Programming" })).toHaveCount(0);
  await expect(dialog.getByRole("radio", { name: "No collection" })).toBeChecked();
  await dialog.getByRole("button", { name: "Create" }).click();
  await expect(dialog).toBeHidden();
});


interface WorkloadFake {
  setSetting(name: string, value: string): Promise<void>;
  setDeckCourse(deck: string, change: { nice?: boolean }): Promise<void>;
  decks(day: { zone: string; now: number }): Promise<{ decks: { id: string }[] }>;
}

interface Change {
  dailyMinutes?: number;
  /** Mark the first deck nice to learn. */
  niceFirst?: boolean;
  /** A holiday, in days from today: 0 is today. */
  holiday?: [number, number];
}

/** Change the made-up library as another window would, then come back to Home. */
async function elsewhere(page: Page, change: Change): Promise<void> {
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async (change) => {
    const fake = (window as unknown as { kataFake: WorkloadFake }).kataFake;
    const local = (days: number) => {
      const d = new Date();
      d.setDate(d.getDate() + days);
      return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
    };
    if (change.dailyMinutes !== undefined) await fake.setSetting("daily_minutes", String(change.dailyMinutes));
    if (change.niceFirst) {
      const [first] = (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks;
      await fake.setDeckCourse(first?.id ?? "", { nice: true });
    }
    if (change.holiday) {
      await fake.setSetting("holidays", JSON.stringify([{ from: local(change.holiday[0]), to: local(change.holiday[1]) }]));
    }
    window.dispatchEvent(new Event("focus"));
  }, change);
}

test("with_a_daily_time_the_ready_bar_says_about_how_long_and_what_waits", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-ready-time]")).toHaveText(/^\d+ min$/);
  await expect(home(page).locator("[data-ready-day]")).not.toHaveAttribute("data-limited");
  await elsewhere(page, { dailyMinutes: 5, niceFirst: true });
  await expect(home(page).locator("[data-ready-day]")).toHaveAttribute("data-limited", "true");
  await expect(home(page).locator("[data-ready-time]")).toHaveText(/^[1-5] min$/);
  await expect(home(page).locator("[data-catching-up-line]")).toHaveText(/^Catching up on what's waiting: about \d+ days? at 5 minutes$/);
  await expect(home(page).locator("[data-nice-waiting]")).toHaveText(/^\d+ nice-to-learn cards? (is|are) waiting$/);
});

test("the_catching_up_line_comes_after_the_counts_and_nothing_moves", async ({ page }) => {
  await page.goto("/");
  await page.waitForFunction(() => "kataFake" in window);
  // Hold the catching-up read back until let go, as a slow estimate would be.
  await page.evaluate(() => {
    const held = window as unknown as { kataFake: { catchingUp(day: unknown): Promise<number | null> }; kataLetGo?: () => void };
    const fake = held.kataFake;
    const read = fake.catchingUp.bind(fake);
    fake.catchingUp = (day) =>
      new Promise((done) => {
        held.kataLetGo = () => {
          done(read(day));
        };
      });
  });
  await elsewhere(page, { dailyMinutes: 5, niceFirst: true });
  const nice = home(page).locator("[data-nice-waiting]");
  await expect(nice).toBeVisible();
  await page.waitForFunction(() => "kataLetGo" in window);
  const line = home(page).locator("[data-catching-up-line]");
  // The page's own fonts are in: words that wrapped without them no longer do.
  await page.evaluate(() => document.fonts.ready);
  // The counts are shown and the line isn't yet.
  expect((await line.allTextContents()).join("")).toBe("");
  const first = home(page).locator("[data-deck]").first();
  const before = [await nice.boundingBox(), await first.boundingBox()];
  await page.evaluate(() => {
    (window as unknown as { kataLetGo: () => void }).kataLetGo();
  });
  await expect(line).toHaveText(/^Catching up on what's waiting: about \d+ days? at 5 minutes$/);
  expect([await nice.boundingBox(), await first.boundingBox()]).toEqual(before);
});

test("a_holiday_says_until_when_and_asks_nothing", async ({ page }) => {
  await page.goto("/");
  await elsewhere(page, { holiday: [0, 3] });
  await expect(home(page).locator("[data-holiday]")).toContainText(/^On holiday until (Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday)/);
  await expect(home(page).locator("[data-review-open]")).toHaveCount(0);
  await expect(home(page).locator("[data-catching-up]")).toHaveCount(0);
});

test("before_a_holiday_cards_can_be_studied_early", async ({ page }) => {
  await page.goto("/");
  await elsewhere(page, { holiday: [1, 14] });
  const early = home(page).locator("[data-catching-up]");
  await expect(early).toContainText(/\d+ cards? falls? due while you're away\./);
  await early.getByRole("button", { name: "Study early" }).click();
  await expect(page.locator("[data-review] [data-review-card]")).toBeVisible();
});

/**
 * A device that can't tell its zone (until a test names one in `kataZone`),
 * and a library whose opening set kept writes aside: two notices at once.
 */
async function twoNotices(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const resolved = Intl.DateTimeFormat.prototype.resolvedOptions;
    const w = window as unknown as { kataZone?: string };
    Intl.DateTimeFormat.prototype.resolvedOptions = function (this: Intl.DateTimeFormat) {
      return { ...resolved.call(this), timeZone: w.kataZone ?? "Etc/Unknown" };
    };
    const define = Object.defineProperty;
    Object.defineProperty = function <T>(target: T, key: PropertyKey, attributes: PropertyDescriptor & ThisType<unknown>): T {
      if (key === "kataFake") {
        (attributes.value as { openingNotices: () => Promise<unknown[]> }).openingNotices = () =>
          Promise.resolve([{ kind: "setAside", file: "unsaved-writes.unreadable-1.json" }]);
      }
      return define(target, key, attributes);
    } as typeof Object.defineProperty;
  });
}

test("the_zone_notice_and_the_opening_notice_stack_so_neither_hides_the_other", async ({ page }) => {
  await twoNotices(page);
  await page.goto("/");
  const zone = page.locator("[data-zone-notice]");
  const opening = page.locator("[data-opening-notice]");
  await expect(zone).toContainText("can't tell");
  await expect(opening).toContainText("set them aside");
  // Each one's button is the thing under its own centre, so neither covers the other.
  for (const notice of [zone, opening]) {
    const button = notice.getByRole("button", { name: "OK" });
    await expect(button).toBeVisible();
    const onTop = await button.evaluate((b) => {
      const r = b.getBoundingClientRect();
      return b.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
    });
    expect(onTop).toBe(true);
  }
  const [a, b] = [await zone.boundingBox(), await opening.boundingBox()];
  if (a === null || b === null) throw new Error("no box");
  expect(a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
});

/** How far the lowest words or controls on the top page, scrolled to its end, reach below the top of the notices: clear at 0 or less. */
async function underNotices(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const top = document.querySelector<HTMLElement>("[data-page][data-top]");
    if (!top) throw new Error("no page");
    // Long lists draw the rows near the screen once scrolled: scroll to the end
    // until the page stops growing and its rows stop changing.
    let was = "";
    for (let i = 0; i < 50; i += 1) {
      top.scrollTop = top.scrollHeight;
      await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 50)));
      const now = `${String(top.scrollHeight)}/${String(top.scrollTop)}/${String(top.querySelectorAll("*").length)}`;
      if (now === was) break;
      was = now;
    }
    const notices = [...document.querySelectorAll("[data-zone-notice], [data-opening-notice]")].map((n) => n.getBoundingClientRect().top);
    const lowest = [...top.querySelectorAll("button, a, input, li, p, h2")]
      .map((el) => el.getBoundingClientRect())
      .filter((r) => r.width > 0 && r.height > 0)
      .map((r) => r.bottom);
    if (notices.length === 0 || lowest.length === 0) throw new Error("nothing to measure");
    return Math.max(...lowest) - Math.min(...notices);
  });
}

test("a_long_page_scrolls_its_end_clear_of_both_notices", async ({ page }) => {
  await twoNotices(page);
  await page.goto("/");
  await expect(page.locator("[data-zone-notice]")).toBeVisible();
  await expect(page.locator("[data-opening-notice]")).toBeVisible();
  expect(await underNotices(page)).toBeLessThanOrEqual(0);
  // A deck's page, its card rows at the end.
  await home(page).locator("[data-deck]").first().click();
  await expect(page.locator("[data-page=deck][data-top]")).toBeVisible();
  await expect(page.locator("[data-page=deck][data-top] [data-card-list] [data-card]").first()).toBeVisible();
  expect(await underNotices(page)).toBeLessThanOrEqual(0);
});

test("the_zone_notice_put_away_stays_away_for_that_zone_until_the_zone_changes", async ({ page }) => {
  await twoNotices(page);
  await page.goto("/");
  const notice = page.locator("[data-zone-notice]");
  await notice.getByRole("button", { name: "OK" }).click();
  await expect(notice).toHaveCount(0);
  // The next launch, still in the same zone: put away still.
  await page.reload();
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await expect(page.locator("[data-opening-notice]")).toBeVisible();
  await expect(notice).toHaveCount(0);
  // A zone the core knows, then back: the notice is said again.
  await page.evaluate(() => {
    (window as unknown as { kataZone: string }).kataZone = "Australia/Sydney";
    window.dispatchEvent(new Event("focus"));
  });
  await expect.poll(() => page.evaluate(() => localStorage.getItem("kata.zone-notice-put-away"))).toBeNull();
  await page.evaluate(() => {
    (window as unknown as { kataZone: string }).kataZone = "Etc/Unknown";
    window.dispatchEvent(new Event("focus"));
  });
  await expect(notice).toBeVisible();
});

test("opening's notices, however many, leave the page and their OK in view", async ({ page }) => {
  await page.goto("/?library=kept-aside");
  const notice = page.locator("[data-opening-notice]");
  await expect(notice.locator("p")).toHaveCount(24);
  const height = page.viewportSize()?.height ?? 0;
  const box = await notice.boundingBox();
  // About half the screen at most; the rest is read by scrolling the words.
  expect(box?.height ?? Infinity).toBeLessThanOrEqual(height * 0.5 + 1);
  expect(box?.y ?? -1).toBeGreaterThanOrEqual(0);
  const ok = notice.getByRole("button", { name: "OK" });
  await expect(ok).toBeInViewport();
  const words = notice.locator("p").last();
  await words.scrollIntoViewIfNeeded();
  await expect(words).toBeInViewport();
  await ok.click();
  await expect(notice).toHaveCount(0);
});

const foldedNow = (page: Page) => page.evaluate(() => localStorage.getItem("kata.home.folded"));

/** Hold each deck move until it is let go. */
const holdMoves = (page: Page) =>
  page.evaluate(() => {
    const w = window as unknown as { moves: number; letGo: () => void; kataFake: { moveDecks(...args: unknown[]): Promise<void> } };
    const move = w.kataFake.moveDecks.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.moves = 0;
    w.kataFake.moveDecks = async (...args) => {
      w.moves += 1;
      await held;
      return move(...args);
    };
  });

test("a_deck_moved_away_and_straight_back_is_shown_where_it_ends", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "a folded collection's deck is opened from the sidebar");
  await page.goto("/");
  await home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) }).locator("[data-fold]").click();
  await expect.poll(() => foldedNow(page)).not.toBeNull();
  await holdMoves(page);
  await page.locator("[data-sidebar]").getByRole("button", { name: /^Anatomy/ }).click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await top(page).getByRole("radio", { name: "Languages" }).check();
  await expect.poll(() => moves(page)).toBe(1);
  await top(page).getByRole("radio", { name: "Medicine" }).check();
  await letGo(page);
  await expect.poll(() => moves(page)).toBe(2);
  await expect.poll(() => foldedNow(page)).toBeNull();
});

for (const from of ["its settings", "Move to"] as const) {
  test(`a_deck_moved_from_${from.replace(" ", "_")}_is_shown_even_when_the_next_read_fails`, async ({ page }) => {
    await page.goto("/");
    const medicine = home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) });
    await medicine.locator("[data-fold]").click();
    await deck(page, "German").click();
    if (from === "its settings") await top(page).getByRole("button", { name: "Deck settings" }).click();
    else await top(page).locator("[data-move-deck]").click();
    const failLists = (fail: boolean) => page.evaluate((f) => (window as unknown as { kataFake: { failLists(fail: boolean): void } }).kataFake.failLists(f), fail);
    await failLists(true);
    if (from === "its settings") {
      await top(page).getByRole("radio", { name: "Medicine" }).check();
    } else {
      const dialog = page.locator("dialog[data-move-dialog]");
      await dialog.locator("[data-pick]", { hasText: /^Medicine/ }).first().click();
    }
    await expect.poll(() => foldedNow(page)).toBeNull();
    await failLists(false);
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.locator("[data-place=home]").first().click();
    await expect(medicine.locator("[data-deck]")).toHaveCount(4);
  });
}

test("a_deck_moved_back_after_a_read_that_failed_is_shown_there", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "a folded collection's deck is opened from the sidebar");
  await page.goto("/");
  await home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) }).locator("[data-fold]").click();
  await expect.poll(() => foldedNow(page)).not.toBeNull();
  await holdMoves(page);
  await letGo(page);
  await page.evaluate(() => (window as unknown as { kataFake: { failLists(fail: boolean): void } }).kataFake.failLists(true));
  await page.locator("[data-sidebar]").getByRole("button", { name: /^Anatomy/ }).click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  const choice = (name: string) => top(page).getByRole("radio", { name });
  await choice("Languages").check();
  await expect.poll(() => moves(page)).toBe(1);
  // The read after it failed, so its settings still say Medicine.
  await expect(choice("Medicine")).toBeChecked();
  // Opened again, it knows no more than the library does.
  await top(page).getByRole("button", { name: /^Back to/ }).click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await choice("Languages").check();
  await choice("Medicine").check();
  await expect.poll(() => moves(page)).toBe(2);
  await expect.poll(() => foldedNow(page)).toBeNull();
});

test("a_collection_stays_folded_when_a_choice_is_put_back_before_the_deck_moves", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "a folded collection's deck is opened from the sidebar");
  await page.goto("/");
  await home(page).locator("[data-collection-section]").filter({ has: page.locator("h3", { hasText: "Medicine" }) }).locator("[data-fold]").click();
  await expect.poll(() => foldedNow(page)).not.toBeNull();
  await holdMoves(page);
  await letGo(page);
  await page.locator("[data-sidebar]").getByRole("button", { name: /^Anatomy/ }).click();
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  // Pressed in one go, so the first is never asked for.
  await top(page).evaluate((shown) => {
    const radio = (name: string) => [...shown.querySelectorAll("label")].find((l) => l.textContent.includes(name))?.querySelector("input");
    radio("Languages")?.click();
    radio("Medicine")?.click();
  });
  await expect.poll(() => moves(page)).toBe(1);
  await page.locator("[data-place=home]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  expect(await foldedNow(page)).not.toBeNull();
});
