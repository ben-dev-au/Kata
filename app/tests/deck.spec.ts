// SPDX-License-Identifier: AGPL-3.0-or-later
// A deck's page over made-up libraries: its figures, study modes, cards
// and progress; its settings; a card on its own; and a long list scrolled.
import { expect, test, type Locator, type Page } from "@playwright/test";

const BREAKPOINT = 760;

function wide(page: Page): boolean {
  return (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function exactly(name: string): RegExp {
  return new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
}

function homeDeck(page: Page, name: string): Locator {
  return page.locator("[data-page=home] [data-deck]").filter({ has: page.locator("[data-name]", { hasText: exactly(name) }) });
}

/**
 * Wait until no page is sliding. A person taps what they see; a test aims
 * where an element was, and under load a sliding page has moved on by the
 * time the click lands.
 */
async function still(page: Page): Promise<void> {
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          document.getAnimations().filter((a) => {
            const target = a.effect instanceof KeyframeEffect ? a.effect.target : null;
            return a.playState === "running" && target instanceof Element && target.matches("[data-page]");
          }).length,
      ),
    )
    .toBe(0);
}

async function openDeck(page: Page, url: string, name: string): Promise<Locator> {
  await page.goto(url);
  await homeDeck(page, name).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(name);
  await still(page);
  return top(page);
}

async function openSettings(page: Page): Promise<void> {
  await top(page).getByRole("button", { name: "Deck settings" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  await still(page);
}

const MODES = [
  ["Review due", "Review"],
  ["Typed answer", "Typed answer"],
  ["Multiple choice", "Multiple choice"],
  ["Match", "Match"],
  ["Cram", "Cram"],
] as const;

test("the_deck_shows_its_modes_cards_and_progress", async ({ page }) => {
  await page.goto("/");
  const item = homeDeck(page, "Anatomy");
  const due = Number(await item.getAttribute("data-due"));
  const mastered = Number(await item.getAttribute("data-mastered"));
  const deck = await openDeck(page, "/", "Anatomy");
  await expect(deck.locator("[data-deck-collection]")).toHaveText("Deck in Medicine");
  await expect(deck.locator("[data-figure=due]")).toContainText(String(due));
  await expect(deck.locator("[data-figure=mastered]")).toContainText(String(mastered));
  const cards = Number((await deck.locator("[data-figure=cards] b").textContent())?.replace(/,/g, ""));
  expect(cards).toBeGreaterThan(0);
  // Each figure stands in the middle of its column, over its word.
  for (const figure of await deck.locator("[data-figure]").all()) {
    const off = await figure.evaluate((column) => {
      const middle = (r: DOMRect) => r.left + r.width / 2;
      return [...column.children].map((part) => {
        const words = document.createRange();
        words.selectNodeContents(part);
        return Math.abs(middle(words.getBoundingClientRect()) - middle(column.getBoundingClientRect()));
      });
    });
    expect(Math.max(...off)).toBeLessThanOrEqual(1);
  }

  const study = deck.locator("[data-study]");
  await expect(study.locator("[data-mode] b")).toHaveText(MODES.map(([label]) => label));
  // The time is for the deck's prompts: a reversed card is asked both ways.
  const prompts = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { decks(day: { zone: string; now: number }): Promise<{ decks: { name: string; due: number; newCards: number; newLeft: number; startedCards: number }[] }> } }).kataFake;
    const d = (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((x) => x.name === "Anatomy");
    return d ? { due: d.due, fresh: d.startedCards + Math.min(d.newCards, d.newLeft) } : { due: -1, fresh: 0 };
  });
  expect(prompts.due).toBeGreaterThan(due);
  expect(prompts.fresh).toBeGreaterThan(0);
  // Then the new cards Review due takes today (decision 47).
  await expect(study.locator("[data-mode=review]")).toContainText(
    `${String(due)} cards due and ${String(prompts.fresh)} new, about ${String(Math.max(1, Math.round((prompts.due + prompts.fresh) / 3)))} min`,
  );

  const rows = deck.locator("[data-card-list] [data-card]");
  await expect(rows.first()).toBeVisible();
  await expect(rows.first()).not.toHaveText("");

  const progress = deck.locator("[data-progress]");
  await expect(progress).toBeVisible();
  const counts = await progress.locator("[data-count]").evaluateAll((els) => els.map((el) => Number(el.getAttribute("data-count"))));
  expect(counts.reduce((a, b) => a + b, 0)).toBe(cards);
  expect(counts[0]).toBe(mastered);
  const bar = await progress.locator("[data-bar] [data-part]").evaluateAll((els) => els.map((el) => el.getBoundingClientRect().width));
  expect(bar).toHaveLength(3);
  expect(bar[0] ?? 0).toBeGreaterThan(0);

  await expect(deck.getByRole("button", { name: "Deck settings" })).toBeVisible();
  if (wide(page)) {
    // Two columns: progress beside the study modes.
    const left = await study.boundingBox();
    const right = await progress.boundingBox();
    expect((right?.x ?? 0) > (left?.x ?? 0) + (left?.width ?? 0) - 1).toBe(true);
  }
});

