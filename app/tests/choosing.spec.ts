// SPDX-License-Identifier: AGPL-3.0-or-later
// Several decks at once from Home (decision 194), and a collection renamed
// or deleted from its page (decision 195).
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Locator, type Page } from "@playwright/test";
import type { FakeCore } from "../src/core/fake";
import { setTextSize } from "./text-size";

interface Fake {
  createDeck(name: string, collection: string | null): Promise<string>;
  deckNamed(name: string): string;
  moveDecks(ids: string[], parent: string | null, collection: string | null): Promise<void>;
  deleteDecks(ids: string[]): Promise<unknown>;
  setArchived(kind: "deck" | "collection", id: string, archived: boolean): Promise<void>;
  failDeleteCounts(fail: boolean): void;
  failWrites(fail: boolean): void;
  slowWrites(ms: number): void;
}

const home = (page: Page): Locator => page.locator("[data-page=home]");
const top = (page: Page): Locator => page.locator("[data-page]").last();
const words = (page: Page): Locator => home(page).locator("[data-chosen-words]");
const box = (page: Page, name: string): Locator => home(page).getByRole("checkbox", { name, exact: true });
const inHome = (page: Page, name: string): Locator => home(page).locator("[data-deck] [data-name]", { hasText: new RegExp(`^${name}$`) });

/** Home with "Five due" inside "None due", and choosing begun. */
async function choosing(page: Page): Promise<void> {
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.moveDecks([fake.deckNamed("Five due")], fake.deckNamed("None due"), null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(inHome(page, "Five due")).toHaveCount(0);
  await home(page).locator("[data-select]").click();
  await expect(words(page)).toHaveText("Choose decks to sort");
}

/** Deletes `name` as another device would, without the page being told. */
const deletedElsewhere = (page: Page, name: string) =>
  page.evaluate(async (name) => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.deleteDecks([fake.deckNamed(name)]);
  }, name);

/** `count` answers only when told to, by `countNow`. */
const holdCounts = (page: Page, count: "deleteCounts" | "collectionCounts") =>
  page.evaluate((count) => {
    const fake = (window as unknown as { kataFake: Record<string, (asked: unknown) => Promise<unknown>> }).kataFake;
    const real = fake[count]?.bind(fake);
    fake[count] = async (asked) => {
      await new Promise((go) => window.addEventListener("count-now", go, { once: true }));
      return real?.(asked);
    };
  }, count);

/** Lets a held count answer, and the page show what it makes of it. */
const countNow = (page: Page) =>
  page.evaluate(async () => {
    window.dispatchEvent(new Event("count-now"));
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  });

