// SPDX-License-Identifier: AGPL-3.0-or-later
// Decks inside decks on Home and the deck page (decisions 112, 113, 117,
// 118 and 122): expanding, the table, the path, Move to, archiving,
// deleting and Recently deleted.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: string | null): Promise<string>;
  deckNamed(name: string): string;
  moveDeck(id: string, parent: string | null, collection: string | null): Promise<void>;
  setArchived(kind: "deck" | "collection", id: string, archived: boolean): Promise<void>;
}

const BREAKPOINT = 760;
const wide = (page: Page) => (page.viewportSize()?.width ?? 0) >= BREAKPOINT;

function home(page: Page): Locator {
  return page.locator("[data-page=home]");
}

function top(page: Page): Locator {
  return page.locator("[data-page]").last();
}

/** The deck named exactly `name`, on the page on top. */
function deck(scope: Locator, name: string): Locator {
  const named = new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`);
  return scope.locator("[data-deck]").filter({ has: scope.page().locator("[data-name]", { hasText: named }) });
}

/** "Five due" inside "None due", and "Nine due" inside "Five due": three levels. */
async function nest(page: Page): Promise<void> {
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.moveDeck(fake.deckNamed("Five due"), fake.deckNamed("None due"), null);
    await fake.moveDeck(fake.deckNamed("Nine due"), fake.deckNamed("Five due"), null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(deck(home(page), "Five due")).toHaveCount(0);
}

test("review_due_on_a_deck_of_decks_asks_what_they_have_due", async ({ page }) => {
  // A course holding only topics: nothing of its own, 14 due inside.
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const course = await fake.createDeck("Course", null);
    await fake.moveDeck(fake.deckNamed("Five due"), course, null);
    await fake.moveDeck(fake.deckNamed("Nine due"), course, null);
    window.dispatchEvent(new Event("focus"));
  });
  await deck(home(page), "Course").click();
  const page_ = top(page);
  await expect(page_).toHaveAttribute("data-page", "deck");
  await expect(page_.locator("[data-figure=due] b")).toHaveText("14");
  const review = page_.locator("[data-mode=review]");
  await expect(review).toContainText("14 cards");
  // Every practice mode is open: the cards inside can be studied.
  await expect(page_.locator("[data-mode=typed]")).toBeEnabled();
  await review.click();
  await expect(page.locator("[data-review]")).toBeVisible();
  await expect(page.locator("[data-review] [data-review-what]")).toHaveText("Course");
});

test("expanding_a_stack_shows_its_decks_under_it", async ({ page }) => {
  await nest(page);
  const expand = home(page).locator("[data-node] [data-expand]").first();
  await expect(expand).toHaveAccessibleName("None due: 1 deck inside");
  await expect(expand).toHaveAttribute("aria-expanded", "false");
  // Folded, the pile counts what is inside it.
  await expect(deck(home(page), "None due")).toHaveAttribute("data-due", "14");
  await expand.click();
  await expect(expand).toHaveAttribute("aria-expanded", "true");
  const inside = deck(home(page), "Five due");
  await expect(inside).toBeVisible();
  // Each level sits a little further in.
  const outer = await deck(home(page), "None due").locator("[data-name]").boundingBox();
  const inner = await inside.locator("[data-name]").boundingBox();
  expect((inner?.x ?? 0) - (outer?.x ?? 0)).toBeGreaterThan(8);
  await expand.click();
  await expect(inside).toHaveCount(0);
});

test("opening_a_stack_shows_its_level_and_the_way_back", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
  const inside = top(page).locator("[data-decks-inside]");
  await expect(deck(inside, "Five due")).toBeVisible();
  await deck(inside, "Five due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  // The path names each level above, and goes back to it.
  const path = top(page).locator("[data-deck-path]");
  await expect(path.getByRole("button")).toHaveText(["Languages", "None due"]);
  await path.getByRole("button", { name: "None due" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
});

test("a_deck_with_nothing_inside_opens_its_deck_page", async ({ page }) => {
  await nest(page);
  await expect(deck(home(page), "One due").locator("xpath=..").locator("[data-expand]")).toHaveCount(0);
  await deck(home(page), "One due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("One due");
  await expect(top(page).locator("[data-decks-inside]")).toHaveCount(0);
});

test("the_table_expands_a_row_to_its_sub_decks", async ({ page }) => {
  await nest(page);
  await home(page).locator("[data-layout=table]").click();
  const table = home(page).locator("[data-deck-table]").first();
  await expect(table).toBeVisible();
  const row = table.locator("[data-row]").filter({ has: page.locator("[data-name]", { hasText: /^None due$/ }) });
  await expect(row).toHaveAttribute("aria-expanded", "false");
  await row.locator("[data-expand]").click();
  await expect(row).toHaveAttribute("aria-expanded", "true");
  const child = table.locator("[data-row]").filter({ has: page.locator("[data-name]", { hasText: /^Five due$/ }) });
  await expect(child).toHaveAttribute("aria-level", "2");
  // Expanded is shared with the piles.
  await home(page).locator("[data-layout=stacks]").click();
  await expect(deck(home(page), "Five due")).toBeVisible();
});

test("the_view_choice_stays_after_a_restart", async ({ page }) => {
  await page.goto("/?library=stacks");
  await home(page).locator("[data-layout=table]").click();
  await expect(home(page).locator("[data-deck-table]").first()).toBeVisible();
  await page.reload();
  await expect(home(page).locator("[data-layout=table]")).toHaveAttribute("aria-pressed", "true");
  await expect(home(page).locator("[data-deck-table]").first()).toBeVisible();
});

test("move_to_puts_a_deck_under_another", async ({ page }) => {
  await page.goto("/?library=stacks");
  await deck(home(page), "One due").click();
  await top(page).locator("[data-move-deck]").click();
  const dialog = page.getByRole("dialog", { name: "Move One due" });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator("button[data-pick]", { hasText: /^One due/ })).toBeDisabled();
  await dialog.getByRole("searchbox", { name: "Find a deck" }).fill("none");
  await dialog.locator("[data-pick]", { hasText: /^None due/ }).click();
  await expect(dialog).toHaveCount(0);
  await expect(top(page).locator("[data-deck-path]").getByRole("button")).toHaveText(["Languages", "None due"]);
  // Home shows it where it went, its parent opened to it.
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "One due")).toBeVisible();
  await expect(home(page).locator("[data-node] [data-expand]").first()).toHaveAttribute("aria-expanded", "true");
});

test("an_archived_deck_leaves_home_and_restore_brings_it_back", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await top(page).locator("[data-archive-deck]").click();
  const ask = page.getByRole("dialog", { name: "Archive None due?" });
  await expect(ask).toContainText("Its 2 decks inside and 150 cards are kept");
  await ask.getByRole("button", { name: "Archive" }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Home");
  await expect(deck(home(page), "None due")).toHaveCount(0);
  await openKept(page, "archived");
  const row = top(page).locator("[data-kept-row]").filter({ hasText: "None due" });
  await expect(row).toContainText("2 decks inside, 150 cards");
  await row.getByRole("button", { name: "Restore None due" }).click();
  await expect(row).toHaveCount(0);
  await expect(top(page)).toContainText("Nothing archived.");
  await page.locator("[data-place=home]").first().click();
  await expect(deck(home(page), "None due")).toBeVisible();
});

test("deleting_a_parent_says_what_goes_with_it", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await top(page).locator("[data-delete-deck]").click();
  const ask = page.getByRole("dialog", { name: "Delete None due and everything in it?" });
  await expect(ask).toContainText("2 decks inside, 150 cards and their history. It stays in Recently deleted for 30 days. To keep a deck inside, move it out first.");
  await expect(ask.getByRole("button", { name: "Archive instead" })).toBeVisible();
  await ask.getByRole("button", { name: "Cancel" }).click();
  await expect(ask).toHaveCount(0);
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("None due");
});

test("deleting_counts_archived_decks_inside_too", async ({ page }) => {
  await nest(page);
  // "Nine due", three levels down, is archived: Home leaves it out, but Delete takes it.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("Nine due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await deck(home(page), "None due").click();
  await expect(top(page).locator("[data-figure=cards] b")).toHaveText("100");
  await top(page).locator("[data-delete-deck]").click();
  const ask = page.getByRole("dialog", { name: "Delete None due and everything in it?" });
  await expect(ask).toContainText("2 decks inside, 150 cards and their history.");
});

test("a_deck_inside_another_moves_with_it_not_from_its_settings", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await deck(top(page), "Five due").click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Five due");
  await top(page).locator("[data-deck-settings]").click();
  await expect(top(page)).toHaveAttribute("data-page", "deck-settings");
  // Its collection is its top deck's (decision 116): no picker to pull it out.
  await expect(top(page).getByRole("radio")).toHaveCount(0);
  await expect(top(page).locator("[data-collection-from]")).toHaveText("Inside None due, so it's in that deck's collection. Use Move to on the deck to move it.");
});

test("recently_deleted_lists_a_delete_and_restore_brings_it_all_back", async ({ page }) => {
  await nest(page);
  await deck(home(page), "None due").click();
  await top(page).locator("[data-delete-deck]").click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(deck(home(page), "None due")).toHaveCount(0);
  await openKept(page, "deleted");
  const row = top(page).locator("[data-kept-row]").filter({ hasText: "None due" });
  await expect(row).toContainText("Deck. 2 decks inside, 150 cards. Deleted today, kept 30 more days");
  await row.getByRole("button", { name: "Restore None due" }).click();
  await expect(row).toHaveCount(0);
  await page.locator("[data-place=home]").first().click();
  await home(page).locator("[data-expand]").first().click();
  await expect(deck(home(page), "Five due")).toBeVisible();
});

test("archived_and_recently_deleted_sit_at_the_sidebar_s_foot_and_under_you_on_a_phone", async ({ page }) => {
  await page.goto("/");
  for (const [kind, title] of [["archived", "Archived"], ["deleted", "Recently deleted"]] as const) {
    await openKept(page, kind);
    await expect(top(page).getByRole("heading", { level: 1 })).toHaveText(title);
    await page.locator("[data-place=home]").first().click();
  }
  if (wide(page)) {
    await expect(page.locator("[data-sidebar] .foot [data-page-link]")).toHaveText(["Archived", "Recently deleted"]);
  } else {
    await page.locator("[data-place=you]").first().click();
    await expect(top(page).locator("[data-page-link]")).toHaveText(["Archived", "Recently deleted"]);
  }
});

/** Archived or Recently deleted: from the sidebar's foot on the Mac, from You on a phone. */
async function openKept(page: Page, kind: "archived" | "deleted"): Promise<void> {
  if (!wide(page)) await page.locator("[data-place=you]").first().click();
  await page.locator(`[data-page-link=${kind}]`).first().click();
}
