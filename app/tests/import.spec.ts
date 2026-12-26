// SPDX-License-Identifier: AGPL-3.0-or-later
// Importing: choose or paste, read the plan, import with Stop, and the
// summary. The stand-in core makes up a package's plan by its file's name
// and writes one batch each time the screen asks how it's going.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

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

async function importAll(page: Page, label: string): Promise<void> {
  await top(page).getByRole("button", { name: label }).click();
  await expect(top(page).locator("[data-import-summary]")).toBeVisible();
}

test("importing_a_package_shows_its_plan_then_imports", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  const plan = top(page).locator("[data-plan-summary]");
  await expect(plan.locator("[data-count=cards]")).toHaveText("24");
  await expect(plan.locator("[data-count=decks]")).toHaveText("3");
  await expect(top(page).locator("[data-left-out] [data-skipped=imageOcclusion]")).toContainText("image occlusion");
  await expect(top(page).locator("[data-where]")).toContainText("Made-up anatomy › Bones");
  await importAll(page, "Import 24 cards");
  const summary = top(page).locator("[data-import-summary=done]");
  await expect(summary.locator("[data-count=added]")).toHaveText("24");
  await expect(summary.locator("[data-not-kept]")).toContainText("heartbeat.mp3");
  await expect(summary.locator("[data-not-kept]")).toContainText("missing-diagram.png");
  await summary.getByRole("button", { name: "Done" }).click();
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await expect(page.locator("[data-page=home] [data-deck] [data-name]", { hasText: /^Made-up anatomy$/ })).toBeVisible();
});

test("the_plan_shows_before_and_after", async ({ page }) => {
  await openImport(page);
  await choose(page, "made-up anatomy.apkg");
  const examples = top(page).locator("[data-examples]");
  await expect(examples.locator("[data-before]")).toContainText("\\(a^2 + b^2\\)");
  await expect(examples.locator("[data-after]")).toContainText("What is $a^2 + b^2$?");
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
  await importAll(page, "Import 24 cards");
  await top(page).getByRole("button", { name: "Done" }).click();
  await page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: { collections(): Promise<{ id: string; name: string }[]>; setArchived(kind: string, id: string, archived: boolean): Promise<void> } }).kataFake;
    const made = (await fake.collections()).find((c) => c.name === "made-up anatomy");
    if (made === undefined) throw new Error("the import made no collection");
    await fake.setArchived("collection", made.id, true);
  });
  await page.locator("[data-page=home]").getByRole("button", { name: "New", exact: true }).click();
  await page.getByRole("menuitem", { name: "Import…" }).click();
  await choose(page, "made-up anatomy.apkg");
  await expect(top(page).locator("[data-where]")).toContainText("Into made-up anatomy, a collection already here.");
  await expect(top(page).locator("[data-comes-back]")).toHaveText("Importing restores made-up anatomy from Archived.");
  await importAll(page, "Add 2, update 3");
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
  await expect(go).toHaveText("Add 2, update 3");
  await again.locator("[data-way=readAgain]").click();
  await expect(go).toHaveText("Add 2, read 21 again");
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
  await expect(summary.locator("[data-stopped]")).toContainText("Add new only");
  await expect(summary.locator("[data-count=added]")).toHaveText("500");
});

test("pasted_text_becomes_cards", async ({ page }) => {
  await openImport(page);
  await top(page).locator("[data-paste]").click();
  await top(page).locator("[data-paste-text]").fill("mitochondria\tmakes the cell's energy\nribosome\tbuilds proteins\nribosome\tbuilds proteins");
  await top(page).locator("[data-read-paste]").click();
  await expect(top(page).locator("[data-plan-summary] [data-count=cards]")).toHaveText("2");
  await expect(top(page).locator("[data-columns] [data-role]")).toHaveCount(2);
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