test("review_due_with_nothing_due_shrugs", async ({ page }) => {
  const deck = await openDeck(page, "/?library=resting", "Spanish verbs");
  const review = deck.locator("[data-mode=review]");
  await expect(review).toContainText("Nothing due. Your deck is resting.");
  await review.click();
  expect(await review.evaluate((el) => el.getAnimations().length)).toBeGreaterThan(0);
  await expect(page.locator("[data-review]")).toHaveCount(0);

  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.reload();
  await homeDeck(page, "Spanish verbs").click();
  const still = top(page).locator("[data-mode=review]");
  await still.click();
  expect(await still.evaluate((el) => el.getAnimations().length)).toBe(0);
  await expect(page.locator("[data-review]")).toHaveCount(0);
});

test("each_mode_opens_review_named", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  for (const [label, title] of MODES) {
    await deck.locator("[data-mode]").filter({ has: page.locator("b", { hasText: exactly(label) }) }).click();
    const layer = page.locator("[data-review]");
    await expect(layer.getByRole("heading", { level: 1 })).toHaveText(title);
    await expect(layer).toContainText("Anatomy");
    // Press Close once review has grown in: WebKit can miss a press on a layer still growing.
    await expect.poll(() => layer.evaluate((el) => el.getAnimations({ subtree: true }).filter((a) => a.playState === "running").length)).toBe(0);
    await layer.locator("[data-review-close]").click();
    await expect(layer).toHaveCount(0);
  }
});

test("rename_and_move_show_everywhere", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await top(page).getByRole("button", { name: "Rename" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename deck" });
  await expect(dialog.getByLabel("Name")).toHaveValue("Anatomy");
  await dialog.getByLabel("Name").fill("Gross anatomy");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toBeHidden();
  await expect(top(page).locator("[data-settings-name]")).toHaveText("Gross anatomy");
  await top(page).getByRole("radio", { name: "Programming" }).check();
  await expect(top(page).getByRole("radio", { name: "Programming" })).toBeChecked();

  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Gross anatomy");
  await expect(top(page).locator("[data-deck-collection]")).toHaveText("Deck in Programming");
  if (wide(page)) {
    const sidebar = page.locator("[data-sidebar]");
    await expect(sidebar.getByRole("button", { name: /Gross anatomy/ })).toBeVisible();
    await expect(sidebar.getByRole("button", { name: /^Anatomy/ })).toHaveCount(0);
  }
  // The deck slides back in under the settings; Back is still moving until then.
  await expect(page.locator("[data-leaving]")).toHaveCount(0);
  await top(page).getByRole("button", { name: /^Back to / }).click();
  const programming = page.locator("[data-page=home] [data-collection-section]").filter({ has: page.locator("h3", { hasText: "Programming" }) });
  await expect(programming.locator("[data-name]", { hasText: "Gross anatomy" })).toBeVisible();
});

test("a_bad_rename_is_refused_and_escape_stays_on_the_page", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await top(page).getByRole("button", { name: "Rename" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename deck" });
  await dialog.getByLabel("Name").fill("a\tb");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Names can't hold tabs, line breaks or hidden marks.");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
});

test("arrowing_through_collections_moves_the_deck_once", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { moveDecks(ids: string[], parent: string | null, c: string | null): Promise<void>; moves?: number } }).kataFake;
    const real = fake.moveDecks.bind(fake);
    fake.moves = 0;
    fake.moveDecks = (id, parent, c) => {
      fake.moves = (fake.moves ?? 0) + 1;
      return real(id, parent, c);
    };
  });
  await top(page).getByRole("radio", { name: "Medicine" }).focus();
  // Through Programming and No collection, and back (WebKit doesn't wrap round).
  for (const key of ["ArrowDown", "ArrowDown", "ArrowUp"]) {
    await page.keyboard.press(key);
  }
  await expect(top(page).getByRole("radio", { name: "Programming" })).toBeChecked();
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page).locator("[data-deck-collection]")).toHaveText("Deck in Programming");
  expect(await page.evaluate(() => (window as unknown as { kataFake: { moves: number } }).kataFake.moves)).toBe(1);
});

type Deleting = {
  deckNamed(n: string): string;
  deleteDeck(id: string): void;
  collections(): Promise<{ id: string; name: string }[]>;
  deleteCollection(id: string, keepDecks: boolean): Promise<unknown>;
};

test("moving_into_a_collection_deleted_elsewhere_says_so", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  // Deleted on another device, and not yet read here.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Deleting }).kataFake;
    const programming = (await fake.collections()).find((c) => c.name === "Programming");
    fake.deleteCollection(programming?.id ?? "", true);
  });
  await top(page).getByRole("radio", { name: "Programming" }).check();
  await expect(top(page).getByRole("alert")).toHaveText("That collection has been deleted, perhaps on another device.");
  await expect(top(page).getByRole("radio", { name: "Programming" })).toHaveCount(0);
});

/** Delete the deck as another device would, and make the read after fail. */
async function deleteAndBlockReads(page: Page, name: string): Promise<void> {
  await page.evaluate((deck) => {
    const fake = (window as unknown as { kataFake: Deleting & { failLists(fail: boolean): void } }).kataFake;
    fake.deleteDeck(fake.deckNamed(deck));
    fake.failLists(true);
  }, name);
}

test("moving_to_no_collection_blames_the_deck_when_the_read_after_fails", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await deleteAndBlockReads(page, "Anatomy");
  await top(page).getByRole("radio", { name: "No collection" }).check();
  await expect(top(page).getByRole("alert")).toHaveText("This deck has been deleted, perhaps on another device.");
});

