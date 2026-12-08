// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor on a phone over the made-up library: the tool row above the
// keyboard, which follows the cursor into code, and Next going down a
// table of many cards.
import { expect, test, type Locator, type Page } from "@playwright/test";

interface Fake {
  createDeck(name: string, collection: null): Promise<string>;
}

test.beforeEach(() => {
  test.skip(!test.info().project.name.startsWith("phone"), "phones only");
});

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function row(page: Page): Locator {
  return page.locator("[data-tool-row]");
}

async function still(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running").length)).toBe(0);
}

/** A deck called Capitals, its page open, then New card. */
async function newCard(page: Page): Promise<void> {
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
  await still(page);
}

test("the_tool_row_follows_the_cursor_into_code", async ({ page }) => {
  await newCard(page);
  // One set of tools on a phone: the row, and only while a field is in use.
  await expect(row(page)).toHaveCount(0);
  await expect(top(page).getByRole("toolbar", { name: "Formatting" })).toBeHidden();
  const front = top(page).locator("[data-field=front] .cm-content");
  await front.click();
  await expect(row(page)).toHaveAttribute("data-tool-row", "prose");
  await expect(front).toHaveAttribute("autocorrect", "on");
  await row(page).getByRole("button", { name: "Code block" }).click();
  await expect(row(page)).toHaveAttribute("data-tool-row", "code");
  await expect(front).toHaveAttribute("autocorrect", "off");
  await expect(front).toHaveAttribute("autocapitalize", "off");
  await expect(front).toHaveAttribute("spellcheck", "false");
  await page.keyboard.type("x ");
  await row(page).getByRole("button", { name: "Insert =" }).click();
  await row(page).getByRole("button", { name: "Insert {" }).click();
  await row(page).getByRole("button", { name: "Insert }" }).click();
  await expect(front).toContainText("x ={}");
  // With no keyboard on screen (a hardware one), the row sits on the tabs, leaving them free.
  const box = await row(page).boundingBox();
  const tabs = await page.locator("[data-tabs]").boundingBox();
  expect(box && tabs && Math.abs(box.y + box.height - tabs.y)).toBeLessThan(2);
  await expect(page.locator("[data-tabs]").getByRole("button", { name: "Home" })).toBeVisible();
  // Out of the code block, the prose tools come back.
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("Enter");
  await expect(row(page)).toHaveAttribute("data-tool-row", "prose");
  // Leaving the field puts the row away.
  await top(page).getByRole("heading", { level: 1 }).click();
  await expect(row(page)).toHaveCount(0);
});

test("next_moves_down_the_table", async ({ page }) => {
  await newCard(page);
  await top(page).getByRole("button", { name: "Many cards" }).click();
  const cell = (r: number, key: string) => top(page).locator(`[data-row="${String(r)}"] [data-cell="${key}"]`);
  await cell(0, "front").locator("[data-value]").click();
  // The keyboard's own Enter shows as Next.
  await expect(cell(0, "front").locator(".cm-content")).toHaveAttribute("enterkeyhint", "next");
  await page.keyboard.type("Capital of Peru?");
  await row(page).getByRole("button", { name: "Next" }).click();
  await expect(cell(1, "front").locator(".cm-editor")).toHaveClass(/cm-focused/);
  await page.keyboard.type("Capital of Chile?");
  // New line is a button here, as Enter goes down.
  await row(page).getByRole("button", { name: "New line" }).click();
  await page.keyboard.type("in South America");
  await row(page).getByRole("button", { name: "Next" }).click();
  await expect(cell(2, "front").locator(".cm-editor")).toHaveClass(/cm-focused/);
  await expect(cell(1, "front").locator("[data-value]")).toHaveText("Capital of Chile?\nin South America");
});

test("next_goes_from_front_to_back_to_extra", async ({ page }) => {
  await newCard(page);
  const field = (name: string) => top(page).locator(`[data-field=${name}] .cm-editor`);
  await field("front").locator(".cm-content").click();
  await row(page).getByRole("button", { name: "Next" }).click();
  await expect(field("back")).toHaveClass(/cm-focused/);
  // Extra is under More, closed: Next opens it.
  await row(page).getByRole("button", { name: "Next" }).click();
  await expect(field("extra")).toHaveClass(/cm-focused/);
  await page.keyboard.type("Seen with the answer");
  await expect(field("extra")).toContainText("Seen with the answer");
});

test("the_cursor_stays_above_the_tool_row", async ({ page }) => {
  // A keyboard 340 px tall: the visible viewport is that much shorter than the layout.
  await page.addInitScript(() => {
    const keyboard = new EventTarget();
    Object.defineProperties(keyboard, { height: { get: () => window.innerHeight - 340 }, offsetTop: { value: 0 } });
    Object.defineProperty(window, "visualViewport", { configurable: true, get: () => keyboard });
  });
  await newCard(page);
  const front = top(page).locator("[data-field=front] .cm-content");
  await front.click();
  for (let i = 0; i < 30; i += 1) {
    await page.keyboard.type(`line ${String(i)}`);
    await page.keyboard.press("Enter");
  }
  await page.keyboard.type("last");
  // The editor scrolls on its next frame.
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const rowTop = (await row(page).boundingBox())?.y ?? 0;
  // The row rides on the keyboard.
  expect(Math.abs(rowTop + ((await row(page).boundingBox())?.height ?? 0) - ((page.viewportSize()?.height ?? 0) - 340))).toBeLessThan(2);
  const cursor = await page.evaluate(() => {
    const range = window.getSelection()?.getRangeAt(0);
    return range ? range.getBoundingClientRect().bottom : 0;
  });
  expect(cursor).toBeGreaterThan(0);
  expect(cursor).toBeLessThanOrEqual(rowTop);
});
