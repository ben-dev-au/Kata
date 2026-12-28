// SPDX-License-Identifier: AGPL-3.0-or-later
// Importing: choose or paste, read the plan, import with Stop, and the
// summary. The stand-in core makes up a package's plan by its file's name
// and writes one batch each time the screen asks how it's going.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";
import { setTextSize } from "./text-size";

interface Fake {
  pauseImportAfter(batches: number): void;
}

function top(page: Page): Locator {
  return page.locator("[data-page]").last();
}

async function openImport(page: Page): Promise<void> {
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await page.locator("[data-page=home]").getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "Import…" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "import");
}

async function choose(page: Page, name: string, text = "made-up bytes"): Promise<void> {
  await top(page).locator("[data-choose-file]").setInputFiles({ name, mimeType: "application/octet-stream", buffer: Buffer.from(text) });
}

/** A deck's row in the import's table; "" is the row for everything. */
function row(page: Page, path: string): Locator {
  return top(page).locator(`[data-import-table] [data-row="${path}"]`);
}

/** Opens a row's menu for `column` and picks a line of it. */
async function setBy(page: Page, at: Locator, column: string, option: string): Promise<void> {
  await at.locator(`[data-cell=${column}]`).click();
  await page.locator(`[data-row-menu=${column}] [data-option="${option}"]`).click();
  await expect(page.locator("[data-row-menu]")).toHaveCount(0);
}

/** Names a new collection for a row's decks. */
async function nameCollection(page: Page, at: Locator, name: string): Promise<void> {
  await at.locator("[data-cell=collection]").click();
  const typed = page.locator("[data-row-menu=collection]").getByRole("textbox", { name: "Name a new collection" });
  await typed.fill(name);
  await typed.press("Enter");
  await expect(page.locator("[data-row-menu]")).toHaveCount(0);
}

async function importAll(page: Page, label: string): Promise<void> {
  await top(page).getByRole("button", { name: label }).click();
  await expect(top(page).locator("[data-import-summary]")).toBeVisible();
}

test("importing_a_package_shows_its_plan_then_imports", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  const plan = top(page).locator("[data-plan-summary]");
  await expect(plan.locator("[data-count=cards]")).toHaveText("24");
  await expect(row(page, "Made-up anatomy")).toBeVisible();
  await expect(row(page, "Made-up anatomy/Bones").locator("[data-row-cards]")).toHaveText("8");
  await top(page).locator("[data-left-out] summary").click();
  await expect(top(page).locator("[data-left-out] [data-skipped=imageOcclusion]")).toContainText("image occlusion");
  await importAll(page, "Import 24 cards");
  const summary = top(page).locator("[data-import-summary=done]");
  await expect(summary.locator("[data-count=added]")).toHaveText("24");
  await expect(summary.locator("[data-not-kept]")).toContainText("heartbeat.mp3");
  await expect(summary.locator("[data-not-kept]")).toContainText("missing-diagram.png");
  await summary.getByRole("button", { name: "Done" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(page.locator("[data-page=home] [data-deck] [data-name]", { hasText: /^Made-up anatomy$/ })).toBeVisible();
});

test("a_choice_holds_for_all_inside_and_one_further_in_holds_over_it", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await setBy(page, row(page, "Made-up anatomy"), "kind", "typed");
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  const cards = top(page).locator("[data-card-row]");
  await expect(cards.first().locator("[data-cell=kind]")).toHaveText("Typed");
  await setBy(page, cards.first(), "kind", "reversed");
  await expect(cards.first().locator("[data-cell=kind]")).toHaveText("Reversed");
  await expect(row(page, "Made-up anatomy/Muscles").locator("[data-cell=kind]")).toContainText("Typed");
  // The way back says what it goes back to.
  await cards.first().locator("[data-cell=kind]").click();
  await page.locator("[data-row-menu] [data-option=follow]").click();
  await expect(cards.first().locator("[data-cell=kind]")).toHaveText("Typed");
});