test("moving_into_a_collection_names_both_when_the_read_after_fails", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await deleteAndBlockReads(page, "Anatomy");
  await top(page).getByRole("radio", { name: "Programming" }).check();
  await expect(top(page).getByRole("alert")).toHaveText("This deck or that collection has been deleted, perhaps on another device.");
});

test("a_language_change_on_a_deleted_deck_says_so_when_the_read_after_fails", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  const select = top(page).getByRole("combobox", { name: "New code blocks" });
  const before = await select.inputValue();
  await deleteAndBlockReads(page, "Anatomy");
  await select.selectOption("rust");
  await expect(top(page).getByRole("alert")).toHaveText("This deck has been deleted, perhaps on another device.");
  await expect(select).toHaveValue(before);
});

test("two_quick_language_choices_save_the_last", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  const slow = (ms: number) => page.evaluate((ms) => (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(ms), ms);
  const select = top(page).getByRole("combobox", { name: "New code blocks" });
  // The first choice is slow to save; the second is quick, and must still land last.
  await slow(1_000);
  await select.selectOption("python");
  await slow(0);
  await select.selectOption("rust");
  await page.waitForTimeout(1_500);
  const saved = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; codeLanguage: string }[] }> } }).kataFake;
    return (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((d) => d.id === fake.deckNamed("Anatomy"))?.codeLanguage;
  });
  expect(saved).toBe("rust");
});

test("an_earlier_move_landing_leaves_the_newer_choice_shown", async ({ page }) => {
  await page.clock.install();
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await page.evaluate(() => (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(800));
  await page.clock.pauseAt(Date.now() + 60_000);
  const radio = (name: string) => top(page).getByRole("radio", { name });
  await radio("Programming").check();
  // It stays, so it is sent; the next choice waits behind it.
  await page.clock.runFor(700);
  await radio("No collection").check();
  // The first move lands and the library is read again.
  await page.clock.runFor(900);
  await expect(radio("No collection")).toBeChecked();
  await page.clock.runFor(1_000);
  await expect(radio("No collection")).toBeChecked();
});

test("a_move_from_a_closed_settings_page_lands_before_a_newer_one", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  const fake = (ms: number) => page.evaluate((ms) => (window as unknown as { kataFake: { slowWrites(ms: number): void } }).kataFake.slowWrites(ms), ms);
  // The first move is slow, and is sent as the page closes.
  await fake(3_000);
  await top(page).getByRole("radio", { name: "Programming" }).check();
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await fake(0);
  await openSettings(page);
  await top(page).getByRole("radio", { name: "No collection" }).check();
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  // Once both have landed, the newer choice holds.
  await page.waitForTimeout(3_500);
  const collection = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; collection: string | null }[] }> } }).kataFake;
    return (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((d) => d.id === fake.deckNamed("Anatomy"))?.collection;
  });
  expect(collection).toBeNull();
});

test("a_collection_choice_is_sent_at_once_when_the_app_is_hidden", async ({ page }) => {
  await page.clock.install();
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  // Time stands still, so only the hiding can send the choice.
  await page.clock.pauseAt(Date.now() + 60_000);
  await top(page).getByRole("radio", { name: "Programming" }).check();
  // A phone closes an app from the background: the choice can't wait.
  await page.evaluate(() => {
    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  const collectionOf = () =>
    page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; collection: string | null }[] }>; collections(): Promise<{ id: string; name: string }[]> } }).kataFake;
      const deck = (await fake.decks({ zone: Intl.DateTimeFormat().resolvedOptions().timeZone, now: Date.now() })).decks.find((d) => d.id === fake.deckNamed("Anatomy"));
      return (await fake.collections()).find((c) => c.id === deck?.collection)?.name ?? null;
    });
  await expect.poll(collectionOf).toBe("Programming");
});

test("moving_a_deck_deleted_elsewhere_shows_it_gone", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: Deleting }).kataFake;
    fake.deleteDeck(fake.deckNamed("Anatomy"));
  });
  await top(page).getByRole("radio", { name: "Programming" }).check();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Deck not found");
});

test("renaming_a_deck_deleted_elsewhere_says_it_has_gone", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await top(page).getByRole("button", { name: "Rename" }).click();
  const dialog = page.getByRole("dialog", { name: "Rename deck" });
  // Deleted on another device, and not yet read here.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; deleteDeck(id: string): void } }).kataFake;
    fake.deleteDeck(fake.deckNamed("Anatomy"));
  });
  await dialog.getByLabel("Name").fill("Gross anatomy");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("This has been deleted, perhaps on another device.");
  // Closing the dialog reads again, and the page shows the deck gone.
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Deck not found");
});

test("a_deck_deleted_elsewhere_says_so", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  const id = await page.evaluate(() => (window as unknown as { kataFake: { deckNamed(n: string): string } }).kataFake.deckNamed("Anatomy"));
  await page.evaluate((deckId) => {
    (window as unknown as { kataFake: { deleteDeck(id: string): void } }).kataFake.deleteDeck(deckId);
    window.dispatchEvent(new Event("focus"));
  }, id);
  await expect(deck.getByRole("heading", { level: 1 })).toHaveText("Deck not found");
  await expect(deck).toContainText("It may have been deleted on another device.");
  await expect(deck.locator("[data-card-list]")).toHaveCount(0);
});

/** Cards in the deck named `name` holding `text`, as the library counts them. */
async function holding(page: Page, name: string, text: string): Promise<number> {
  return page.evaluate(
    async ([n, t]) => {
      const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; browse(q: { text: string; deck: string }, after: null, limit: number): Promise<{ total: number | null }> } }).kataFake;
      return (await fake.browse({ text: t ?? "", deck: fake.deckNamed(n ?? "") }, null, 1)).total ?? -1;
    },
    [name, text],
  );
}

