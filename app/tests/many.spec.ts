// SPDX-License-Identifier: AGPL-3.0-or-later
// Many cards at once over the made-up library: a table where Enter goes
// down and Tab across, rows pasted from a spreadsheet, and Add keeping the
// rows that aren't ready yet.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
  browse(query: { text: string; state: null; deck: string | null }, after: null, limit: number): Promise<{ rows: { id: string }[] }>;
  cardForEdit(id: string): Promise<{ kind: string; front: string; back: string } | null>;
  slowWrites(ms: number): void;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function cell(page: Page, row: number, key: string): Locator {
  return top(page).locator(`[data-row="${String(row)}"] [data-cell="${key}"] [data-value]`);
}

async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

/** A deck called Capitals, its page open, then New card's Many cards. */
async function manyCards(page: Page): Promise<void> {
  await page.goto("/?library=empty");
  await page.waitForFunction(() => "kataFake" in window);
  await page.evaluate(async () => {
    await (window as unknown as { kataFake: Fake }).kataFake.createDeck("Capitals", null);
    window.dispatchEvent(new Event("focus"));
  });
  await page.locator("[data-page=home] [data-deck]").first().click();
  await still(page);
  await top(page).getByRole("button", { name: "Add card", exact: true }).click();
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("New card");
  // The page slides in: a click while it moves can land beside its target.
  await still(page);
  await top(page).getByRole("button", { name: "Many cards" }).click();
  await expect(cell(page, 0, "front")).toBeVisible();
  await still(page);
}

/** The cards in the library, front and back, in no set order. */
async function stored(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const fake = (window as unknown as { kataFake: Fake }).kataFake;
    const rows = (await fake.browse({ text: "", state: null, deck: null }, null, 100)).rows;
    const cards = await Promise.all(rows.map((r) => fake.cardForEdit(r.id)));
    return cards.map((c) => `${c?.front ?? ""} / ${c?.back ?? ""}`).sort();
  });
}

/** Paste `text` into the cell being edited, as the clipboard would. */
async function pasteText(page: Page, text: string): Promise<void> {
  await top(page).locator("[data-cell] .cm-content").evaluate((content, text) => {
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [], types: ["text/plain"], getData: (type: string) => (type === "text/plain" ? text : "") } });
    content.dispatchEvent(event);
  }, text);
}

/** Paste a small PNG into the cell being edited. */
async function pasteImage(page: Page): Promise<void> {
  await top(page).locator("[data-cell] .cm-content").evaluate((content) => {
    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [new File([png], "chart.png", { type: "image/png" })], types: ["Files"], getData: () => "" } });
    content.dispatchEvent(event);
  });
}

test("enter_goes_down_the_questions", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "front").click();
  await page.keyboard.type("Capital of Peru?");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Capital of Chile?");
  await page.keyboard.press("Enter");
  await expect(cell(page, 2, "front").locator(".cm-editor")).toHaveClass(/cm-focused/);
  // Tab goes across, then to the next row; Shift+Enter starts a line.
  await cell(page, 0, "back").click();
  await page.keyboard.type("Lima");
  await page.keyboard.press("Tab");
  await expect(cell(page, 1, "front").locator(".cm-editor")).toHaveClass(/cm-focused/);
  await page.keyboard.press("Tab");
  await page.keyboard.type("Santiago");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("on the Mapocho");
  await page.keyboard.press("Shift+Tab");
  await expect(cell(page, 0, "front")).toHaveText("Capital of Peru?");
  await expect(cell(page, 0, "back")).toHaveText("Lima");
  await expect(cell(page, 1, "front")).toHaveText("Capital of Chile?");
  await expect(cell(page, 1, "back")).toHaveText("Santiago\non the Mapocho");
  // Only the cell in use is an editor.
  await expect(top(page).locator("[data-cell] .cm-editor")).toHaveCount(1);
  await expect(top(page).getByRole("button", { name: /^Add 2 cards/ })).toBeVisible();
});

test("pasting_rows_offers_rows", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "front").click();
  await pasteText(page, "Canberra\tAustralia\nLima\t\"Peru,\nin the Andes\"\n");
  const offer = top(page).locator("[data-paste-offer]");
  await expect(offer).toContainText("2 rows from a spreadsheet.");
  await offer.getByRole("button", { name: "Add as 2 rows" }).click();
  await expect(cell(page, 0, "front")).toHaveText("Canberra");
  await expect(cell(page, 0, "back")).toHaveText("Australia");
  await expect(cell(page, 1, "back")).toHaveText("Peru,\nin the Andes");
  await expect(top(page).getByRole("button", { name: /^Add 2 cards/ })).toBeVisible();
  // Or as typed, into the cell.
  await cell(page, 2, "front").click();
  await pasteText(page, "a\tb\nc\td");
  await offer.getByRole("button", { name: "Paste into this cell" }).click();
  await expect(offer).toHaveCount(0);
  // Still being edited: its lines are the editor's own.
  await expect(cell(page, 2, "front")).toHaveText("a\tb\nc\td", { useInnerText: true });
});