test("several_decks_move_to_a_new_collection_and_choosing_goes_on", async ({ page }) => {
  await choosing(page);
  await expect(home(page).locator("[data-move-chosen]")).toBeDisabled();
  await box(page, "None due").check();
  await box(page, "Forty due").check();
  await expect(words(page)).toHaveText("2 decks chosen");
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.getByRole("dialog", { name: "Move 2 decks" });
  await dialog.getByRole("textbox", { name: "Name a new collection" }).fill("Sorted");
  await dialog.getByRole("button", { name: "Create and move" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(words(page)).toHaveText("2 decks moved to Sorted.");
  await expect(words(page)).toBeFocused();
  await expect(home(page).locator("[data-choose]:checked")).toHaveCount(0);
  // The next ones go to a collection there is.
  await box(page, "One due").check();
  await expect(words(page)).toHaveText("1 deck chosen");
  await home(page).locator("[data-move-chosen]").click();
  await page.getByRole("dialog", { name: "Move One due" }).locator("[data-pick]", { hasText: /^Sorted/ }).click();
  await expect(words(page)).toHaveText("One due moved to Sorted.");
  await home(page).locator("[data-select]").click();
  await expect(home(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await expect(home(page).locator("[data-select]")).toBeFocused();
  await expect(home(page).getByRole("heading", { level: 3, name: "Sorted" })).toBeVisible();
});

test("naming_a_collection_there_is_uses_it", async ({ page }) => {
  await choosing(page);
  await box(page, "Forty due").check();
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.getByRole("dialog", { name: "Move Forty due" });
  await dialog.getByRole("textbox", { name: "Name a new collection" }).fill("  ");
  await dialog.getByRole("button", { name: "Create and move" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Give it a name.");
  await dialog.getByRole("textbox", { name: "Name a new collection" }).fill("Languages");
  await page.keyboard.press("Enter");
  await expect(words(page)).toHaveText("Forty due moved to Languages.");
  await expect(home(page).getByRole("heading", { level: 3, name: "Languages" })).toHaveCount(1);
});

test("a_deck_inside_one_chosen_goes_with_it", async ({ page }) => {
  await choosing(page);
  await home(page).locator("[data-expand]").first().click();
  await box(page, "Five due").check();
  await expect(box(page, "None due")).toHaveJSProperty("indeterminate", true);
  await box(page, "None due").check();
  await expect(words(page)).toHaveText("1 deck chosen");
  await expect(box(page, "Five due")).toBeDisabled();
  await expect(box(page, "Five due")).toBeChecked();
  await expect(box(page, "Five due")).toHaveAccessibleDescription("Goes with None due");
  await box(page, "None due").uncheck();
  await expect(box(page, "Five due")).not.toBeChecked();
});

test("a_collection_s_tick_chooses_every_deck_in_it_folded_or_not", async ({ page }) => {
  await choosing(page);
  const all = home(page).getByRole("checkbox", { name: "Every deck in Languages" });
  await box(page, "One due").check();
  await expect(all).toHaveJSProperty("indeterminate", true);
  await all.check();
  await expect(words(page)).toHaveText("2 decks chosen");
  await home(page).getByRole("checkbox", { name: "Every deck in Not in a collection" }).check();
  await expect(words(page)).toHaveText("3 decks chosen");
  await all.uncheck();
  await expect(words(page)).toHaveText("1 deck chosen");
  await expect(box(page, "Forty due")).toBeChecked();
  // A collection with nothing in it has nothing to choose.
  await expect(home(page).getByRole("checkbox", { name: "Every deck in Medicine" })).toHaveCount(0);
});

test("chosen_decks_are_deleted_with_what_is_inside_and_come_back", async ({ page }) => {
  await choosing(page);
  await box(page, "None due").check();
  await box(page, "One due").check();
  await home(page).locator("[data-delete-chosen]").click();
  const dialog = page.getByRole("dialog", { name: "Delete 2 decks and everything inside?" });
  await expect(dialog).toContainText("1 deck inside, 150 cards and their history go too.");
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(words(page)).toHaveText("2 decks deleted. Recently deleted keeps them for 30 days.");
  await expect(box(page, "None due")).toHaveCount(0);
  await expect(box(page, "Forty due")).toBeVisible();
  const kept = await page.evaluate(async () => (await (window as unknown as { kataFake: { recentlyDeleted(): Promise<{ name: string }[]> } }).kataFake.recentlyDeleted()).map((d) => d.name));
  expect(kept).toEqual(["None due", "One due"]);
});

test("chosen_decks_are_archived_and_a_failure_keeps_them_chosen", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(true));
  await home(page).locator("[data-archive-chosen]").click();
  const dialog = page.getByRole("dialog", { name: "Archive One due?" });
  await dialog.getByRole("button", { name: "Archive" }).click();
  await expect(dialog.getByRole("alert")).toHaveText("Kata couldn't do that. Try again.");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(home(page).locator("[data-archive-chosen]")).toBeFocused();
  await expect(words(page)).toHaveText("1 deck chosen");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failWrites(false));
  await home(page).locator("[data-archive-chosen]").click();
  await dialog.getByRole("button", { name: "Archive" }).click();
  await expect(words(page)).toHaveText("One due archived. Restore it any time from Archived.");
  await expect(box(page, "One due")).toHaveCount(0);
});

test("a_chosen_deck_deleted_elsewhere_drops_out_and_the_rest_can_still_go", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await box(page, "Forty due").check();
  await deletedElsewhere(page, "Forty due");
  await home(page).locator("[data-delete-chosen]").click();
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toContainText("One of those decks has been deleted");
  await expect(words(page)).toHaveText("1 deck chosen");
  await home(page).locator("[data-delete-chosen]").click();
  await expect(page.getByRole("dialog", { name: "Delete One due?" })).toBeVisible();
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveCount(0);
});

test("a_deck_deleted_elsewhere_while_move_to_is_open_leaves_the_rest_to_move", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await box(page, "Forty due").check();
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  await deletedElsewhere(page, "Forty due");
  await dialog.locator("[data-pick]", { hasText: /^Medicine/ }).click();
  await expect(dialog.getByRole("alert")).toContainText("Something here has been deleted");
  await expect(dialog.getByRole("heading")).toHaveText("Move One due");
  await dialog.locator("[data-pick]", { hasText: /^Medicine/ }).click();
  await expect(words(page)).toHaveText("One due moved to Medicine.");
});

test("a_question_whose_every_deck_was_deleted_elsewhere_closes_and_says_so", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  await deletedElsewhere(page, "One due");
  await dialog.getByRole("textbox", { name: "Name a new collection" }).fill("Sorted");
  await dialog.getByRole("button", { name: "Create and move" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveText("Those decks have been deleted, perhaps on another device.");
  await expect(words(page)).toBeFocused();
  await expect(home(page).getByRole("heading", { level: 3, name: "Sorted" })).toHaveCount(0);
});

test("move_to_stays_open_until_a_slow_move_is_made", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(1_500));
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  await dialog.locator("[data-pick]", { hasText: /^Medicine/ }).click();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await expect(dialog).toHaveCount(0, { timeout: 10_000 });
  await expect(words(page)).toHaveText("One due moved to Medicine.");
});

test("deleting_every_deck_still_says_so", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await choosing(page);
  for (const all of await home(page).getByRole("checkbox", { name: /^Every deck in / }).all()) await all.check();
  const chosen = (await words(page).textContent())?.replace(" chosen", "") ?? "";
  await home(page).locator("[data-delete-chosen]").click();
  await page.locator("dialog[data-ask]").getByRole("button", { name: "Delete" }).click();
  await expect(words(page)).toHaveText(`${chosen} deleted. Recently deleted keeps them for 30 days.`);
  await expect(words(page)).toBeFocused();
  await home(page).locator("[data-select]").click();
  await expect(home(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await expect(home(page).locator(":focus")).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("a_slow_count_doesn_t_replace_a_question_asked_since", async ({ page }) => {
  await openCollection(page, "Languages");
  // The count answers only when told to.
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { collectionCounts(id: string): Promise<unknown> } }).kataFake;
    const count = fake.collectionCounts.bind(fake);
    fake.collectionCounts = async (id) => {
      await new Promise((go) => window.addEventListener("count-now", go, { once: true }));
      return count(id);
    };
  });
  await top(page).locator("[data-delete-collection]").click();
  await top(page).locator("[data-rename-collection]").click();
  const dialog = page.getByRole("dialog", { name: "Rename collection" });
  await dialog.getByRole("textbox").fill("Tongues");
  await page.evaluate(async () => {
    window.dispatchEvent(new Event("count-now"));
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  });
  await expect(dialog.getByRole("textbox")).toHaveValue("Tongues");
  await expect(page.locator("dialog[open]")).toHaveCount(1);
});

test("naming_an_archived_collection_makes_no_second_one", async ({ page }) => {
  await choosing(page);
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { collections(): Promise<{ id: string; name: string }[]> } }).kataFake;
    const medicine = (await fake.collections()).find((c) => c.name === "Medicine");
    await fake.setArchived("collection", medicine?.id ?? "", true);
    window.dispatchEvent(new Event("focus"));
  });
  await box(page, "One due").check();
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  const name = dialog.getByRole("textbox", { name: "Name a new collection" });
  await name.fill("medicine");
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("alert")).toHaveText("Medicine is archived. Restore it from Archived first, or give another name.");
  // One in use is found whatever its capitals.
  await name.fill("programming");
  await page.keyboard.press("Enter");
  await expect(words(page)).toHaveText("One due moved to Programming.");
});