test("searching_a_deck_narrows_its_list_in_place", async ({ page }) => {
  // Decision 162.
  const deck = await openDeck(page, "/", "Anatomy");
  const field = deck.getByRole("searchbox", { name: "Search this deck" });
  const count = deck.locator("[data-cards-count]");
  const rows = deck.locator("[data-card-list] [data-card]");
  await expect(rows.first()).toBeVisible();
  const all = await holding(page, "Anatomy", "");
  const some = await holding(page, "Anatomy", "neuron");
  expect(some).toBeGreaterThan(0);
  expect(some).toBeLessThan(all);
  await expect(count).toHaveText(all.toLocaleString("en-AU"));
  await field.fill("neuron");
  await expect(count).toHaveText(`${some.toLocaleString("en-AU")} of ${all.toLocaleString("en-AU")}`);
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  // A card opened from the search comes back to it.
  await rows.first().click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(field).toHaveValue("neuron");
  await expect(count).toHaveText(`${some.toLocaleString("en-AU")} of ${all.toLocaleString("en-AU")}`);
  // Nothing found says so, and clearing brings every card back.
  await field.fill("zzqqxx");
  await expect(deck.locator("[data-no-matches]")).toHaveText("No cards match. Try fewer words.");
  await expect(rows).toHaveCount(0);
  await field.fill("");
  await expect(count).toHaveText(all.toLocaleString("en-AU"));
  await expect(rows.first()).toBeVisible();
  // Browse is left as it was.
  await page.locator("[data-place=browse]").first().click();
  await expect(top(page).getByRole("searchbox", { name: "Search cards" })).toHaveValue("");
});

test("a_search_keeps_to_the_cards_chosen", async ({ page }) => {
  // A deck with two cards of its own, 30 in the deck inside it, and one that only holds it.
  await page.goto("/?library=resting");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    type Maker = { createDeck(n: string, c: null): Promise<string>; moveDecks(ids: string[], parent: string, c: null): Promise<void>; addCard(d: string, k: string, f: string, b: string): string };
    const fake = (window as unknown as { kataFake: Maker }).kataFake;
    const [shell, outer, inner] = [await fake.createDeck("Shell", null), await fake.createDeck("Outer", null), await fake.createDeck("Inner", null)];
    for (const front of ["apple one", "pear one"]) fake.addCard(outer, "basic", front, "B");
    for (let i = 0; i < 30; i += 1) fake.addCard(inner, "basic", `${i < 10 ? "apple" : "plum"} ${String(i)}`, "B");
    await fake.moveDecks([inner], outer, null);
    await fake.moveDecks([outer], shell, null);
    window.dispatchEvent(new Event("focus"));
  });
  await homeDeck(page, "Shell").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  const shell = top(page);
  const count = shell.locator("[data-cards-count]");
  const field = shell.getByRole("searchbox", { name: "Search this deck" });
  await field.fill("apple");
  await expect(count).toHaveText("11 of 32");
  // With no cards of its own there is nothing to search: no count of one scope beside the other's.
  await shell.locator("[data-scope=own]").click();
  await expect(count).toHaveText("32");
  await shell.locator("[data-scope=all]").click();
  await expect(count).toHaveText("11 of 32");

  await field.fill("");
  await expect(count).toHaveText("32");
  await shell.locator("[data-decks-inside] [data-deck]").first().click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Outer");
  const outer = top(page);
  const list = outer.locator("[data-card-list]");
  await outer.getByRole("searchbox", { name: "Search this deck" }).fill("apple");
  await expect(outer.locator("[data-cards-count]")).toHaveText("11 of 32");
  await outer.locator("[data-scope=own]").click();
  await expect(outer.locator("[data-cards-count]")).toHaveText("1 of 2");
  // The room kept for the longer list goes with it.
  const room = await list.evaluate((el) => {
    const box = el.parentElement;
    return (box?.getBoundingClientRect().bottom ?? 0) - el.getBoundingClientRect().bottom;
  });
  expect(room).toBeLessThanOrEqual(1);
  // Cleared, then narrowed again: room is kept for the whole list, not the one row it was measured at.
  const box = list.locator("xpath=..");
  const search = outer.getByRole("searchbox", { name: "Search this deck" });
  await search.fill("");
  await expect(outer.locator("[data-cards-count]")).toHaveText("32");
  await expect(list.locator("[data-card]")).toHaveCount(2);
  const whole = (await box.boundingBox())?.height ?? 0;
  await search.fill("zzqqxx");
  await expect(outer.locator("[data-no-matches]")).toBeVisible();
  expect((await box.boundingBox())?.height ?? 0).toBeGreaterThanOrEqual(whole - 1);
});

test("a_search_s_total_follows_the_deck", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  const count = deck.locator("[data-cards-count]");
  const [all, some] = [await holding(page, "Anatomy", ""), await holding(page, "Anatomy", "neuron")];
  await deck.getByRole("searchbox", { name: "Search this deck" }).fill("neuron");
  await expect(count).toHaveText(`${String(some)} of ${String(all)}`);
  // A card that doesn't match comes in: as many found, of one more.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    fake.addCard(fake.deckNamed("Anatomy"), "basic", "Unrelated", "B");
    window.dispatchEvent(new Event("focus"));
  });
  await expect(count).toHaveText(`${String(some)} of ${String(all + 1)}`);
});