test("a_deck_left_out_stays_out_and_a_card_ticked_in_it_comes_in", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  const bones = row(page, "Made-up anatomy/Bones");
  await bones.locator("[data-tick-row]").click();
  await expect(top(page).locator("[data-import-go]")).toHaveText("Import 16 cards");
  await expect(bones.locator("[data-cell=kind]")).toBeDisabled();
  await bones.locator("[data-open-deck]").click();
  await top(page).locator("[data-card-row] [data-tick-row]").first().click();
  await expect(top(page).locator("[data-import-go]")).toHaveText("Import 17 cards");
  await expect(bones.locator("[data-tick-row]")).toHaveJSProperty("indeterminate", true);
  await importAll(page, "Import 17 cards");
  await expect(top(page).locator("[data-import-summary] [data-count=added]")).toHaveText("17");
});

test("decks_go_to_collections_of_their_own_and_each_opens_when_done", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await setBy(page, row(page, "Made-up anatomy/Bones"), "collection", "Bones");
  await setBy(page, row(page, "Made-up anatomy/Muscles"), "collection", "Medicine");
  await expect(row(page, "Made-up anatomy/Bones").locator("[data-cell=collection]")).toContainText("Bones");
  await importAll(page, "Import 24 cards");
  await top(page).getByRole("button", { name: "Open Bones" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await expect(top(page).getByRole("heading", { level: 1 })).toContainText("Bones");
});

test("decks_come_in_to_no_collection_until_one_is_chosen", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  for (const path of ["", "Made-up anatomy", "Made-up anatomy/Bones"]) await expect(row(page, path).locator("[data-cell=collection]")).toHaveText("Not in a collection");
  // One chosen for everything, and taken back for one deck.
  await nameCollection(page, row(page, ""), "Body");
  await expect(row(page, "Made-up anatomy/Bones").locator("[data-cell=collection]")).toContainText("Body");
  await setBy(page, row(page, "Made-up anatomy/Bones"), "collection", "nowhere");
  await expect(row(page, "Made-up anatomy/Bones").locator("[data-cell=collection]")).toHaveText("Not in a collection");
  await setBy(page, row(page, ""), "collection", "nowhere");
  await expect(row(page, "Made-up anatomy").locator("[data-cell=collection]")).toHaveText("Not in a collection");
  await importAll(page, "Import 24 cards");
  const names = await page.evaluate(async () => (await (window as unknown as { kataFake: { collections(): Promise<{ name: string }[]> } }).kataFake.collections()).map((c) => c.name));
  expect(names).not.toContain("made-up anatomy");
  expect(names).not.toContain("Body");
  await top(page).getByRole("button", { name: "Open Not in a collection" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "collection");
  await expect(top(page).locator("[data-deck] [data-name]", { hasText: /^Made-up anatomy$/ })).toBeVisible();
});

test("a_collection_named_in_the_table_keeps_to_the_rule_for_names", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await row(page, "").locator("[data-cell=collection]").click();
  const menu = page.locator("[data-row-menu=collection]");
  const typed = menu.getByRole("textbox", { name: "Name a new collection" });
  await typed.fill("a".repeat(121));
  await typed.press("Enter");
  await expect(menu.getByRole("alert")).toHaveText("Keep the name to 120 characters or fewer.");
  // Counted in characters, and without the space of any kind around it.
  await typed.fill(`\u0085${"🧠".repeat(120)}`);
  await expect(menu.getByRole("alert")).toHaveCount(0);
  await typed.press("Enter");
  await expect(menu).toHaveCount(0);
  await expect(row(page, "").locator("[data-cell=collection]")).toHaveText(`${"🧠".repeat(120)} New`);
});