test("a_new_collection_s_name_is_read_as_the_core_reads_it", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await home(page).locator("[data-move-chosen]").click();
  const dialog = page.locator("dialog[data-move-dialog]");
  const name = dialog.getByRole("textbox", { name: "Name a new collection" });
  await name.fill("a".repeat(121));
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("alert")).toHaveText("Keep the name to 120 characters or fewer.");
  // A space of another kind around it, as pasted text can have, isn't part of it.
  await name.fill("\u0085Programming\u0085");
  await page.keyboard.press("Enter");
  await expect(words(page)).toHaveText("One due moved to Programming.");
  await expect(home(page).locator("[data-collection] h2, [data-open-collection]").filter({ hasText: "Programming" })).toHaveCount(1);
  // Counted in characters, not in the two units some take.
  await box(page, "Forty due").check();
  await home(page).locator("[data-move-chosen]").click();
  await name.fill("🧠".repeat(120));
  await page.keyboard.press("Enter");
  await expect(words(page)).toHaveText(`Forty due moved to ${"🧠".repeat(120)}.`);
});

test("delete_asks_nothing_it_couldn_t_count", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failDeleteCounts(true));
  await home(page).locator("[data-delete-chosen]").click();
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveText("Kata couldn't count what's in there. Try again.");
  await expect(page.locator("dialog[data-ask]")).toHaveCount(0);
  // It is about those chosen then.
  await box(page, "Forty due").check();
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveCount(0);
});

test("delete_asks_about_the_decks_chosen_once_the_count_comes", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await box(page, "Forty due").check();
  await holdCounts(page, "deleteCounts");
  await home(page).locator("[data-delete-chosen]").click();
  await box(page, "Forty due").uncheck();
  await countNow(page);
  await countNow(page);
  await expect(page.getByRole("dialog", { name: "Delete One due?" })).toBeVisible();
});

test("a_count_that_comes_once_the_page_is_left_asks_nothing", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await holdCounts(page, "deleteCounts");
  await home(page).locator("[data-delete-chosen]").click();
  await home(page).locator("[data-open-collection]").first().click();
  await expect(top(page).locator("[data-delete-collection]")).toBeVisible();
  await countNow(page);
  await expect(page.locator("dialog[open]")).toHaveCount(0);
  // Nor on a collection's page, with one of its decks opened since.
  await holdCounts(page, "collectionCounts");
  await top(page).locator("[data-delete-collection]").click();
  await top(page).locator("[data-deck]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await countNow(page);
  await expect(page.locator("dialog[open]")).toHaveCount(0);
  // Nor on a deck's page, with a review begun over it since: its count is still held.
  await top(page).locator("[data-delete-deck]").click();
  await page.evaluate(() => (document.querySelector("[data-page=deck] [data-mode=review]") as HTMLElement).click());
  await expect(page.locator("[data-review]")).toBeVisible();
  await countNow(page);
  await expect(page.locator("dialog[open]")).toHaveCount(0);
});

test("a_count_that_fails_once_choosing_is_over_says_nothing_of_the_next_ones", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await holdCounts(page, "deleteCounts");
  await home(page).locator("[data-delete-chosen]").click();
  await home(page).locator("[data-select]").click();
  await expect(home(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await home(page).locator("[data-select]").click();
  await box(page, "Forty due").check();
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failDeleteCounts(true));
  await countNow(page);
  await expect(words(page)).toHaveText("1 deck chosen");
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveCount(0);
});

test("a_count_that_comes_during_a_review_asks_nothing", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await holdCounts(page, "deleteCounts");
  await home(page).locator("[data-delete-chosen]").click();
  await page.evaluate(() => (document.querySelector("[data-page=home] [data-review-open]") as HTMLElement).click());
  await expect(page.locator("[data-review]")).toBeVisible();
  await countNow(page);
  await expect(page.locator("dialog[open]")).toHaveCount(0);
  await page.locator("[data-review-close]").click();
  await expect(page.locator("[data-review]")).toHaveCount(0);
  // Nor on a collection's page, with quitting held over it since.
  await home(page).locator("[data-open-collection]").first().click();
  await holdCounts(page, "collectionCounts");
  await top(page).locator("[data-delete-collection]").click();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: FakeCore }).kataFake;
    const { rows } = await fake.browse({ text: "", deck: null }, null, 1);
    fake.failWrites(true);
    for (const row of rows) await fake.review({ card: row.id, key: "front" }, "good", "flip", 1_000);
    void fake.requestQuit();
  });
  await expect(page.locator("dialog[data-quit]")).toBeVisible();
  await countNow(page);
  await expect(page.locator("dialog[open]")).toHaveCount(1);
});

test("focus_stays_in_the_bar_when_every_chosen_deck_is_gone", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await deletedElsewhere(page, "One due");
  await home(page).locator("[data-delete-chosen]").press("Enter");
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveText("Those decks have been deleted, perhaps on another device.");
  await expect(words(page)).toBeFocused();
});

test("a_question_that_can_t_be_counted_again_closes", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").check();
  await box(page, "Forty due").check();
  await home(page).locator("[data-delete-chosen]").click();
  const dialog = page.locator("dialog[data-ask]");
  await expect(dialog).toBeVisible();
  await deletedElsewhere(page, "Forty due");
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.failDeleteCounts(true));
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(home(page).locator("[data-chosen-bar]").getByRole("alert")).toHaveText("Kata couldn't count what's in there. Try again.");
  await expect(inHome(page, "One due")).toHaveCount(0);
  await expect(box(page, "One due")).toBeChecked();
});

test("the_table_s_rows_are_chosen_too", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("kata.home.layout", "table");
  });
  await choosing(page);
  await home(page).locator("[data-expand]").first().click();
  await box(page, "None due").check();
  await expect(box(page, "Five due")).toBeDisabled();
  await expect(words(page)).toHaveText("1 deck chosen");
  // The arrow keys go through one that goes with another, which a press doesn't change.
  await box(page, "None due").focus();
  await page.keyboard.press("ArrowDown");
  await expect(box(page, "Five due")).toBeFocused();
  await page.keyboard.press("Space");
  await expect(box(page, "Five due")).toBeChecked();
  await expect(words(page)).toHaveText("1 deck chosen");
  await page.keyboard.press("ArrowDown");
  await expect(box(page, "One due")).toBeFocused();
});