test("a_search_that_fails_shows_no_count_from_the_last", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  const field = deck.getByRole("searchbox", { name: "Search this deck" });
  await field.fill("neuron");
  await expect(deck.locator("[data-cards-count]")).toContainText(" of ");
  await page.evaluate(() => {
    (window as unknown as { kataFake: { browse(): Promise<never> } }).kataFake.browse = () => Promise.reject(new Error("no"));
  });
  await field.fill("verb");
  await expect(deck.locator("[data-cards-failed]")).toBeVisible();
  await expect(deck.locator("[data-cards-count]")).not.toContainText(" of ");
});

/** Every read of a list of cards fails, waits until `go`, or answers again. */
async function listReads(page: Page, how: "fail" | "wait" | "go"): Promise<void> {
  await page.evaluate((how) => {
    type Read = (...a: unknown[]) => Promise<unknown>;
    const w = window as unknown as { kataFake: Record<"browse" | "browseAt", Read>; own?: Record<"browse" | "browseAt", Read>; letGo?: () => void };
    w.own ??= { browse: w.kataFake.browse.bind(w.kataFake), browseAt: w.kataFake.browseAt.bind(w.kataFake) };
    const held = new Promise<void>((done) => {
      if (how === "wait") w.letGo = done;
    });
    for (const name of ["browse", "browseAt"] as const) {
      const own = w.own[name];
      w.kataFake[name] = how === "fail" ? () => Promise.reject(new Error("no")) : how === "wait" ? (...a) => held.then(() => own(...a)) : own;
    }
    if (how === "go") w.letGo?.();
  }, how);
}

test("a_failed_list_s_problem_goes_with_it", async ({ page }) => {
  // A deck with no cards of its own around one with two.
  await page.goto("/?library=resting");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    type Maker = { createDeck(n: string, c: null): Promise<string>; moveDecks(ids: string[], parent: string, c: null): Promise<void>; addCard(d: string, k: string, f: string, b: string): string };
    const fake = (window as unknown as { kataFake: Maker }).kataFake;
    const [shell, inner] = [await fake.createDeck("Shell", null), await fake.createDeck("Inner", null)];
    for (const front of ["apple one", "pear one"]) fake.addCard(inner, "basic", front, "B");
    await fake.moveDecks([inner], shell, null);
    window.dispatchEvent(new Event("focus"));
  });
  await homeDeck(page, "Shell").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  const shell = top(page);
  const problem = shell.locator("[data-cards-failed]");
  await expect(shell.locator("[data-card-list] [data-card]")).toHaveCount(2);
  await listReads(page, "fail");
  await shell.getByRole("searchbox", { name: "Search this deck" }).fill("apple");
  await expect(problem).toBeVisible();
  // With no cards of its own there is no list to have failed.
  await shell.locator("[data-scope=own]").click();
  await expect(problem).toHaveCount(0);
  // Back to every card: read again, so nothing has failed yet.
  await listReads(page, "wait");
  await shell.locator("[data-scope=all]").click();
  await expect(shell.locator("[data-card-list]")).toHaveAttribute("aria-busy", "true");
  await expect(problem).toHaveCount(0);
  await listReads(page, "go");
  await expect(shell.locator("[data-cards-count]")).toHaveText("1 of 2");
});

test("a_search_never_counts_more_than_the_deck_holds", async ({ page }) => {
  await page.goto("/?library=resting");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { createDeck(n: string, c: null): Promise<string>; addCard(d: string, k: string, f: string, b: string): string } }).kataFake;
    const deck = await fake.createDeck("Made-up fruit", null);
    const w = window as unknown as { gone: string };
    for (const front of ["apple one", "apple two"]) w.gone = fake.addCard(deck, "basic", front, "B");
    window.dispatchEvent(new Event("focus"));
  });
  await homeDeck(page, "Made-up fruit").click();
  const deck = top(page);
  const count = deck.locator("[data-cards-count]");
  await deck.getByRole("searchbox", { name: "Search this deck" }).fill("apple");
  await expect(count).toHaveText("2 of 2");
  // One is deleted elsewhere: the deck knows before its list is read again.
  await listReads(page, "wait");
  await page.evaluate(() => {
    const w = window as unknown as { gone: string; kataFake: { deleteCard(id: string): void } };
    w.kataFake.deleteCard(w.gone);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(count).toHaveText("1 of 1");
  await listReads(page, "go");
  await expect(count).toHaveText("1 of 1");
});

test("a_list_that_lands_as_a_search_begins_keeps_its_room", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await listReads(page, "wait");
  await homeDeck(page, "Anatomy").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  const deck = top(page);
  const field = deck.getByRole("searchbox", { name: "Search this deck" });
  await expect(deck.locator("[data-card-list]")).toHaveAttribute("aria-busy", "true");
  // Typed while the list is still empty; it lands before the search starts.
  await field.evaluate((el: HTMLInputElement) => {
    el.value = "zzqqxx";
    el.dispatchEvent(new Event("input", { bubbles: true }));
    (window as unknown as { letGo: () => void }).letGo();
  });
  await expect(deck.locator("[data-no-matches]")).toBeVisible();
  const room = (await deck.locator("[data-card-list]").locator("xpath=..").boundingBox())?.height ?? 0;
  const screen = page.viewportSize()?.height ?? 0;
  expect(room).toBeGreaterThanOrEqual(screen - 1);
});