test("a_tag_added_to_a_deck_shows_on_its_cards_and_one_unticked_goes", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  const all = row(page, "");
  await all.locator("[data-cell=tags]").click();
  const menu = page.locator("[data-row-menu=tags]");
  await menu.locator("[data-add-tag]").fill("term-1");
  await menu.locator("[data-add-tag]").press("Enter");
  await expect(menu.getByText("Added here")).toBeVisible();
  await menu.getByRole("checkbox", { name: "hard" }).uncheck();
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(all.locator("[data-cell=tags]")).toBeFocused();
  await expect(all.locator("[data-cell=tags]")).toContainText("term-1");
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  const card = top(page).locator("[data-card-row]").first();
  await expect(card.locator("[data-cell=tags]")).toContainText("term-1");
  await expect(card.locator("[data-cell=tags]")).not.toContainText("hard");
});

test("a_card_shows_how_it_will_look", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  await top(page).locator("[data-look]").filter({ hasText: "longest" }).click();
  await expect(top(page).locator("[data-card-look]")).toContainText("The femur is the longest bone.");
  await top(page).locator("[data-card-look]").getByRole("button", { name: "Close" }).click();
  await expect(top(page).locator("[data-card-look]")).toHaveCount(0);
});

test("an_image_occlusion_note_comes_in_as_a_picture_card_and_stays_one", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  // Its row, in the top deck, open from the start.
  const card = top(page).locator("[data-card-row]").filter({ hasText: "Made-up question 7" });
  await expect(card.locator("[data-cell=kind]")).toHaveText("Picture");
  await expect(card.locator("[data-cell=kind]")).toBeDisabled();
  await setBy(page, row(page, ""), "kind", "typed");
  await expect(card.locator("[data-cell=kind]")).toHaveText("Picture");
  await card.locator("[data-look]").click();
  await expect(top(page).locator("[data-card-look]")).toContainText("Made-up question 7");
  await expect(top(page).locator("[data-look-images]")).toContainText("once it's imported");
  // The picture is still in the file, so there is nothing to zoom.
  await expect(top(page).getByRole("button", { name: "Zoom in" })).toHaveCount(0);
});

test("a_phone_shows_there_are_more_columns_and_steps_through_them", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  const table = top(page).locator("[data-import-table]");
  const more = table.getByRole("button", { name: "Show more columns" });
  const back = table.getByRole("button", { name: "Show the columns before" });
  await expect(table).toBeVisible();
  if ((page.viewportSize()?.width ?? 0) >= 760) {
    await expect(more).toHaveCount(0);
    return;
  }
  await expect(more).toBeVisible();
  await expect(back).toHaveCount(0);
  for (let steps = 0; (await more.count()) > 0 && steps < 8; steps += 1) {
    const from = await table.getByRole("table").evaluate((el) => el.scrollLeft);
    await more.click();
    await expect.poll(() => table.getByRole("table").evaluate((el) => el.scrollLeft)).toBeGreaterThan(from + 20);
    // Wait out the glide.
    await expect.poll(async () => {
      const at = await table.getByRole("table").evaluate((el) => el.scrollLeft);
      await page.waitForTimeout(80);
      return (await table.getByRole("table").evaluate((el) => el.scrollLeft)) - at;
    }).toBe(0);
  }
  // At the end: the last column in full, and only the way back.
  await expect(more).toHaveCount(0);
  await expect(back).toBeVisible();
  const [head, frame] = [await table.getByRole("columnheader", { name: "Tags" }).boundingBox(), await table.boundingBox()];
  const pinned = await table.getByRole("columnheader", { name: "Deck" }).boundingBox();
  if (!head || !frame || !pinned) throw new Error("the table has no box");
  expect(head.x).toBeGreaterThanOrEqual(pinned.x + pinned.width - 1);
  expect(head.x + head.width).toBeLessThanOrEqual(frame.x + frame.width + 1);
});