test("choosing_works_by_keyboard_and_escape_leaves_it", async ({ page }) => {
  await choosing(page);
  await box(page, "One due").focus();
  await page.keyboard.press("Space");
  await expect(words(page)).toHaveText("1 deck chosen");
  await home(page).locator("[data-move-chosen]").focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("dialog[data-move-dialog]")).toBeVisible();
  // Escape closes the question first, and choosing after it.
  await page.keyboard.press("Escape");
  await expect(page.locator("dialog[data-move-dialog]")).toHaveCount(0);
  await expect(words(page)).toHaveText("1 deck chosen");
  await page.keyboard.press("Escape");
  await expect(home(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await expect(home(page).locator("[data-select]")).toBeFocused();
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("the_bar_stands_where_a_phone_s_tabs_do_until_done", async ({ page }) => {
  await choosing(page);
  const phone = (page.viewportSize()?.width ?? 0) < 760;
  const place = page.locator("[data-place=browse]");
  await expect(place).toHaveCount(phone ? 0 : 1);
  await home(page).evaluate((el) => el.scrollTo(0, el.scrollHeight));
  await expect(home(page).locator("[data-chosen-bar]")).toBeInViewport({ ratio: 1 });
  await expect(home(page).locator("[data-select]")).toBeInViewport({ ratio: 1 });
  // A collection's page has its tabs, and coming back goes on choosing.
  await home(page).getByRole("heading", { level: 3, name: "Languages" }).getByRole("button").click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await expect(place).toHaveCount(1);
  await top(page).getByRole("button", { name: /Home/ }).first().click();
  await expect(home(page).locator("[data-chosen-bar]")).toBeVisible();
  await home(page).locator("[data-select]").click();
  await expect(place).toHaveCount(1);
});

test("choosing_has_no_accessibility_faults_and_fits_at_twice_the_text_size", async ({ page }) => {
  await choosing(page);
  await home(page).locator("[data-expand]").first().click();
  await box(page, "None due").check();
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    expect((await new AxeBuilder({ page }).analyze()).violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
  }
  await setTextSize(page, "32px");
  const wider = await home(page).evaluate((el) => el.scrollWidth - el.clientWidth);
  expect(wider).toBeLessThanOrEqual(0);
  for (const name of ["Move to", "Archive", "Delete"]) await expect(home(page).locator("[data-chosen-bar]").getByRole("button", { name })).toBeInViewport({ ratio: 1 });
});

/** Opens the page of the collection called `name`. */
async function openCollection(page: Page, name: string): Promise<void> {
  await page.goto("/?library=stacks");
  await home(page).getByRole("heading", { level: 3, name }).getByRole("button").click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
}

test("a_collection_is_renamed_from_its_page", async ({ page }) => {
  await openCollection(page, "Languages");
  await top(page).locator("[data-rename-collection]").click();
  const dialog = page.getByRole("dialog", { name: "Rename collection" });
  await dialog.getByRole("textbox").fill("Tongues");
  await dialog.getByRole("button", { name: "Rename" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Tongues");
  await expect(top(page).locator("[data-rename-collection]")).toBeFocused();
});

test("deleting_a_collection_can_keep_its_decks", async ({ page }) => {
  await openCollection(page, "Languages");
  await top(page).locator("[data-delete-collection]").click();
  const dialog = page.getByRole("dialog", { name: "Delete Languages?" });
  await expect(dialog).toContainText(/It holds \d+ decks and \d+ cards\./);
  await dialog.getByRole("button", { name: "Keep the decks" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(home(page).getByRole("heading", { level: 3, name: "Languages" })).toHaveCount(0);
  await expect(inHome(page, "One due")).toBeVisible();
});

test("deleting_a_collection_can_take_its_decks_which_come_back_with_it", async ({ page }) => {
  await openCollection(page, "Languages");
  await top(page).locator("[data-delete-collection]").click();
  await page.getByRole("dialog", { name: "Delete Languages?" }).getByRole("button", { name: "Delete everything" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(inHome(page, "One due")).toHaveCount(0);
  await expect(inHome(page, "Forty due")).toBeVisible();
  const lines = await page.evaluate(async () => (await (window as unknown as { kataFake: { recentlyDeleted(): Promise<{ name: string }[]> } }).kataFake.recentlyDeleted()).map((d) => d.name));
  expect(lines).toEqual(["Languages"]);
});

test("deleting_a_collection_says_which_decks_its_page_doesn_t_show", async ({ page }) => {
  await openCollection(page, "Medicine");
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("Five due"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(top(page)).toContainText("Collection, 0 decks");
  await top(page).locator("[data-delete-collection]").click();
  await expect(page.getByRole("dialog", { name: "Delete Medicine?" })).toContainText("It holds 1 deck (1 archived) and 50 cards.");
  // Another device moving a deck in meanwhile doesn't change what was counted.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { collections(): Promise<{ id: string; name: string }[]> } }).kataFake;
    const medicine = (await fake.collections()).find((c) => c.name === "Medicine");
    await fake.moveDecks([fake.deckNamed("One due")], null, medicine?.id ?? "");
    window.dispatchEvent(new Event("focus"));
  });
  await expect(top(page)).toContainText("Collection, 1 deck");
  await expect(page.getByRole("dialog", { name: "Delete Medicine?" })).toContainText("It holds 1 deck (1 archived) and 50 cards.");
});

test("an_empty_collection_is_deleted_without_a_question_about_decks", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.moveDecks([fake.deckNamed("Five due")], null, null);
    window.dispatchEvent(new Event("focus"));
  });
  await home(page).getByRole("heading", { level: 3, name: "Medicine" }).getByRole("button").click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await top(page).locator("[data-delete-collection]").click();
  const dialog = page.getByRole("dialog", { name: "Delete Medicine?" });
  await expect(dialog.getByRole("button")).toHaveText(["Cancel", "Delete"]);
  await dialog.getByRole("button", { name: "Delete" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(home(page).getByRole("heading", { level: 3, name: "Medicine" })).toHaveCount(0);
});

test("a_collection_s_heading_breaks_no_word_and_keeps_its_count_whole", async ({ page }) => {
  // At twice the text size, only names that fit beside the arrow are held to it.
  for (const [width, size] of [[390, "100%"], [390, "200%"], [1130, "100%"], [1280, "100%"]] as const) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/");
    await expect(home(page).locator("[data-section-head]").first()).toBeVisible();
    await setTextSize(page, size);
    await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: Fake & { createCollection(name: string): Promise<string> } }).kataFake;
      for (const name of ["Cardiovascular pharmacology", "Otorhinolaryngology", "Law of the sea"]) await fake.createDeck("Notes", await fake.createCollection(name));
      window.dispatchEvent(new Event("focus"));
    });
    await expect(home(page).locator("[data-section-head]", { hasText: "Cardiovascular" })).toBeVisible();
    for (const choosing of size === "200%" ? [false] : [false, true]) {
      if (choosing) {
        await home(page).locator("[data-select]").click();
        await expect(home(page).locator("[data-choose-all]").first()).toBeVisible();
      }
      const seen = await home(page).locator("[data-section-head]").evaluateAll((heads) => {
        const lines = (el: Element | null, from = 0, to = el?.textContent?.length ?? 0) => {
          const text = document.createTreeWalker(el ?? document.body, NodeFilter.SHOW_TEXT).nextNode() ?? document.body;
          const range = document.createRange();
          range.setStart(text, from);
          range.setEnd(text, to);
          return new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size;
        };
        return heads.map((head) => {
          const name = head.querySelector("[data-open-collection] > span[dir]");
          const count = head.querySelector("[data-section-status]");
          const words = [...(name?.textContent ?? "").matchAll(/\S+/g)].map((word) => ({ word: word[0], lines: lines(name, word.index, word.index + word[0].length) }));
          return { name: name?.textContent ?? "", words, lines: lines(name), count: lines(count), over: Math.max(...[...head.children].map((c) => c.getBoundingClientRect().right)) - head.getBoundingClientRect().right };
        });
      });
      expect(seen.map((s) => s.name)).toEqual(expect.arrayContaining(["Programming", "Otorhinolaryngology", "Law of the sea"]));
      for (const { name, words, lines, count, over } of seen) {
        const at = `${name} at ${String(width)} and ${size}${choosing ? ", choosing" : ""}`;
        // With its tick, this one is wider than the narrowest column.
        const fits = size === "100%" ? !(choosing && name === "Otorhinolaryngology") : ["Languages", "Medicine"].includes(name);
        if (fits) for (const word of words) expect(word.lines, `${word.word} in ${at}`).toBe(1);
        // The count makes way before a name that fits a line of its own is wrapped.
        if (name === "Law of the sea" && size === "100%") expect(lines, at).toBe(1);
        expect(count, `the count of ${at}`).toBe(1);
        expect(over, `${at} runs over`).toBeLessThanOrEqual(0.5);
      }
    }
  }
});

test("a_collection_named_in_one_endless_word_stays_in_its_heading", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-section-head]").first()).toBeVisible();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { createCollection(name: string): Promise<string> } }).kataFake;
    await fake.createDeck("Notes", await fake.createCollection("W".repeat(60)));
    window.dispatchEvent(new Event("focus"));
  });
  const head = home(page).locator("[data-section-head]", { hasText: "WWWW" });
  await expect(head).toBeVisible();
  await home(page).locator("[data-select]").click();
  await expect(head.locator("[data-choose-all]")).toBeVisible();
  const words = await head.locator("[data-open-collection] > span[dir]").evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return range.getBoundingClientRect().right - (el.closest("[data-section-head]")?.getBoundingClientRect().right ?? 0);
  });
  expect(words).toBeLessThanOrEqual(0.5);
  const seen = await head.evaluate((el) => ({ over: Math.max(...[...el.querySelectorAll("*")].map((c) => c.getBoundingClientRect().right)) - el.getBoundingClientRect().right, beside: (el.querySelector("h3")?.getBoundingClientRect().top ?? 0) - (el.querySelector("[data-fold]")?.getBoundingClientRect().bottom ?? 0) }));
  expect(seen.over).toBeLessThanOrEqual(0.5);
  // Its arrow stays on its line.
  expect(seen.beside).toBeLessThan(0);
});