test("the_search_field_stays_put_as_its_list_shrinks", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  const field = deck.getByRole("searchbox", { name: "Search this deck" });
  await expect(deck.locator("[data-card-list] [data-card]").first()).toBeVisible();
  await field.evaluate((el) => {
    el.scrollIntoView({ block: "start" });
  });
  await field.focus();
  const at = async () => Math.round((await field.boundingBox())?.y ?? -1);
  const before = await at();
  // The count follows the list shown, so it says each search has landed.
  const said = deck.locator("[data-cards-count]");
  for (const [text, count] of [["zzqqxx", /^0 of /], ["neuron", /^[1-9]\d* of /], ["", /^[\d,]+$/]] as const) {
    await field.fill(text);
    await expect(said).toHaveText(count);
    expect(Math.abs((await at()) - before), text).toBeLessThanOrEqual(1);
  }
});

test("a_listed_cloze_card_hides_its_answers", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  const fronts = deck.locator("[data-card-list] [data-front]");
  await expect(fronts.filter({ hasText: "What does […] mean in Anatomy?" }).first()).toBeVisible();
  await expect(fronts.filter({ hasText: "{{c" })).toHaveCount(0);
});

test("a_card_opens_read_only", async ({ page }) => {
  const deck = await openDeck(page, "/", "Anatomy");
  const row = deck.locator("[data-card-list] [data-card]").first();
  const front = (await row.locator("[data-front]").textContent()) ?? "";
  await row.click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  const card = top(page);
  // The list blanks a cloze; the card shows its text.
  for (const part of front.split("[…]")) {
    await expect(card.locator("[data-side=front] .card-html")).toContainText(part);
  }
  await expect(card.locator("[data-side=back] .card-html")).not.toBeEmpty();
  await expect(card.locator("[data-card-deck]")).toHaveText("Anatomy");
  await expect(card.locator("[data-card-state]")).not.toBeEmpty();
  await expect(card.locator("input, textarea, [contenteditable=true]")).toHaveCount(0);
  await card.getByRole("button", { name: /^Back to / }).click();
  await expect(row).toBeFocused();
});

test("scrolling_35000_cards_shows_no_empty_rows", async ({ page }) => {
  const deck = await openDeck(page, "/?library=huge", "Everything");
  const list = deck.locator("[data-card-list]");
  await expect(list.locator("[data-card]").first()).toBeVisible();
  const empty = () =>
    page.evaluate(
      () =>
        new Promise<number>((resolve) => {
          // Two frames: one to draw what scrolling asked for, one to be sure it's drawn.
          requestAnimationFrame(() =>
            requestAnimationFrame(() => {
              const scroller = document.querySelector("[data-page][data-top]");
              const view = scroller?.getBoundingClientRect();
              const rows = [...document.querySelectorAll("[data-card-list] [data-row]")].filter((el) => {
                const r = el.getBoundingClientRect();
                return view && r.bottom > view.top && r.top < view.bottom;
              });
              resolve(rows.filter((el) => (el.textContent ?? "").trim() === "").length + (rows.length === 0 ? 1 : 0));
            }),
          );
        }),
    );
  for (const where of ["end", "start", "middle", "end"] as const) {
    await deck.evaluate((el, w) => {
      // "start" is the list's own top, which sits below the study modes on a phone.
      const list = el.querySelector("[data-card-list]");
      const listTop = (list?.getBoundingClientRect().top ?? 0) - el.getBoundingClientRect().top + el.scrollTop;
      el.scrollTop = w === "end" ? el.scrollHeight : w === "start" ? listTop : el.scrollHeight / 2;
    }, where);
    await expect.poll(empty, { timeout: 2_000, message: where }).toBe(0);
  }
  const last = list.locator("[data-row]").last();
  await expect(last).not.toHaveText("");
  expect(await list.evaluate((el) => el.getBoundingClientRect().height)).toBeGreaterThan(35_000 * 30);
});

test("a_failed_move_keeps_the_collection", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { moveDecks(): Promise<void> } }).kataFake;
    fake.moveDecks = () => Promise.reject(new Error("disk full"));
  });
  // A click, not check(): check() waits for the tick to stay, and here it must not.
  await top(page).getByRole("radio", { name: "Programming" }).click();
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't move the deck. Try again.");
  await expect(top(page).getByRole("radio", { name: "Medicine" })).toBeChecked();
  await expect(top(page).getByRole("radio", { name: "Programming" })).not.toBeChecked();
});

test("a_late_answer_never_replaces_a_newer_card", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await top(page).locator("[data-card-list] [data-card]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  const card = top(page);
  await expect(card.locator("[data-card-state]")).not.toBeEmpty();
  // The first read after this answers late with an old state; the second at once.
  await page.evaluate(() => {
    type View = { state: string };
    const fake = (window as unknown as { kataFake: { card(id: string): Promise<View | null> } }).kataFake;
    const real = fake.card.bind(fake);
    let calls = 0;
    fake.card = async (id) => {
      calls += 1;
      const view = await real(id);
      if (calls === 1 && view) {
        await new Promise((resolve) => setTimeout(resolve, 400));
        return { ...view, state: "learning" };
      }
      return view ? { ...view, state: "mastered" } : view;
    };
    window.dispatchEvent(new Event("focus"));
    setTimeout(() => window.dispatchEvent(new Event("focus")), 50);
  });
  await expect(card.locator("[data-card-state]")).toHaveText("Mastered");
  await page.waitForTimeout(600);
  await expect(card.locator("[data-card-state]")).toHaveText("Mastered");
});