test("a_file_imported_again_starts_as_it_was_left", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await setBy(page, row(page, "Made-up anatomy/Bones"), "kind", "typed");
  await importAll(page, "Import 24 cards");
  await top(page).getByRole("button", { name: "Import another file" }).click();
  await choose(page, "made-up anatomy.apkg");
  await expect(top(page).locator("[data-recalled]")).toContainText("Set as you had it last time.");
  await expect(row(page, "Made-up anatomy/Bones").locator("[data-cell=kind]")).toHaveClass(/set/);
  await top(page).getByRole("button", { name: "Start fresh" }).click();
  await expect(top(page).locator("[data-recalled]")).toHaveCount(0);
  await expect(row(page, "Made-up anatomy/Bones").locator("[data-cell=kind]")).not.toHaveClass(/set/);
});

/** The made-up package imported once, then chosen again. */
async function chooseAgain(page: Page): Promise<Locator> {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await importAll(page, "Import 24 cards");
  await top(page).getByRole("button", { name: "Import another file" }).click();
  await choose(page, "made-up anatomy.apkg");
  const again = top(page).locator("[data-again]");
  await expect(again).toBeVisible();
  return again;
}

test("importing_again_into_an_archived_collection_says_it_restores_it_then_does", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await nameCollection(page, row(page, ""), "Body");
  await importAll(page, "Import 24 cards");
  await top(page).getByRole("button", { name: "Done" }).click();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { collections(): Promise<{ id: string; name: string }[]>; setArchived(kind: string, id: string, archived: boolean): Promise<void> } }).kataFake;
    const made = (await fake.collections()).find((c) => c.name === "Body");
    if (made === undefined) throw new Error("the import made no collection");
    await fake.setArchived("collection", made.id, true);
  });
  await page.locator("[data-page=home]").getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "Import…" }).click();
  await choose(page, "made-up anatomy.apkg");
  await expect(row(page, "").locator("[data-cell=collection]")).toContainText("Body");
  await expect(top(page).locator("[data-comes-back]")).toHaveText("Importing restores Body from Archived.");
  await importAll(page, "Add 2, update 2");
  await top(page).getByRole("button", { name: "Done" }).click();
  await expect(page.locator("[data-page=home] [data-deck] [data-name]", { hasText: /^Made-up anatomy$/ }).first()).toBeVisible();
  const archived = await page.evaluate(() => (window as unknown as { kataFake: { archived(): Promise<unknown[]> } }).kataFake.archived());
  expect(archived).toEqual([]);
});

test("a_matching_file_asks_how_to_bring_it_in", async ({ page }) => {
  const again = await chooseAgain(page);
  await expect(again.locator("[data-way]")).toHaveCount(4);
  await expect(again.locator("[data-way=update]")).toHaveAttribute("aria-pressed", "true");
  const plan = top(page).locator("[data-plan-summary]");
  await expect(plan.locator("[data-count=added]")).toHaveText("2");
  await expect(plan.locator("[data-count=changed]")).toHaveText("3");
  await expect(plan.locator("[data-count=same]")).toHaveText("19");
});

test("changing_the_way_in_updates_the_counts", async ({ page }) => {
  const again = await chooseAgain(page);
  const go = top(page).locator("[data-import-go]");
  await expect(go).toHaveText("Add 2, update 2");
  await again.locator("[data-way=readAgain]").click();
  await expect(go).toHaveText("Add 2, read 21 again");
  // One changed in the file was edited here: only Replace writes it.
  await again.locator("[data-way=replace]").click();
  await expect(go).toHaveText("Add 2, update 3");
  await again.locator("[data-way=addNewOnly]").click();
  await expect(again.locator("[data-way=addNewOnly]")).toHaveAttribute("aria-pressed", "true");
  await expect(again.locator("[data-way=update]")).toHaveAttribute("aria-pressed", "false");
  await expect(go).toHaveText("Add 2 cards");
  await importAll(page, "Add 2 cards");
  await expect(top(page).locator("[data-import-summary] [data-count=added]")).toHaveText("2");
});