const names = (page: Page) => top(page).locator("[data-choose]").evaluateAll((els) => els.map((el) => el.closest(".item")?.querySelector("[data-name]")?.textContent ?? ""));

/** Languages' page, or that of Spanish verbs with its two neighbours moved inside it. */
async function open(page: Page, where: "collection" | "deck"): Promise<void> {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  // Its top panel reads the day after the decks, and pushes them down as it comes.
  await expect(home(page).locator("[data-ready-day]")).toBeVisible();
  if (where === "collection") {
    await home(page).getByRole("button", { name: "Languages", exact: true }).click();
  } else {
    await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      await fake.moveDecks(["French", "Japanese kana"].map((name) => fake.deckNamed(name)), fake.deckNamed("Spanish verbs"), null);
      window.dispatchEvent(new Event("focus"));
    });
    await expect(inHome(page, "French")).toHaveCount(0);
    await inHome(page, "Spanish verbs").click();
  }
  await expect(top(page)).toHaveAttribute("data-page", where);
  await top(page).locator("[data-select]").click();
  await expect(top(page).locator("[data-chosen-words]")).toHaveText("Choose decks to sort");
}

for (const where of ["collection", "deck"] as const) {
  test(`decks_on_a_${where}_s_page_are_chosen_and_moved_together`, async ({ page }) => {
    await open(page, where);
    const bar = top(page).locator("[data-chosen-bar]");
    // The page's own Archive and Delete wait, so there is one of each.
    await expect(top(page).getByRole("button", { name: "Delete" })).toHaveCount(1);
    await expect(top(page).getByRole("button", { name: "Archive" })).toHaveCount(1);
    await expect(bar).toBeInViewport({ ratio: 1 });
    for (const name of ["French", "Japanese kana"]) await top(page).getByRole("checkbox", { name, exact: true }).check();
    await expect(top(page).locator("[data-chosen-words]")).toHaveText("2 decks chosen");
    await bar.locator("[data-move-chosen]").click();
    const dialog = page.getByRole("dialog", { name: "Move 2 decks" });
    await dialog.locator("[data-new-collection]").fill("Sorted");
    await dialog.getByRole("button", { name: "Create and move" }).click();
    await expect(top(page).locator("[data-chosen-words]")).toHaveText("2 decks moved to Sorted.");
    expect(await names(page)).toEqual(where === "collection" ? ["Spanish verbs"] : []);
    if (where === "deck") await expect(top(page).getByText("No decks inside now.")).toBeVisible();
    // Done, and the page's own are back.
    await top(page).locator("[data-select]").click();
    await expect(bar).toHaveCount(0);
    await expect(top(page).getByRole("button", { name: "Delete" })).toHaveCount(1);
    await top(page).getByRole("button", { name: "Back" }).or(top(page).locator("[data-back]")).first().click();
    await expect(inHome(page, "French")).toBeVisible();
    await expect(home(page).getByRole("button", { name: "Sorted", exact: true })).toBeVisible();
  });

  test(`decks_on_a_${where}_s_page_are_archived_and_deleted_together`, async ({ page }) => {
    await open(page, where);
    await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
    await top(page).locator("[data-archive-chosen]").click();
    await page.getByRole("dialog", { name: "Archive French?" }).getByRole("button", { name: "Archive" }).click();
    await expect(top(page).locator("[data-chosen-words]")).toHaveText("French archived. Restore it any time from Archived.");
    await top(page).getByRole("checkbox", { name: "Japanese kana", exact: true }).check();
    await top(page).locator("[data-delete-chosen]").click();
    await page.getByRole("dialog", { name: "Delete Japanese kana?" }).getByRole("button", { name: "Delete" }).click();
    await expect(top(page).locator("[data-chosen-words]")).toHaveText("Japanese kana deleted. Recently deleted keeps it for 30 days.");
    expect(await names(page)).toEqual(where === "collection" ? ["Spanish verbs"] : []);
  });

  test(`escape_ends_choosing_on_a_${where}_s_page_before_it_goes_back`, async ({ page }) => {
    await open(page, where);
    const tabs = page.locator("[data-tabs]");
    const phone = (page.viewportSize()?.width ?? 0) < 760;
    if (phone) await expect(tabs).toHaveCount(0);
    // From a tick, and from the page itself.
    for (const from of ["tick", "page"]) {
      if (from === "tick") await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
      else {
        await top(page).locator("[data-select]").click();
        await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      }
      await page.keyboard.press("Escape");
      await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
      await expect(top(page)).toHaveAttribute("data-page", where);
      await expect(top(page).locator("[data-select]")).toBeFocused();
    }
    if (phone) await expect(tabs).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(top(page)).toHaveAttribute("data-page", "home");
  });

  test(`select_moves_nothing_on_a_${where}_s_page_and_done_stays_in_reach`, async ({ page }) => {
    await open(page, where);
    // From the page's title, as pressing may scroll it.
    const at = () => top(page).evaluate((el) => (el.querySelector(".item")?.getBoundingClientRect().top ?? NaN) - (el.querySelector("h1")?.getBoundingClientRect().top ?? NaN));
    await top(page).locator("[data-select]").click();
    const before = await at();
    await top(page).locator("[data-select]").click();
    expect(Math.abs((await at()) - before)).toBeLessThan(1);
    // More than fill the screen.
    await page.evaluate(async (where) => {
      const fake = (window as unknown as { kataFake: Fake & { decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; name: string; collection: string }[] }> } }).kataFake;
      const { decks } = await fake.decks({ zone: "UTC", now: Date.now() });
      const spanish = decks.find((deck) => deck.name === "Spanish verbs");
      const made = [];
      for (let i = 0; i < 20; i += 1) made.push(await fake.createDeck(`Extra ${String(i)}`, spanish?.collection ?? null));
      if (where === "deck") await fake.moveDecks(made, spanish?.id ?? null, null);
      window.dispatchEvent(new Event("focus"));
    }, where);
    const last = top(page).getByRole("checkbox", { name: "Extra 9", exact: true });
    await last.scrollIntoViewIfNeeded();
    await last.check();
    await expect(top(page).locator("[data-select]")).toBeInViewport({ ratio: 1 });
    await expect(top(page).locator("[data-chosen-bar]")).toBeInViewport({ ratio: 1 });
  });

  test(`choosing_on_a_${where}_s_page_has_no_accessibility_faults_and_fits_large_text`, async ({ page }) => {
    await open(page, where);
    await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
    const axe = new AxeBuilder({ page });
    if (where === "deck") axe.include("[data-decks-inside]").include("[data-chosen-bar]").include("[data-scope=all]");
    const { violations } = await axe.analyze();
    expect(violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.html).join(" ")}`)).toEqual([]);
    await setTextSize(page, "200%");
    const over = await top(page).evaluate((el) => el.scrollWidth - el.clientWidth);
    expect(over).toBeLessThanOrEqual(0);
    // Room to type in a deck's search, which takes a line of its own for it.
    if (where === "deck") await expect.poll(() => top(page).getByPlaceholder("Search this deck").evaluate((el) => el.clientWidth)).toBeGreaterThan(100);
  });
}

test("an_archived_deck_s_page_offers_no_choosing", async ({ page }) => {
  await open(page, "deck");
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    await fake.setArchived("deck", fake.deckNamed("Spanish verbs"), true);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(top(page).locator("[data-archived-banner]")).toBeVisible();
  await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await expect(top(page).locator("[data-decks-inside]")).toBeVisible();
  await expect(top(page).locator("[data-select]")).toHaveCount(0);
});

test("a_page_with_one_deck_has_nothing_to_choose_among", async ({ page }) => {
  await open(page, "collection");
  for (const name of ["French", "Japanese kana"]) await top(page).getByRole("checkbox", { name, exact: true }).check();
  await top(page).locator("[data-delete-chosen]").click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(top(page).locator("[data-chosen-words]")).toHaveText(/^2 decks deleted/);
  await top(page).locator("[data-select]").click();
  await expect(top(page).locator("[data-select]")).toHaveCount(0);
  // The button is gone with the need for it: the title has the focus.
  await expect(top(page).getByRole("heading", { level: 1 })).toBeFocused();
});

for (const where of ["home", "collection", "deck"] as const) {
  test(`the_bar_is_at_the_screen_s_foot_under_a_short_list_and_nothing_else_moves_on_${where}`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    if (where === "home") {
      await page.goto("/");
      await expect(home(page).locator("[data-deck]").first()).toBeVisible();
    } else {
      await open(page, where);
      await top(page).locator("[data-select]").click();
    }
    // A screen taller than any of the three.
    await page.setViewportSize({ width: page.viewportSize()?.width ?? 0, height: 2400 });
    const phone = (page.viewportSize()?.width ?? 0) < 760;
    // Everything over the first deck, and it, from the page's top. A phone's Home sorts on a line of its own, which goes.
    const places = () =>
      top(page).evaluate((el) => {
        const from = el.getBoundingClientRect().top - el.scrollTop;
        const parts = [...el.querySelectorAll("h1, h2, h3, [data-kind], [data-study], .item")].filter((x) => !x.closest(".side"));
        return parts.slice(0, parts.findIndex((x) => x.matches(".item")) + 1).map((x) => Math.round(x.getBoundingClientRect().top - from));
      }).then((all) => (where === "home" && phone ? all.slice(0, -2) : all));
    const before = await places();
    await top(page).locator("[data-select]").click();
    const bar = top(page).locator("[data-chosen-bar]");
    await expect(bar).toBeVisible();
    expect(await places()).toEqual(before);
    const gap = await bar.evaluate((el) => (el.closest("[data-page]")?.getBoundingClientRect().bottom ?? 0) - el.getBoundingClientRect().bottom);
    expect(Math.round(gap)).toBe(phone ? 0 : 16);
  });
}

for (const where of ["home", "collection", "deck"] as const) {
  test(`select_and_done_keep_the_reader_s_place_on_${where}`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    if (where === "home") {
      await page.goto("/");
      await expect(home(page).locator("[data-deck]").first()).toBeVisible();
    } else {
      await open(page, where);
      await top(page).locator("[data-select]").click();
    }
    await page.evaluate(async (where) => {
      const fake = (window as unknown as { kataFake: Fake & { decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; name: string; collection: string }[] }> } }).kataFake;
      const { decks } = await fake.decks({ zone: "UTC", now: Date.now() });
      const spanish = decks.find((deck) => deck.name === "Spanish verbs");
      const made = [];
      for (let i = 0; i < 20; i += 1) made.push(await fake.createDeck(`Extra ${String(i)}`, spanish?.collection ?? null));
      if (where === "deck") await fake.moveDecks(made, spanish?.id ?? null, null);
      window.dispatchEvent(new Event("focus"));
    }, where);
    const item = top(page).locator(".item", { has: page.getByText("Extra 12", { exact: true }) });
    await expect(item).toBeAttached();
    const select = top(page).locator("[data-select]");
    // Select with the page scrolled a little: it stays scrolled as far.
    const scrolled = await select.evaluate((el) => {
      const pane = el.closest("[data-page]");
      if (!pane) return NaN;
      pane.scrollTop += Math.max(40, el.getBoundingClientRect().top - 300);
      return pane.scrollTop;
    });
    expect(scrolled).toBeGreaterThan(20);
    await select.click();
    await expect(top(page).locator("[data-chosen-bar]")).toBeVisible();
    const settled = () => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await settled();
    expect(Math.abs((await top(page).evaluate((el) => el.scrollTop)) - scrolled)).toBeLessThan(2);
    // Done far down the list, by its button and by Escape: the deck at the top of what is read stays there.
    const at = () => item.evaluate((el) => el.getBoundingClientRect().top);
    for (const way of ["press", "Escape"] as const) {
      if (way === "Escape") await select.click();
      await item.evaluate((el) => {
        const pane = el.closest("[data-page]");
        if (pane) pane.scrollTop += el.getBoundingClientRect().top - 120;
      });
      await settled();
      const before = await at();
      if (way === "press") await select.click();
      else await page.keyboard.press("Escape");
      await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
      await settled();
      expect(Math.abs((await at()) - before), way).toBeLessThan(2);
      await select.scrollIntoViewIfNeeded();
    }
  });
}

test("going_back_from_one_choosing_page_to_another_goes_on_choosing_there", async ({ page }) => {
  await page.goto("/");
  await expect(home(page).locator("[data-deck]").first()).toBeVisible();
  await home(page).locator("[data-select]").click();
  await home(page).getByRole("checkbox", { name: "German", exact: true }).check();
  await home(page).getByRole("button", { name: "Languages", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await top(page).locator("[data-select]").click();
  await top(page).getByRole("button", { name: /Home/ }).first().click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(home(page).locator("[data-chosen-words]")).toHaveText("1 deck chosen");
  const phone = (page.viewportSize()?.width ?? 0) < 760;
  await expect(page.locator("[data-tabs]")).toHaveCount(0);
  await expect(page.locator("[data-place=browse]")).toHaveCount(phone ? 0 : 1);
  await page.keyboard.press("Escape");
  await expect(home(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await expect(page.locator("[data-place=browse]")).toHaveCount(1);
});

test("going_back_to_a_choosing_deck_s_page_escape_ends_choosing_before_the_page", async ({ page }) => {
  await open(page, "deck");
  await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
  await top(page).getByRole("button", { name: "Languages", exact: true }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  // Another deck there, to choose among.
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { decks(day: { zone: string; now: number }): Promise<{ decks: { name: string; collection: string }[] }> } }).kataFake;
    const { decks } = await fake.decks({ zone: "UTC", now: Date.now() });
    await fake.createDeck("Latin", decks.find((deck) => deck.name === "Spanish verbs")?.collection ?? null);
    window.dispatchEvent(new Event("focus"));
  });
  await top(page).locator("[data-select]").click();
  await top(page).getByRole("button", { name: /Spanish verbs/ }).first().click();
  await expect(top(page)).toHaveAttribute("data-page", "deck");
  await expect(top(page).locator("[data-chosen-words]")).toHaveText("1 deck chosen");
  await page.keyboard.press("Escape");
  await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
  await expect(top(page)).toHaveAttribute("data-page", "deck");
});

test("escape_in_a_review_keeps_the_decks_chosen_beneath_it", async ({ page }) => {
  await open(page, "deck");
  await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
  await top(page).locator("[data-study]").getByRole("button", { name: /Start/ }).first().click();
  await expect(page.locator("[data-review]")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("[data-review]")).toHaveCount(0);
  await expect(top(page).locator("[data-chosen-words]")).toHaveText("1 deck chosen");
});

for (const where of ["collection", "deck"] as const) {
  test(`a_${where}_archived_elsewhere_ends_choosing_on_its_page_and_focus_is_kept`, async ({ page }) => {
    await open(page, where);
    await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
    await page.evaluate(async (where) => {
      const fake = (window as unknown as { kataFake: Fake & { decks(day: { zone: string; now: number }): Promise<{ decks: { id: string; name: string; collection: string }[] }> } }).kataFake;
      const { decks } = await fake.decks({ zone: "UTC", now: Date.now() });
      const spanish = decks.find((deck) => deck.name === "Spanish verbs");
      await fake.setArchived(where, (where === "deck" ? spanish?.id : spanish?.collection) ?? "", true);
      window.dispatchEvent(new Event("focus"));
    }, where);
    await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
    await expect(top(page).locator("[data-select]")).toHaveCount(0);
    await expect(top(page).getByRole("heading", { level: 1 })).toBeFocused();
  });
}

/** Spanish verbs' page, choosing among more decks inside it than fill a screen. */
async function openLong(page: Page): Promise<void> {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await open(page, "deck");
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const made = [];
    for (let i = 0; i < 20; i += 1) made.push(await fake.createDeck(`Extra ${String(i)}`, null));
    await fake.moveDecks(made, fake.deckNamed("Spanish verbs"), null);
    window.dispatchEvent(new Event("focus"));
  });
  await expect(top(page).locator("[data-choose]")).toHaveCount(22);
}

/** Two frames on, once an engine has had its own say about the scroll. */
const settled = (page: Page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));

test("done_past_the_last_deck_keeps_what_follows_where_it_is", async ({ page }) => {
  await openLong(page);
  const cards = top(page).getByRole("heading", { name: "Cards", exact: true });
  const row = top(page).locator("[data-card]").first();
  const at = (what: typeof cards) => what.evaluate((el) => el.getBoundingClientRect().top);
  const scrollTo = (what: typeof cards, y: number) =>
    what.evaluate((el, y) => {
      const pane = el.closest("[data-page]");
      if (pane) pane.scrollTop += el.getBoundingClientRect().top - y;
    }, y);
  // The Cards heading the first thing in sight; the cards themselves, with the heading gone by; Progress, likewise.
  for (const [what, y, grows] of [
    [cards, 30, 0],
    [row, -40, 0],
    [top(page).locator("[data-progress] .panel"), 5, 0],
    // The last deck half under the row over the list, whose own heading stays with the screen; the deck itself grows a little.
    [top(page).locator(".inside .item").last(), 5, 14],
  ] as const) {
    if (!(await top(page).locator("[data-chosen-bar]").isVisible())) await top(page).locator("[data-select]").click();
    await scrollTo(what, y);
    await settled(page);
    const before = await at(what);
    await page.keyboard.press("Escape");
    await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
    await settled(page);
    expect(Math.abs((await at(what)) - before), String(y)).toBeLessThan(grows + 2);
  }
});

for (const asking of [false, true]) {
  test(`a_deck_archived_elsewhere_ends_choosing_with_the_reader_s_place_kept${asking ? "_as_a_question_is_open" : ""}`, async ({ page }) => {
    await openLong(page);
    await top(page).getByRole("checkbox", { name: "Extra 12", exact: true }).check();
    // Among the decks, then past them with the question open, whose own heading is no place on the page.
    const item = asking ? top(page).locator("[data-card]").nth(5) : top(page).locator(".item", { has: page.getByText("Extra 12", { exact: true }) });
    await item.evaluate((el) => {
      const pane = el.closest("[data-page]");
      if (pane) pane.scrollTop += el.getBoundingClientRect().top - 120;
    });
    if (asking) {
      await top(page).locator("[data-move-chosen]").click();
      await expect(page.locator("dialog[data-move-dialog]")).toBeVisible();
    }
    await settled(page);
    const at = () => item.evaluate((el) => el.getBoundingClientRect().top);
    const before = await at();
    await page.evaluate(async () => {
      const fake = (window as unknown as { kataFake: Fake }).kataFake;
      await fake.setArchived("deck", fake.deckNamed("Spanish verbs"), true);
      window.dispatchEvent(new Event("focus"));
    });
    await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
    await settled(page);
    expect(Math.abs((await at()) - before)).toBeLessThan(2);
  });
}

test("a_deck_deleted_elsewhere_ends_choosing_for_good_and_focus_is_kept", async ({ page }) => {
  await open(page, "deck");
  await top(page).getByRole("checkbox", { name: "French", exact: true }).check();
  const id = await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake & { deleteDecks(ids: readonly string[]): Promise<unknown> } }).kataFake;
    const id = fake.deckNamed("Spanish verbs");
    await fake.deleteDecks([id]);
    window.dispatchEvent(new Event("focus"));
    return id;
  });
  const title = top(page).getByRole("heading", { level: 1 });
  await expect(title).toHaveText("Deck not found");
  await expect(title).toBeFocused();
  await page.evaluate(async (id) => {
    const fake = (window as unknown as { kataFake: { restoreDeleted(what: { kind: string; id: string }): Promise<void> } }).kataFake;
    await fake.restoreDeleted({ kind: "deck", id });
    window.dispatchEvent(new Event("focus"));
  }, id);
  await expect(title).toHaveText("Spanish verbs");
  await expect(top(page).locator("[data-chosen-bar]")).toHaveCount(0);
});