test("cards_that_cannot_be_read_say_so_and_can_be_tried_again", async ({ page }) => {
  await page.goto("/");
  // The made-up core is on the window once Home has drawn.
  await expect(homeDeck(page, "Anatomy")).toBeVisible();
  await page.evaluate(() => {
    type Read = (...args: unknown[]) => Promise<unknown>;
    const w = window as unknown as { kataFake: { browse: Read; browseAt: Read }; kataMend: () => void };
    const fake = w.kataFake;
    const [browse, browseAt] = [fake.browse.bind(fake), fake.browseAt.bind(fake)];
    fake.browse = () => Promise.reject(new Error("unreadable"));
    fake.browseAt = fake.browse;
    w.kataMend = () => {
      fake.browse = browse;
      fake.browseAt = browseAt;
    };
  });
  await homeDeck(page, "Anatomy").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't read these cards.");
  await page.evaluate(() => {
    (window as unknown as { kataMend: () => void }).kataMend();
  });
  await top(page).getByRole("button", { name: "Try again" }).click();
  await expect(top(page).getByRole("alert")).toHaveCount(0);
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toBeVisible();
});

test("cards_are_read_again_even_when_the_library_cannot_be", async ({ page }) => {
  await page.goto("/");
  await expect(homeDeck(page, "Anatomy")).toBeVisible();
  await page.evaluate(() => {
    type Read = (...args: unknown[]) => Promise<unknown>;
    const w = window as unknown as { kataFake: { browse: Read; browseAt: Read; decks: Read }; kataMend: () => void };
    const fake = w.kataFake;
    const [browse, browseAt] = [fake.browse.bind(fake), fake.browseAt.bind(fake)];
    fake.browse = () => Promise.reject(new Error("unreadable"));
    fake.browseAt = fake.browse;
    // The cards come back; the library's own read still fails.
    w.kataMend = () => {
      fake.browse = browse;
      fake.browseAt = browseAt;
      fake.decks = () => Promise.reject(new Error("unreadable"));
    };
  });
  await homeDeck(page, "Anatomy").click();
  await expect(top(page).getByRole("alert")).toHaveText("Kata couldn't read these cards.");
  await page.evaluate(() => {
    (window as unknown as { kataMend: () => void }).kataMend();
  });
  await top(page).getByRole("button", { name: "Try again" }).click();
  await expect(top(page).locator("[data-card-list] [data-card]").first()).toBeVisible();
  await expect(top(page).getByRole("alert")).toHaveCount(0);
  await expect(page.locator("[data-library-unread]").getByRole("alert")).toHaveText("Kata couldn't read your library.");
});

test("quick_moves_land_in_the_order_chosen", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  // The first move takes a while to save; the second is quick.
  await page.evaluate(() => {
    type Move = (id: string, parent: string | null, collection: string | null) => Promise<void>;
    const fake = (window as unknown as { kataFake: { moveDecks: Move } }).kataFake;
    const real = fake.moveDecks.bind(fake);
    let calls = 0;
    fake.moveDecks = async (id, parent, collection) => {
      calls += 1;
      if (calls === 1) {
        await new Promise((resolve) => setTimeout(resolve, 300));
      }
      return real(id, parent, collection);
    };
  });
  await top(page).getByRole("radio", { name: "Programming" }).click();
  await top(page).getByRole("radio", { name: "No collection" }).click();
  await page.waitForTimeout(500);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(top(page).getByRole("radio", { name: "No collection" })).toBeChecked();
  await page.waitForTimeout(200);
  await expect(top(page).getByRole("radio", { name: "No collection" })).toBeChecked();
});

test("a_move_saved_but_not_yet_shown_is_not_called_a_failure", async ({ page }) => {
  await openDeck(page, "/", "Anatomy");
  await openSettings(page);
  await page.evaluate(() => {
    type Read = (...args: unknown[]) => Promise<unknown>;
    const fake = (window as unknown as { kataFake: { decks: Read } }).kataFake;
    fake.decks = () => Promise.reject(new Error("unreadable"));
  });
  await top(page).getByRole("radio", { name: "Programming" }).click();
  await page.waitForTimeout(300);
  await expect(top(page).getByRole("alert")).toHaveCount(0);
  await expect(top(page).getByRole("radio", { name: "Programming" })).toBeChecked();
});

type Made = {
  createDeck(name: string, collection: null): Promise<string>;
  addCard(deck: string, kind: string, front: string, back: string): string;
  suspendElsewhere(card: string): void;
  editBack(card: string, back: string): void;
  slowStudies(ms: number): void;
  deckNamed(name: string): string;
  deleteCard(card: string): void;
};

/** An empty library with one deck of `backs`, its cards returned by id. */
async function madeDeck(page: Page, name: string, backs: string[]): Promise<string[]> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  const ids = await page.evaluate(
    async ([deckName, all]) => {
      const made = (window as unknown as { kataFake: Made }).kataFake;
      const deck = await made.createDeck(deckName, null);
      const cards = all.map((back, i) => made.addCard(deck, "basic", `Question ${String(i)}`, back));
      window.dispatchEvent(new Event("focus"));
      return cards;
    },
    [name, backs] as const,
  );
  return ids;
}