test("adding_rows_to_a_deck_deleted_elsewhere_says_so", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "front").click();
  await pasteText(page, "Capital of Peru?\tLima\n");
  await top(page).locator("[data-paste-offer]").getByRole("button", { name: "Add as 1 row" }).click();
  await page.evaluate(() => {
    const fake = (window as unknown as { kataFake: { deckNamed(n: string): string; deleteDeck(id: string): void } }).kataFake;
    fake.deleteDeck(fake.deckNamed("Capitals"));
  });
  await top(page).getByRole("button", { name: /^Add 1 card/ }).click();
  await expect(top(page).locator("[data-many-note]")).toHaveText("That deck has been deleted, perhaps on another device. Choose another deck.");
  await expect(cell(page, 0, "front")).toHaveText("Capital of Peru?");
});

test("add_keeps_the_rows_that_arent_ready", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "front").click();
  await pasteText(page, "Capital of Peru?\tLima\nCapital of Chile?\t\n\tWellington\n");
  await top(page).locator("[data-paste-offer]").getByRole("button", { name: "Add as 3 rows" }).click();
  await top(page).getByRole("button", { name: /^Add 1 card/ }).click();
  await expect(top(page).locator("[data-many-note]")).toHaveText("Added 1 card to Capitals. 2 rows need something first, marked.");
  expect(await stored(page)).toEqual(["Capital of Peru? / Lima"]);
  await expect(cell(page, 0, "front")).toHaveText("Capital of Chile?");
  await expect(top(page).locator('[data-row="0"] [data-needs]')).toHaveText("Needs Back");
  await expect(top(page).locator('[data-row="1"] [data-needs]')).toHaveText("Needs Front");
  // Filling it in clears the mark, and it can be added.
  await cell(page, 0, "back").click();
  await page.keyboard.type("Santiago");
  await expect(top(page).locator('[data-row="0"] [data-needs]')).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-many-note]")).toHaveText("Added 1 card to Capitals. 1 row needs something first, marked.");
  expect(await stored(page)).toEqual(["Capital of Chile? / Santiago", "Capital of Peru? / Lima"]);
});

test("five_hundred_rows_scroll_smoothly", async ({ page, browserName }) => {
  test.skip(browserName !== "chromium", "frame timing is measured in Chromium");
  await manyCards(page);
  await cell(page, 0, "front").click();
  const rows = Array.from({ length: 500 }, (_, i) => `Question ${String(i)} with some words\tAnswer ${String(i)}`).join("\n");
  await pasteText(page, rows);
  await top(page).locator("[data-paste-offer]").getByRole("button", { name: "Add as 500 rows" }).click();
  await expect(cell(page, 499, "back")).toHaveText("Answer 499");
  // Scroll through every row, a step a frame, timing the gap between frames:
  // a frame the page couldn't draw in time shows as a gap of two or more.
  const frames = await top(page).evaluate(async (page) => {
    let scroller: Element = page;
    while (scroller.parentElement && scroller.scrollHeight <= scroller.clientHeight) {
      scroller = scroller.parentElement;
    }
    const gaps: number[] = [];
    scroller.scrollTop = 0;
    let last = await new Promise<number>((resolve) => requestAnimationFrame(resolve));
    while (scroller.scrollTop + scroller.clientHeight < scroller.scrollHeight - 1) {
      scroller.scrollTop += 120;
      const now = await new Promise<number>((resolve) => requestAnimationFrame(resolve));
      gaps.push(now - last);
      last = now;
    }
    return gaps.sort((a, b) => a - b);
  });
  const slowest = frames.at(-1) ?? 0;
  console.log(`scroll frames: ${String(frames.length)}, median gap ${(frames[Math.floor(frames.length / 2)] ?? 0).toFixed(2)} ms, slowest ${slowest.toFixed(2)} ms`);
  expect(frames.length).toBeGreaterThan(50);
  // Every frame drawn on time: no gap of two frames (2 x 16.7 ms).
  expect(slowest).toBeLessThan(33.3);
});

test("on_a_phone_rows_stack_and_no_key_hints_show", async ({ page }, info) => {
  test.skip(!info.project.name.startsWith("phone"), "phones only");
  await manyCards(page);
  await cell(page, 0, "front").click();
  await page.keyboard.type("Capital of Peru?");
  const front = await top(page).locator('[data-row="0"] [data-cell="front"]').boundingBox();
  const back = await top(page).locator('[data-row="0"] [data-cell="back"]').boundingBox();
  // The answer under the question, as a small card.
  expect(back && front && back.y >= front.y + front.height - 1).toBe(true);
  // Both editors stay in the page once opened (one hidden), so each has its hint: none shows.
  const hints = top(page).locator("kbd");
  await expect(hints).toHaveCount(2);
  await expect(hints.filter({ visible: true })).toHaveCount(0);
  await top(page).getByRole("button", { name: "One card" }).click();
  await expect(hints.filter({ visible: true })).toHaveCount(0);
});