test("stop_leaves_whole_batches_and_says_so", async ({ page }) => {
  await openImport(page);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.pauseImportAfter(1));
  await choose(page, "large made-up deck.apkg");
  await top(page).getByRole("button", { name: "Import 1,200 cards" }).click();
  await expect(top(page).locator("[data-import-progress]")).toHaveText("Adding cards… 500 of 1,200");
  await top(page).locator("[data-import-stop]").click();
  const summary = top(page).locator("[data-import-summary=stopped]");
  await expect(summary.locator("[data-stopped]")).toContainText("500 of 1,200 cards came in, each one whole");
  await expect(summary.locator("[data-stopped]")).toContainText("import the same file again");
  await expect(summary.locator("[data-count=added]")).toHaveText("500");
});

test("pasted_text_becomes_cards", async ({ page }) => {
  await openImport(page);
  await top(page).locator("[data-paste]").click();
  await top(page).locator("[data-paste-text]").fill("mitochondria\tmakes the cell's energy\nribosome\tbuilds proteins\nribosome\tbuilds proteins");
  await top(page).locator("[data-read-paste]").click();
  await expect(top(page).locator("[data-plan-summary] [data-count=cards]")).toHaveText("2");
  await expect(top(page).locator("[data-columns] [data-role]")).toHaveCount(2);
  await top(page).locator("[data-left-out] summary").click();
  await expect(top(page).locator("[data-left-out] [data-skipped=repeat]")).toContainText("1 row the same as one above");
  await importAll(page, "Import 2 cards");
  await top(page).getByRole("button", { name: "Done" }).click();
  await expect(page.locator("[data-page=home] [data-deck] [data-name]", { hasText: /^Text$/ })).toBeVisible();
});

test("a_file_that_cant_be_read_says_what_to_do", async ({ page }) => {
  await openImport(page);
  await choose(page, "damaged deck.apkg");
  const problem = top(page).locator("[data-import-problem]");
  await expect(problem).toContainText("This file is damaged and can't be read");
  await expect(problem).toContainText("Export it again from the app it came from, then choose the new file.");
  await choose(page, "holiday photo.heic");
  await expect(problem).toContainText("Kata can't read this kind of file. Choose an Anki package (.apkg or .colpkg)");
  // Still on the first step, ready for another file.
  await expect(top(page).locator("[data-choose-file]")).toBeAttached();
});

test("show_all_opens_a_long_fields_text_as_text", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await importAll(page, "Import 24 cards");
  await top(page).getByRole("button", { name: "Done" }).click();
  await page.keyboard.press("ControlOrMeta+2");
  await expect(top(page)).toHaveAttribute("data-page", "browse");
  await page.locator("[data-page=browse]").getByRole("searchbox", { name: "Search cards" }).fill("heart's chambers");
  const row = top(page).locator("[data-card-list] [data-card]", { hasText: "What are the heart's chambers?" });
  await expect(top(page).locator("[data-card-list] [data-card]")).toHaveCount(1);
  await row.click();
  await expect(top(page)).toHaveAttribute("data-page", "card");
  await expect(top(page)).toContainText("The heart has four chambers.");
  await top(page).getByRole("link", { name: "Show all" }).click();
  const sheet = page.locator("[data-text-sheet]");
  await expect(sheet).toBeVisible();
  await expect(sheet.locator("[data-text]")).toContainText("Made-up paragraph 40 about the heart's chambers and valves.");
  await sheet.getByRole("button", { name: "Close" }).click();
  await expect(sheet).toHaveCount(0);
});

test("done_leaves_settings_on_a_mac_as_back_does", async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) < 760, "a phone goes back to the list");
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await openTopic(page, "import");
  await top(page).locator("[data-paste]").click();
  await top(page).locator("[data-paste-text]").fill("one\tun\ntwo\tdeux");
  await top(page).locator("[data-read-paste]").click();
  await top(page).getByRole("button", { name: /^Import 2 cards/ }).click();
  await top(page).getByRole("button", { name: "Done" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
});