test("a_deck_with_every_card_suspended_says_so", async ({ page }) => {
  const ids = await madeDeck(page, "Paused", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await page.evaluate((all) => {
    const made = (window as unknown as { kataFake: Made }).kataFake;
    for (const card of all) {
      made.suspendElsewhere(card);
    }
    window.dispatchEvent(new Event("focus"));
  }, ids);
  await homeDeck(page, "Paused").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  const deck = top(page);
  await expect(deck.locator("[data-mode=review]")).toContainText("Every card is suspended.");
  for (const mode of ["typed", "multiple_choice", "match", "cram"]) {
    const row = deck.locator(`[data-mode=${mode}]`);
    await expect(row).toBeDisabled();
    await expect(row).toContainText("Every card is suspended.");
  }
});

test("a_mode_waits_for_its_check_before_it_opens", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await page.evaluate(() => {
    (window as unknown as { kataFake: Made }).kataFake.slowStudies(1_500);
  });
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  const typed = top(page).locator("[data-mode=typed]");
  // Not known yet: it can't be pressed until it is.
  await expect(typed).toBeDisabled();
  await expect(typed).toBeEnabled({ timeout: 10_000 });
  // Changed elsewhere to answers too long to type, then pressed before the new check comes back.
  await page.evaluate((all) => {
    const made = (window as unknown as { kataFake: Made }).kataFake;
    for (const card of all) {
      made.editBack(card, "An answer far too long for anyone to type into a field, well past sixty characters.");
    }
    window.dispatchEvent(new Event("focus"));
  }, ids);
  await typed.click();
  await expect(typed).toContainText("No cards with short answers yet.", { timeout: 10_000 });
  await expect(typed).toBeDisabled();
  await expect(page.locator("[data-review]")).toHaveCount(0);
});

/**
 * Make a check under way slow, and start one, on the deck page of "Words".
 * Once the page is still: on a phone it slides in, and a press as it lands can miss.
 */
async function slowCheck(page: Page, ids: string[]): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
  await page.evaluate((all) => {
    const made = (window as unknown as { kataFake: Made }).kataFake;
    made.slowStudies(1_500);
    made.editBack(all[0] ?? "", "otro");
    window.dispatchEvent(new Event("focus"));
  }, ids);
}

test("a_mode_pressed_during_its_check_opens_once_the_check_says_yes", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-mode=typed]")).toBeEnabled();
  await slowCheck(page, ids);
  await top(page).locator("[data-mode=typed]").click();
  await expect(page.locator("[data-review]").getByRole("heading", { level: 1 })).toHaveText("Typed answer", { timeout: 5_000 });
});

test("a_mode_waiting_on_its_check_never_opens_over_another", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-mode=typed]")).toBeEnabled();
  await slowCheck(page, ids);
  await top(page).locator("[data-mode=typed]").click();
  await top(page).locator("[data-mode=review]").click();
  const layer = page.locator("[data-review]");
  await expect(layer.getByRole("heading", { level: 1 })).toHaveText("Review");
  await page.waitForTimeout(2_000);
  await expect(layer.getByRole("heading", { level: 1 })).toHaveText("Review");
});

test("a_mode_waiting_on_its_check_never_opens_once_the_deck_is_left", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-mode=typed]")).toBeEnabled();
  await slowCheck(page, ids);
  await top(page).locator("[data-mode=typed]").click();
  await top(page).getByRole("button", { name: /^Back to / }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.waitForTimeout(2_000);
  await expect(page.locator("[data-review]")).toHaveCount(0);
});

test("a_mode_waiting_on_its_check_never_opens_over_a_card_opened_meanwhile", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-mode=typed]")).toBeEnabled();
  await slowCheck(page, ids);
  await top(page).locator("[data-mode=typed]").click();
  await top(page).locator("[data-card-list] [data-row]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await page.waitForTimeout(2_000);
  await expect(page.locator("[data-review]")).toHaveCount(0);
});

test("a_mode_waiting_on_its_check_never_opens_a_deck_emptied_meanwhile", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-mode=typed]")).toBeEnabled();
  await slowCheck(page, ids);
  await top(page).locator("[data-mode=typed]").click();
  // Every card deleted elsewhere while the check runs.
  await page.evaluate((all) => {
    const made = (window as unknown as { kataFake: Made }).kataFake;
    for (const card of all) {
      made.deleteCard(card);
    }
    window.dispatchEvent(new Event("focus"));
  }, ids);
  await page.waitForTimeout(2_500);
  await expect(page.locator("[data-review]")).toHaveCount(0);
});

test("modes_become_known_while_the_library_keeps_changing", async ({ page }) => {
  const ids = await madeDeck(page, "Words", ["uno", "dos", "tres", "cuatro", "cinco"]);
  await page.evaluate(() => {
    (window as unknown as { kataFake: Made }).kataFake.slowStudies(1_000);
  });
  await homeDeck(page, "Words").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  // A change every 300 ms, each starting a check that takes a second.
  await page.evaluate((all) => {
    const made = (window as unknown as { kataFake: Made }).kataFake;
    let n = 0;
    const timer = setInterval(() => {
      n += 1;
      made.editBack(all[0] ?? "", `uno ${String(n)}`);
      window.dispatchEvent(new Event("focus"));
      if (n >= 15) {
        clearInterval(timer);
      }
    }, 300);
  }, ids);
  await expect(top(page).locator("[data-mode=typed]")).toBeEnabled({ timeout: 3_000 });
});