test("switching_between_one_and_many_keeps_both", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "front").click();
  await pasteText(page, "Canberra\tAustralia\nLima\tPeru\n");
  await top(page).locator("[data-paste-offer]").getByRole("button", { name: "Add as 2 rows" }).click();
  await top(page).getByRole("button", { name: "One card" }).click();
  const front = top(page).locator("[data-field=front] .cm-content");
  await front.click();
  await page.keyboard.type("Half a card");
  await top(page).getByRole("button", { name: "Many cards" }).click();
  await expect(cell(page, 1, "back")).toHaveText("Peru");
  await expect(top(page).getByRole("button", { name: /^Add 2 cards/ })).toBeVisible();
  await top(page).getByRole("button", { name: "One card" }).click();
  await expect(front).toHaveText("Half a card");
});

test("an_image_pasted_into_a_cell_goes_in_it", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "back").click();
  await pasteImage(page);
  await expect(cell(page, 0, "back").locator(".cm-content")).toHaveText(/^!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
  // One the card can't take says why.
  await top(page).locator("[data-cell] .cm-content").evaluate((content) => {
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { files: [new File(["<svg/>"], "logo.svg", { type: "image/svg+xml" })], types: ["Files"], getData: () => "" } });
    content.dispatchEvent(event);
  });
  await expect(top(page).locator("[data-many-note]")).toContainText("SVG images can't go in cards yet");
});

test("one_copied_row_is_offered_as_a_row", async ({ page }) => {
  await manyCards(page);
  await cell(page, 0, "front").click();
  await pasteText(page, "Canberra\tAustralia\n");
  const offer = top(page).locator("[data-paste-offer]");
  await expect(offer).toContainText("1 row from a spreadsheet.");
  await offer.getByRole("button", { name: "Add as 1 row" }).click();
  await expect(cell(page, 0, "front")).toHaveText("Canberra");
  await expect(cell(page, 0, "back")).toHaveText("Australia");
  // A line with no tab is just text,
  await cell(page, 1, "front").click();
  await pasteText(page, "Lima\n");
  await expect(offer).toHaveCount(0);
  // and so is one tab-indented line with no line break (code, say): spreadsheets end a row with one.
  await cell(page, 2, "front").click();
  await pasteText(page, "\treturn x");
  await expect(offer).toHaveCount(0);
  await expect(cell(page, 2, "front").locator(".cm-content")).toHaveText("\treturn x", { useInnerText: true });
});

test("an_image_still_being_kept_when_its_cell_is_left_still_goes_in", async ({ page }) => {
  await manyCards(page);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(500));
  await cell(page, 0, "back").click();
  await page.keyboard.type("See:");
  await pasteImage(page);
  // On to the next question before the image is kept.
  await cell(page, 1, "front").click();
  await expect(cell(page, 0, "back")).toHaveText(/^See:\s*!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
});

test("an_image_still_being_kept_when_its_cell_is_opened_again_goes_in_the_open_cell", async ({ page }) => {
  await manyCards(page);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(500));
  await cell(page, 0, "back").click();
  await page.keyboard.type("See:");
  await pasteImage(page);
  // Away and straight back before the image is kept.
  await cell(page, 0, "front").click();
  await cell(page, 0, "back").click();
  await expect(cell(page, 0, "back").locator(".cm-content")).toHaveText(/^See:\s*!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
  // Typing on keeps it.
  await page.keyboard.type("!");
  await cell(page, 1, "front").click();
  await expect(cell(page, 0, "back")).toHaveText(/!\[\]\(media\/[0-9a-f]{64}\.png\)/);
});

test("an_image_pasted_just_before_add_goes_in_the_card", async ({ page }) => {
  await manyCards(page);
  await page.evaluate(() => (window as unknown as { kataFake: Fake }).kataFake.slowWrites(300));
  await cell(page, 0, "front").click();
  await page.keyboard.type("Chart");
  await cell(page, 0, "back").click();
  await page.keyboard.type("See:");
  await pasteImage(page);
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(top(page).locator("[data-many-note]")).toHaveText("Added 1 card to Capitals.");
  const cards = await stored(page);
  expect(cards).toHaveLength(1);
  expect(cards[0]).toMatch(/^Chart \/ See:\s*!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
  // The row went with it.
  await expect(cell(page, 0, "front")).toHaveText("");
});