test("a_deck_many_levels_in_still_shows_its_name", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up deep.apkg");
  let path = "Made-up anatomy/Muscles";
  for (let level = 3; level <= 12; level += 1) {
    await row(page, path).locator("[data-open-deck]").click();
    path += `/Made-up level ${String(level)}`;
    await expect(row(page, path)).toBeVisible();
  }
  const phone = (page.viewportSize()?.width ?? 0) < 760;
  if (phone) await page.setViewportSize({ width: 320, height: 640 });
  const name = row(page, path).locator("[data-open-deck] b");
  await expect.poll(async () => (await name.boundingBox())?.width ?? 0).toBeGreaterThan(40);
});

test("the_table_fits_the_page_at_twice_the_text_size", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  if ((page.viewportSize()?.width ?? 0) < 760) await page.setViewportSize({ width: 320, height: 640 });
  await setTextSize(page, "200%");
  await expect(row(page, "Made-up anatomy/Bones")).toBeVisible();
  // Once the page has slid in.
  await expect.poll(() => top(page).evaluate((el) => el.getBoundingClientRect().left - (el.parentElement?.getBoundingClientRect().left ?? 0))).toBe(0);
  // The table scrolls inside itself; the page doesn't go sideways.
  const over = await top(page).evaluate((el) => {
    const edge = document.documentElement.clientWidth;
    return [...el.querySelectorAll("*")].filter((x) => x.closest("[data-import-table] .scroll, .visually-hidden") === null && x.getBoundingClientRect().right > edge + 1).map((x) => `${x.tagName}.${x.className.toString()}`);
  });
  expect(over).toEqual([]);
  const name = await row(page, "Made-up anatomy/Bones").locator("[data-open-deck] b").boundingBox();
  expect(name?.width ?? 0).toBeGreaterThan(60);
});

test("words_selected_in_a_menu_past_its_edge_leave_it_open", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  await row(page, "").locator("[data-cell=tags]").click();
  const menu = page.locator("[data-row-menu=tags]");
  await menu.locator("[data-add-tag]").fill("term-1");
  const field = await menu.locator("[data-add-tag]").boundingBox();
  if (field === null) throw new Error("the field has no box");
  await page.mouse.move(field.x + field.width / 2, field.y + field.height / 2);
  await page.mouse.down();
  await page.mouse.move(4, 4, { steps: 4 });
  await page.mouse.up();
  await expect(menu).toBeVisible();
  await expect(menu.locator("[data-add-tag]")).toHaveValue("term-1");
  await page.mouse.click(4, 4);
  await expect(menu).toHaveCount(0);
});

test("focus_goes_on_when_what_held_it_is_gone", async ({ page }) => {
  await openImport(page);
  await choose(page, "large made-up deck.apkg");
  // A tag added and unticked again: its line goes.
  await row(page, "").locator("[data-cell=tags]").click();
  const menu = page.locator("[data-row-menu=tags]");
  await menu.locator("[data-add-tag]").fill("term-1");
  await menu.locator("[data-add-tag]").press("Enter");
  await menu.getByRole("checkbox", { name: "term-1" }).focus();
  await page.keyboard.press("Space");
  await expect(menu.getByRole("checkbox", { name: "term-1" })).toHaveCount(0);
  await expect(menu.getByRole("heading")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  // The last of a deck's cards: the button that showed them goes.
  await row(page, "Made-up anatomy/Bones").locator("[data-open-deck]").click();
  const cards = top(page).locator("[data-card-row]");
  const more = top(page).locator("[data-more-cards]").first();
  // The top deck, open from the start, shows 50 of its own below.
  for (const [shown, now] of [[50, 150], [150, 250], [250, 350], [350, 400]] as const) {
    await expect(cards).toHaveCount(50 + shown);
    await more.click();
    await expect(cards).toHaveCount(50 + now);
    await expect(cards.nth(shown).locator("[data-look]")).toBeFocused();
  }
  // A card's look, closed.
  await cards.nth(1).locator("[data-look]").click();
  await top(page).locator("[data-card-look]").getByRole("button", { name: "Close" }).click();
  await expect(cards.nth(1).locator("[data-look]")).toBeFocused();
});
